use std::any::TypeId;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::num::NonZeroU64;
#[cfg(feature = "winit-surface")]
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, Weak};

use repose_core::color::{ChromaSiting, ColorInfo, PixelFormat};
use repose_core::{
    BlendMode, Brush, ColorFilter, CompositingStrategy, Dp, FontStyle, GradientStops,
    ImageAlignment, ImageFilter, ImageFit, ImagePaintStyle, ImageSourceRect, MAX_GRADIENT_STOPS,
    PathCommand, Px, ResolvedShape, Scene, SceneNode, ShapePath, StrokeCap, TextPaintStyle,
    TileMode, Transform, Vec2,
};
#[cfg(feature = "winit-surface")]
use repose_core::{GlyphRasterConfig, PresentModePref, RenderBackend, request_frame};
#[cfg(feature = "winit-surface")]
use wgpu::Instance;

mod slug;

fn align_up(value: u64, alignment: u64) -> anyhow::Result<u64> {
    if !alignment.is_power_of_two() {
        anyhow::bail!("alignment must be a power of two");
    }
    value
        .checked_add(alignment - 1)
        .map(|v| v & !(alignment - 1))
        .ok_or_else(|| anyhow::anyhow!("alignment overflow"))
}

/// Stride between per-draw uniform slots. Only the slot start must satisfy the
/// device's `min_uniform_buffer_offset_alignment`, so round to the next power
/// of two above that: always a legal offset, and a power of two so
/// [`align_up`] can size the buffer. Rounding to the bare minimum (272 -> 288
/// at the common 32-byte alignment) produced a non-power-of-two stride, which
/// made `align_up` reject the capacity and collapse the buffer to one slot, so
/// every mesh after the first in a frame was silently dropped.
fn mesh_uniform_stride(size: u64, base: u64) -> u64 {
    let rounded = size.saturating_add(base.saturating_sub(1)) / base * base;
    rounded.next_power_of_two().max(base)
}

mod commands;
pub use commands::RenderCommandFailure;
pub use commands::RenderCommandReport;

/// Payload carried through the render-command queue for images backed by a
/// host-owned wgpu texture (for example a map renderer's frame). The
/// renderer downcasts the queued `Arc<dyn Any>` to this type.
pub struct ExternalTexturePayload {
    pub texture: wgpu::Texture,
}

#[cfg(not(target_family = "wasm"))]
static CURRENT_DEVICE: std::sync::OnceLock<
    std::sync::Mutex<Option<(wgpu::Device, wgpu::Queue, wgpu::TextureFormat)>>,
> = std::sync::OnceLock::new();

#[cfg(target_family = "wasm")]
thread_local! {
    static CURRENT_DEVICE: std::cell::RefCell<Option<(wgpu::Device, wgpu::Queue, wgpu::TextureFormat)>> =
        std::cell::RefCell::new(None);
}

fn set_current_device(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) {
    #[cfg(not(target_family = "wasm"))]
    {
        let slot = CURRENT_DEVICE.get_or_init(|| std::sync::Mutex::new(None));
        if let Ok(mut guard) = slot.lock() {
            *guard = Some((device, queue, format));
        }
    }
    #[cfg(target_family = "wasm")]
    CURRENT_DEVICE.with(|slot| *slot.borrow_mut() = Some((device, queue, format)));
}

/// The device, queue, and surface format of the most recently created
/// renderer, for hosts that render into Repose's device (for example a
/// map session presenting into an image). `None` before any renderer exists.
pub fn current_device() -> Option<(wgpu::Device, wgpu::Queue, wgpu::TextureFormat)> {
    #[cfg(not(target_family = "wasm"))]
    {
        CURRENT_DEVICE
            .get()
            .and_then(|slot| slot.lock().ok())
            .and_then(|guard| guard.clone())
    }
    #[cfg(target_family = "wasm")]
    CURRENT_DEVICE.with(|slot| slot.borrow().clone())
}
pub use commands::apply_render_commands;

pub mod offscreen;

mod callback;
pub use callback::{
    Callback, CallbackRenderPass, CallbackResources, ScreenDescriptor, WgpuCallback,
};

mod depth_composite;
pub use depth_composite::{BlitRenderPass, DepthComposite, ScenePassOps};

#[derive(Clone)]
struct UploadRing {
    buf: wgpu::Buffer,
    cap: u64,
    head: u64,
    usage: wgpu::BufferUsages,
}

impl UploadRing {
    fn new(device: &wgpu::Device, label: &str, cap: u64, usage: wgpu::BufferUsages) -> Self {
        let max = device.limits().max_buffer_size;
        let cap = align_up(cap.max(4).min(max).min(MAX_UPLOAD_RING_BYTES).max(4), 4).unwrap_or(4);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage,
            mapped_at_creation: false,
        });
        Self {
            buf,
            cap,
            head: 0,
            usage,
        }
    }

    fn reset(&mut self) {
        self.head = 0;
    }

    fn grow_to_fit(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        needed: u64,
    ) -> anyhow::Result<()> {
        if needed == 0 {
            return Ok(());
        }
        let start = align_up(self.head, 4)?;
        let end = start
            .checked_add(needed)
            .ok_or_else(|| anyhow::anyhow!("upload ring offset overflow"))?;
        if end <= self.cap {
            return Ok(());
        }
        let required = align_up(end, 4)?;
        let doubled = self.cap.checked_mul(2).unwrap_or(0);
        let new_cap = required.max(doubled).max(256);
        let new_cap = align_up(new_cap, 4)?;
        if new_cap > device.limits().max_buffer_size || new_cap > MAX_UPLOAD_RING_BYTES {
            anyhow::bail!("upload ring exceeds resource budget");
        }
        if !self.usage.contains(wgpu::BufferUsages::COPY_SRC) {
            anyhow::bail!("upload ring growth requires COPY_SRC");
        }
        let old = self.buf.clone();
        self.buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("upload ring (grown)"),
            size: new_cap,
            usage: self.usage,
            mapped_at_creation: false,
        });
        self.cap = new_cap;
        if self.head > 0 {
            let copy_size = align_up(self.head, 4)?;
            if copy_size > old.size() {
                anyhow::bail!("upload ring old data exceeds old buffer");
            }
            encoder.copy_buffer_to_buffer(&old, 0, &self.buf, 0, copy_size);
        }
        Ok(())
    }

    fn alloc_write(&mut self, queue: &wgpu::Queue, bytes: &[u8]) -> anyhow::Result<u64> {
        let len = u64::try_from(bytes.len())
            .map_err(|_| anyhow::anyhow!("upload byte length exceeds u64"))?;
        let start = align_up(self.head, 4)?;
        let end = start
            .checked_add(len)
            .ok_or_else(|| anyhow::anyhow!("upload ring offset overflow"))?;
        if end > self.cap {
            anyhow::bail!(
                "upload ring overflow: start={start} len={len} cap={}",
                self.cap
            );
        }
        queue.write_buffer(&self.buf, start, bytes);
        self.head = end;
        Ok(start)
    }
}

struct InstancedPipe<I: bytemuck::Pod> {
    ring: UploadRing,
    _marker: std::marker::PhantomData<I>,
}

impl<I: bytemuck::Pod> InstancedPipe<I> {
    fn new(ring: UploadRing) -> Self {
        Self {
            ring,
            _marker: std::marker::PhantomData,
        }
    }

    fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        data: &[I],
    ) -> Option<(u64, u32)> {
        if data.is_empty() {
            return None;
        }
        let count = u32::try_from(data.len()).ok()?;
        let bytes = bytemuck::cast_slice(data);
        let byte_len = u64::try_from(bytes.len()).ok()?;
        if byte_len == 0 || byte_len > device.limits().max_buffer_size {
            return None;
        }
        self.ring
            .grow_to_fit(device, encoder, byte_len)
            .map_err(|error| log::error!("{error:#}"))
            .ok()?;
        let off = self
            .ring
            .alloc_write(queue, bytes)
            .map_err(|error| log::error!("{error:#}"))
            .ok()?;
        Some((off, count))
    }

    fn reset(&mut self) {
        self.ring.reset();
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Globals {
    ndc_to_px: [f32; 2],
    _pad: [f32; 2],
}

fn make_globals(target_w: f32, target_h: f32) -> Globals {
    Globals {
        ndc_to_px: [target_w * 0.5, target_h * 0.5],
        _pad: [0.0, 0.0],
    }
}

const MAX_SHAPE_GRADIENT_TABLES: u32 = 256;
/// Texels per table row in the gradient-stop texture: 8 colors, 8 offsets, count.
const SHAPE_STOPS_TEXELS: u32 = 17;

/// One table row of the gradient-stop texture, matching `common.wesl`.
#[derive(Clone, Copy)]
struct ShapeGradientStopsGpu {
    texels: [[f32; 4]; SHAPE_STOPS_TEXELS as usize],
}

impl ShapeGradientStopsGpu {
    fn from_stops(stops: &repose_core::GradientStops) -> Self {
        let mut texels = [[0.0f32; 4]; SHAPE_STOPS_TEXELS as usize];
        let packed = pack_gradient_stops(stops);
        for (slot, color) in texels.iter_mut().take(8).zip(packed.0.iter()) {
            *slot = *color;
        }
        for i in 0..8 {
            texels[8 + i][0] = packed.1[i / 4][i % 4];
        }
        texels[16][0] = packed.2.min(repose_core::MAX_GRADIENT_STOPS as u32) as f32;
        Self { texels }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct RenderStats {
    pub scene_nodes: usize,
    pub passes: usize,
    pub cmds: usize,
    pub uploaded_bytes: u64,
    pub build_ms: f32,
    pub present_ms: f32,
    pub retained: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct RetainedKey {
    generation: u64,
    width: u32,
    height: u32,
    output_format: wgpu::TextureFormat,
    surface_format: wgpu::TextureFormat,
    msaa_samples: u32,
    working_space_msaa_samples: u32,
    working_space: bool,
    mask_epoch: u32,
    color_epoch: u32,
    font_generation: u64,
    pixels_per_point: u32,
    clear_override: Option<[u64; 4]>,
}

pub struct WgpuSceneRenderer {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub output_format: wgpu::TextureFormat,
    /// Texture format of the surface the multisampled attachment resolves into.
    surface_format: wgpu::TextureFormat,
    pub output_width: u32,
    pub output_height: u32,
    /// Pixels per point (DPI scale) for `ScreenDescriptor` / `PaintCallbackInfo`.
    pub pixels_per_point: f32,

    // Render pipelines. Two sets: one for the MSAA surface pass, one for
    // graphics-layer render-to-texture passes (sample_count = 1).
    surface_pipes: Pipelines,
    working_space_pipes: Pipelines,
    layer_pipes: Pipelines,
    working_space_layer_pipes: Pipelines,

    // Instanced draw rings
    rects: InstancedPipe<RectInstance>,
    borders: InstancedPipe<BorderInstance>,
    ellipses: InstancedPipe<EllipseInstance>,
    ellipse_borders: InstancedPipe<EllipseBorderInstance>,
    arcs: InstancedPipe<ArcInstance>,
    shadows: InstancedPipe<ShadowInstance>,
    glyph_mask: InstancedPipe<GlyphInstance>,
    glyph_color: InstancedPipe<GlyphInstance>,

    // Image bind layouts and shared sampler
    image_bind_layout_rgba: wgpu::BindGroupLayout,
    image_bind_layout_nv12: wgpu::BindGroupLayout,
    image_sampler: wgpu::Sampler,
    image_sampler_nearest: wgpu::Sampler,
    image_sampler_repeat: wgpu::Sampler,
    image_sampler_repeat_nearest: wgpu::Sampler,
    layer_sampler: wgpu::Sampler,
    layer_sampler_linear: wgpu::Sampler,

    // Blur composite ring (for graphics-layer drop shadows)
    blur_ring: UploadRing,

    text_bind_layout: wgpu::BindGroupLayout,

    // Stencil clip ring
    clip_ring: UploadRing,

    // Projective layer-composite ring (one ProjectiveInstance per flattened
    // perspective subtree)
    projective_ring: UploadRing,

    // Backdrop-blend composite ring (one BlendInstance per isolated blend)
    blend_ring: UploadRing,

    // Tessellated vector glyph pipeline (always enabled)
    slug_enabled: bool,
    slug_ring: UploadRing,
    slug_cache: slug::GlyphSlugCache,
    slug_draw_cache: HashMap<SlugDrawKey, SlugDrawCacheEntry>,
    slug_draw_cache_bytes_total: u64,

    // Instanced NV12 ring
    nv12: InstancedPipe<Nv12Instance>,

    mesh_cache: HashMap<MeshCacheKey, MeshCacheEntry>,
    mesh_cache_bytes_total: u64,
    mesh_uniform_buf: wgpu::Buffer,
    mesh_bind: wgpu::BindGroup,
    mesh_uniform_head: u64,
    mesh_uniform_alignment: u64,
    mesh_uniform_cap: u64,
    /// Per-placement transforms, one record per mesh instance. A lone mesh
    /// writes a single record and draws `0..1`; an instanced run writes N
    /// contiguous records and draws `0..N` against one shared paint uniform.
    mesh_instance_buf: wgpu::Buffer,
    mesh_instance_head: u64,
    mesh_instance_cap: u64,

    /// Translator-owned flatten layer ids used by the previous frame;
    /// drained from the layer pool at the start of each translation (they
    /// are single-frame by construction).
    flatten_layer_ids: Vec<u32>,

    /// Layer ids handed out to separable-blur scratches, keyed by
    /// `(source layer, slot)` so they survive the stale-layer sweep and stay
    /// bound across frames. `blur_scratch_next` is the handout counter for
    /// those ids; it only ever grows, so a freed slot's id is never reissued.
    blur_scratch_ids: HashMap<(u32, u32), u32>,
    blur_scratch_next: u32,

    /// Backdrop snapshots keyed by isolated-blend layer id. Filled during
    /// translation (texture allocated) and populated by a texture copy at
    /// execution time, before the blend composite draws.
    blend_snapshots: std::collections::HashMap<u32, BlendSnapshot>,
    blend_snapshot_pool: HashMap<BlendSnapshotKey, BlendSnapshot>,
    /// (blend layer id, parent target) copies to run before the pass that
    /// composites the blend. Executed between passes: copies the current
    /// target region into the snapshot texture.
    blend_copies: Vec<BlendCopy>,

    msaa_samples: u32,
    working_space_msaa_samples: u32,

    // Depth-stencil target
    depth_stencil_tex: wgpu::Texture,
    depth_stencil_view: wgpu::TextureView,

    // Optional MSAA color target
    msaa_tex: Option<wgpu::Texture>,
    msaa_view: Option<wgpu::TextureView>,
    ws_msaa_tex: Option<wgpu::Texture>,
    ws_msaa_view: Option<wgpu::TextureView>,
    surface_resolve_tex: Option<wgpu::Texture>,
    surface_resolve_view: Option<wgpu::TextureView>,
    surface_resolve_bytes: u64,
    msaa_bytes: u64,
    ws_msaa_bytes: u64,
    depth_stencil_bytes: u64,
    working_space_bytes: u64,
    gpu_budget_bytes: u64,

    globals_buf: wgpu::Buffer,
    globals_bind: wgpu::BindGroup,
    globals_staging: wgpu::Buffer,
    globals_staging_cap: u64,

    shape_stops_tex: wgpu::Texture,
    shape_stops_bind: wgpu::BindGroup,

    // Glyph atlas
    atlas_mask: GlyphAtlas<MaskKey>,
    atlas_color: GlyphAtlas<repose_text::CacheKey>,
    atlas_mask_bind: GlyphAtlasBindings,
    atlas_color_bind: GlyphAtlasBindings,
    atlas_lcd: Option<(wgpu::Texture, wgpu::BindGroup)>,
    atlas_generation: u64,
    atlas_mask_pending: AtlasPending,
    atlas_color_pending: AtlasPending,
    atlas_pending_writes: Vec<PendingGlyphWrite>,
    atlas_mask_epoch: u32,
    atlas_color_epoch: u32,
    atlas_last_compact_frame: u64,
    atlas_mask_failures: HashSet<MaskKey>,
    atlas_color_failures: HashSet<repose_text::CacheKey>,
    /// Glyphs that rasterized fine but had no room. Skipped until the next
    /// repack so a full atlas does not re-rasterize every frame.
    atlas_mask_deferred: HashSet<MaskKey>,
    atlas_color_deferred: HashSet<repose_text::CacheKey>,

    glyph_outline_cache: HashMap<repose_text::CacheKey, GlyphOutlineEntry>,

    // Image management
    next_image_handle: u64,
    images: HashMap<u64, ImageTex>,
    retained: HashMap<u64, RetainedImage>,
    retained_bytes_total: u64,

    // A8 coverage-tile management (host-rasterized masks composited tinted;
    // no retained CPU copies - tiles are immutable and re-registered).
    next_coverage_handle: u64,
    coverages: HashMap<u64, CoverageTex>,

    // Eviction stats
    frame_index: u64,
    cache_touch_clock: u64,
    image_bytes_total: u64,
    image_evict_after_frames: u64,
    image_budget_bytes: u64,

    // Graphics layer pool. Maps `SceneNode::BeginLayer::layer_id` to a
    // cached offscreen render target.
    layer_pool: HashMap<u32, LayerTarget>,
    producer_layer_ids: HashSet<u32>,
    layer_bytes_total: u64,
    transient_layer_bytes_total: u64,

    // Linear working-space mode (default off -> fast playback path).
    // When enabled, the scene is rendered into an Rgba16Float intermediate
    // texture, then a final full-screen pass applies the display OETF.
    working_space: bool,
    ws_tex: Option<wgpu::Texture>,
    ws_view: Option<wgpu::TextureView>,
    ws_bind: Option<wgpu::BindGroup>,
    display_pipeline: Option<wgpu::RenderPipeline>,
    display_layout: Option<wgpu::BindGroupLayout>,

    pub callback_resources: CallbackResources,
    callback_scoped_resources: HashMap<CallbackScopeKey, CallbackResources>,
    callback_scope_uses: HashMap<CallbackScopeKey, CallbackScopeUse>,
    callback_scope_payloads: HashMap<CallbackScopeKey, Weak<Callback>>,
    callback_scope_clock: u64,
    blend_snapshot_bytes_total: u64,
    frame_active: bool,
    last_render_error: Option<String>,
    last_render_stats: RenderStats,
    scene_generation: u64,
    scene_generation_set: bool,
    retained_passes: Option<(RetainedKey, Vec<Pass>)>,
}

pub struct WgpuSurfaceBackend {
    #[cfg(feature = "winit-surface")]
    instance: Option<wgpu::Instance>,
    #[cfg(feature = "winit-surface")]
    window: Option<Arc<winit::window::Window>>,
    pub surface: Option<wgpu::Surface<'static>>,
    pub surface_config: Option<wgpu::SurfaceConfiguration>,
    #[cfg(target_os = "android")]
    external_surface: Option<(wgpu::Surface<'static>, wgpu::SurfaceConfiguration)>,
    #[cfg(target_os = "android")]
    adapter: Option<wgpu::Adapter>,
    #[cfg_attr(not(feature = "winit-surface"), allow(dead_code))]
    pending_reconfigure: bool,
    pub renderer: WgpuSceneRenderer,
    device_lost: Arc<Mutex<Option<(wgpu::DeviceLostReason, String)>>>,
    is_gl: bool,
}

impl std::ops::Deref for WgpuSurfaceBackend {
    type Target = WgpuSceneRenderer;
    fn deref(&self) -> &Self::Target {
        &self.renderer
    }
}
impl std::ops::DerefMut for WgpuSurfaceBackend {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.renderer
    }
}

#[cfg(feature = "winit-surface")]
pub type WgpuBackend = WgpuSurfaceBackend;

/// Largest `(width, height)` not exceeding `max` on either axis while keeping
/// the requested aspect ratio.
///
/// Clamping the two axes independently rescales them by different factors, so
/// "CSS pixels to viewport pixels" stops being a single number: the scene is
/// projected against one shape while input is resolved against another, which
/// shows up as a touch offset that grows with distance from the origin. One
/// uniform factor keeps layout, hit testing and the framebuffer on the same
/// scale, leaving a uniform loss of resolution.
pub fn clamp_output_size(width: u32, height: u32, max: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (0, 0);
    }
    let max = max.max(1);
    if width <= max && height <= max {
        return (width, height);
    }
    let scale = max as f64 / width.max(height) as f64;
    let clamped = |v: u32| ((v as f64 * scale).round() as u32).clamp(1, max);
    (clamped(width), clamped(height))
}

/// Compose/Skia radius -> gaussian sigma (the `1 / sqrt(3)` the high-quality
/// software mask blur applies).
fn blur_sigma(radius: f32) -> f32 {
    (radius.max(0.0) * 0.577_350_3 + 0.5).max(0.0)
}

/// Padding needed on each side of a layer for a separable blur to fit its
/// 3-sigma support without clipping the kernel.
fn blur_pad(radius: f32) -> f32 {
    (blur_sigma(radius) * 3.0).ceil().max(0.0)
}

/// First translator-owned blur-scratch layer id. Producer ids start at 1 per
/// scene and flatten owns `FLATTEN_ID_BASE`, so this range never collides.
const BLUR_SCRATCH_ID_BASE: u32 = 0xE000_0000;

/// Scratch slot for the `Modifier::blur` half of a layer's content.
const BLUR_SLOT_CONTENT: u32 = 0;
/// Scratch slot for the shadow's half-plane kernel, so a layer can carry a
/// content blur and a shadow without either pass clobbering the other's
/// scratch.
const BLUR_SLOT_SHADOW: u32 = 1;

impl Drop for WgpuSceneRenderer {
    fn drop(&mut self) {
        let _ = self.device.poll(wgpu::PollType::Poll);
        #[cfg(not(target_arch = "wasm32"))]
        {
            let _ = self.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(web_time::Duration::from_millis(100)),
            });
        }
    }
}

#[derive(Clone)]
struct LayerTarget {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    bind_linear: wgpu::BindGroup,
    depth_stencil_view: wgpu::TextureView,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    bytes: u64,
    rect_px: (f32, f32, f32, f32),
    transient: bool,
}

/// Backdrop snapshot for one isolated blend: a copy of the current target
/// region taken before the source layer is composited, sampled as the
/// "backdrop" input of the blend shader.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct BlendSnapshotKey {
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
}

#[derive(Clone)]
struct BlendSnapshot {
    key: BlendSnapshotKey,
    texture: wgpu::Texture,
    bind: wgpu::BindGroup,
    bytes: u64,
}

struct BlendCopy {
    pass_id: u64,
    blend_id: u32,
    target: PassTarget,
    region: repose_core::Rect,
}

#[derive(Clone)]
enum ActiveClip {
    Rect {
        off: u64,
        cnt: u32,
        rect: repose_core::Rect,
        radii: [f32; 4],
        /// Scissor the matching push drew its stencil pass with. The pop must
        /// reuse it: a different (wider) bound decrements stencil the push
        /// never incremented, leaving those pixels a level below the base so
        /// every later `Equal` draw drops them.
        scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
        blocked: bool,
    },
    Vector {
        mesh: Option<MeshGpu>,
        source: Arc<repose_core::VectorMeshData>,
        uoff: u64,
        /// The push's own instance run, replayed verbatim on the pop so the
        /// decrement mask matches the increment bit for bit.
        ioff: u64,
        icnt: u32,
        affine: [f32; 6],
        scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
        blocked: bool,
    },
}

impl ActiveClip {
    fn difference(&self) -> bool {
        match self {
            Self::Rect { difference, .. } | Self::Vector { difference, .. } => *difference,
        }
    }

    fn blocked(&self) -> bool {
        match self {
            Self::Rect { blocked, .. } | Self::Vector { blocked, .. } => *blocked,
        }
    }
}

/// Identifies which render target a `Pass` draws into.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PassTarget {
    Surface,
    Layer(u32),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CallbackIdentity {
    type_id: TypeId,
    /// The callback's own key, kept whole: two colliding digests must not
    /// share a resource bucket.
    key: Option<Arc<str>>,
    reusable: bool,
}

/// Identifies one callback's `CallbackResources` bucket. Deliberately
/// excludes the target's size and scale: `prepare` runs every frame with
/// the current [`ScreenDescriptor`], so any size-dependent resource
/// belongs in the callback's own `ensure`. Keying the bucket by size
/// would drop every callback's GPU state on a window resize - atlas
/// contents, pipeline caches - leaving nothing to rebuild from.
///
/// A bucket still changes identity with the target, format or sample
/// count, and is evicted once [`MAX_CALLBACK_SCOPES`] is exceeded, so
/// anything loaded once in `prepare` has to be rebuildable from
/// `prepare` alone.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct CallbackScopeKey {
    callback: CallbackIdentity,
    target: PassTarget,
    target_format: wgpu::TextureFormat,
    sample_count: u32,
}

#[derive(Clone, Copy)]
struct CallbackScopeUse {
    tick: u64,
    frame: u64,
}

fn callback_identity(callback: &Callback, fallback: usize) -> CallbackIdentity {
    match callback.0.resource_key() {
        Some(key) => CallbackIdentity {
            type_id: callback.0.resource_type_id(),
            key: Some(Arc::from(key)),
            reusable: true,
        },
        None => CallbackIdentity {
            type_id: TypeId::of::<Callback>(),
            key: Some(Arc::from(fallback.to_string())),
            reusable: false,
        },
    }
}

fn callback_scope_key(
    callback: &Callback,
    fallback: usize,
    target: PassTarget,
    descriptor: &ScreenDescriptor,
) -> CallbackScopeKey {
    CallbackScopeKey {
        callback: callback_identity(callback, fallback),
        target,
        target_format: descriptor.target_format,
        sample_count: descriptor.sample_count,
    }
}

/// Blend modes the GPU can express with fixed-function blending (plus
/// [`Alpha`](repose_core::BlendMode::Alpha), the premultiplied default). Every
/// other mode isolates into a graphics layer and composites with the
/// `blend_layer` shader.
const FIXED_FUNCTION_BLENDS: [repose_core::BlendMode; 5] = [
    repose_core::BlendMode::Add,
    repose_core::BlendMode::Multiply,
    repose_core::BlendMode::Screen,
    repose_core::BlendMode::Darken,
    repose_core::BlendMode::Lighten,
];

/// Hardware blend state for a [`FIXED_FUNCTION_BLENDS`] mode, or `None` for
/// `Alpha` and every mode that needs an isolated backdrop pass. Shared by the
/// mesh and image pipelines so both composite identically.
fn fixed_function_blend(mode: repose_core::BlendMode) -> Option<wgpu::BlendState> {
    let premult_alpha = wgpu::BlendComponent::OVER;
    let additive = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    Some(match mode {
        repose_core::BlendMode::Add => wgpu::BlendState {
            color: additive,
            alpha: additive,
        },
        repose_core::BlendMode::Multiply => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Dst,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: premult_alpha,
        },
        repose_core::BlendMode::Screen => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrc,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: premult_alpha,
        },
        repose_core::BlendMode::Darken => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Min,
            },
            alpha: premult_alpha,
        },
        repose_core::BlendMode::Lighten => wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Max,
            },
            alpha: premult_alpha,
        },
        _ => return None,
    })
}

/// Filter color and `blend_layer.wgsl` filter mode (0 = none). A `Blend`
/// filter reuses the blend-mode discriminants; `Tint` folds into the group
/// color instead, so it needs no shader filter.
fn color_filter_fields(filter: ColorFilter) -> ([f32; 4], u32) {
    match filter {
        ColorFilter::None => ([0.0; 4], 0),
        ColorFilter::Tint(_) => ([0.0; 4], 0),
        ColorFilter::Blend { color, mode } => (color.to_linear(), mode.shader_mode()),
    }
}

/// Axis-aligned bounds of a rect under a full projective map, used to size
/// isolation/snapshot regions for perspective layers.
fn projected_rect(map: &[f32; 9], rect: repose_core::Rect) -> repose_core::Rect {
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.w, rect.y),
        (rect.x + rect.w, rect.y + rect.h),
        (rect.x, rect.y + rect.h),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        let w = map[6] * x + map[7] * y + map[8];
        let w = if w.abs() < 1e-6 {
            if w < 0.0 { -1e-6 } else { 1e-6 }
        } else {
            w
        };
        let px = (map[0] * x + map[1] * y + map[2]) / w;
        let py = (map[3] * x + map[4] * y + map[5]) / w;
        min_x = min_x.min(px);
        min_y = min_y.min(py);
        max_x = max_x.max(px);
        max_y = max_y.max(py);
    }
    repose_core::Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

/// Group color applied at composite time: alpha modulation plus a `Tint`
/// filter multiplied into rgba. A `Blend` filter is shader-only and handled
/// separately. The 2D and projective paths both consume this.
fn layer_group_color(alpha: f32, filter: ColorFilter) -> [f32; 4] {
    let mut color = [1.0f32, 1.0, 1.0, alpha];
    if let ColorFilter::Tint(tint) = filter {
        let tint = tint.to_linear();
        for i in 0..4 {
            color[i] *= tint[i];
        }
    }
    color
}

fn uv_for_layer(layer: &LayerTarget) -> (f32, f32) {
    (
        layer.rect_px.2 / layer.width.max(1) as f32,
        layer.rect_px.3 / layer.height.max(1) as f32,
    )
}

/// A bundle of render pipelines for a single sample-count target. Created
/// twice: once with `sample_count = msaa_samples` for the surface pass, and
/// once with `sample_count = 1` for graphics-layer render-to-texture passes
/// (where MSAA is wasted).
#[derive(Clone)]
struct Pipelines {
    rects: wgpu::RenderPipeline,
    borders: wgpu::RenderPipeline,
    ellipses: wgpu::RenderPipeline,
    ellipse_borders: wgpu::RenderPipeline,
    arcs: wgpu::RenderPipeline,
    shadows: wgpu::RenderPipeline,
    text_mask: wgpu::RenderPipeline,
    text_lcd: Option<wgpu::RenderPipeline>,
    text_color: wgpu::RenderPipeline,
    image_rgba: wgpu::RenderPipeline,
    /// Fixed-function blend variants of `image_rgba`, indexed like
    /// `FIXED_FUNCTION_BLENDS`. `SceneNode::ImageBlended` with a separable
    /// mode picks one here; the rest go through isolation.
    image_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()],
    /// Tinted A8 coverage composite (`coverage.wgsl`): same vertex
    /// attributes and bind groups as the text/color path, sampling a
    /// single-channel tile registered with `register_coverage_a8`.
    coverage: wgpu::RenderPipeline,
    image_nv12: wgpu::RenderPipeline,
    /// Fixed-function blend variants of `image_nv12`, indexed like
    /// `FIXED_FUNCTION_BLENDS`.
    image_nv12_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()],
    blur: wgpu::RenderPipeline,
    inset_shadow: wgpu::RenderPipeline,
    blur_content: wgpu::RenderPipeline,
    /// Fixed-function blend variants of `blur_content`, indexed like
    /// `FIXED_FUNCTION_BLENDS`, for layer composites that carry a blur.
    blur_content_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()],
    clip_bin: wgpu::RenderPipeline,
    clip_dec: wgpu::RenderPipeline,
    slug: Option<wgpu::RenderPipeline>,
    /// Tessellated vector mesh (fill/stroke). Uses an `Equal` stencil compare
    /// so world content is correctly masked to the active `PushVectorClip`
    /// shape (outside any clip the stencil is 0 == ref 0, so it draws).
    mesh: wgpu::RenderPipeline,
    /// Screen-space overlay meshes: `LessEqual` compare so they always draw
    /// regardless of any active vector clip.
    mesh_overlay: wgpu::RenderPipeline,
    /// Fixed-function blend variants of the mesh pipeline, selected by
    /// `BlendMode`. Backdrop-dependent modes (overlay, color-dodge/burn,
    /// hard/soft-light, exclusion, hue/saturation/color/luminosity) use the
    /// `blend_layer` shader instead.
    mesh_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()],
    /// Backdrop-blend composite: samples an isolated source layer and the
    /// current target, applies the CSS blend formula selected by a uniform,
    /// and composites premultiplied source-over.
    blend_layer: wgpu::RenderPipeline,
    /// Stencil increment for vector clips.
    mesh_clip_inc: wgpu::RenderPipeline,
    /// Stencil decrement for vector clips.
    mesh_clip_dec: wgpu::RenderPipeline,
    /// Projective layer composite (perspective flattening): samples a
    /// graphics-layer texture through a 2D projective map. Drawn with a
    /// `ProjectiveInstance` from `projective_ring`.
    projective_layer: wgpu::RenderPipeline,
    /// Fixed-function blend variants of `projective_layer`, indexed like
    /// `FIXED_FUNCTION_BLENDS`.
    projective_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()],
}

/// Vertex attributes for an instance buffer, as `(shader_location, byte
/// offset, format)`. Deriving these by hand let struct field reordering
/// silently desync the offsets from the layout.
fn vattrs(spec: &[(u32, u64, wgpu::VertexFormat)]) -> Vec<wgpu::VertexAttribute> {
    spec.iter()
        .map(|&(shader_location, offset, format)| wgpu::VertexAttribute {
            shader_location,
            offset,
            format,
        })
        .collect()
}

/// Byte offset of an instance field, so the attribute tables below stay tied
/// to the struct layout instead of being maintained by hand.
macro_rules! field_offset {
    ($ty:ty, $field:ident) => {
        std::mem::offset_of!($ty, $field) as u64
    };
}

impl Pipelines {
    fn create(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        sample_count: u32,
        globals_layout: &wgpu::BindGroupLayout,
        shape_stops_layout: &wgpu::BindGroupLayout,
        text_bind_layout: &wgpu::BindGroupLayout,
        image_bind_layout_nv12: &wgpu::BindGroupLayout,
        clip_pipeline_layout: &wgpu::PipelineLayout,
        stencil_for_content: &wgpu::DepthStencilState,
        stencil_for_clip_inc: &wgpu::DepthStencilState,
        stencil_for_clip_dec: &wgpu::DepthStencilState,
        clip_vertex_layout: &wgpu::VertexBufferLayout,
        mesh_bind_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let msaa_state = wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        macro_rules! make_content_pipeline {
            ($name:ident, $shader:literal, $inst_type:ty, $attrs:expr) => {
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(concat!($shader, ".wgsl")),
                    source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(concat!(
                        env!("OUT_DIR"),
                        "/",
                        $shader,
                        ".wgsl"
                    )))),
                });
                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(concat!($shader, " pipeline layout")),
                        bind_group_layouts: &[Some(globals_layout), Some(shape_stops_layout)],
                        immediate_size: 0,
                    });
                let $name = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(concat!($shader, " pipeline")),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader_module,
                        entry_point: Some("vs_main"),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<$inst_type>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: $attrs,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader_module,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(stencil_for_content.clone()),
                    multisample: msaa_state,
                    multiview_mask: None,
                    cache: None,
                });
            };
        }

        let rect_attrs = vattrs(&[
            (
                0,
                field_offset!(RectInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(RectInstance, radii),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(RectInstance, color0),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(RectInstance, color1),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(RectInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                5,
                field_offset!(RectInstance, grad),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                6,
                field_offset!(RectInstance, bits),
                wgpu::VertexFormat::Uint32,
            ),
        ]);
        let border_attrs = vattrs(&[
            (
                0,
                field_offset!(BorderInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(BorderInstance, radii),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(BorderInstance, color0),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(BorderInstance, color1),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(BorderInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                5,
                field_offset!(BorderInstance, grad),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                6,
                field_offset!(BorderInstance, bits),
                wgpu::VertexFormat::Uint32,
            ),
            (
                7,
                field_offset!(BorderInstance, stroke),
                wgpu::VertexFormat::Float32,
            ),
            (
                8,
                field_offset!(BorderInstance, dash),
                wgpu::VertexFormat::Float32x2,
            ),
        ]);
        let ellipse_attrs = vattrs(&[
            (
                0,
                field_offset!(EllipseInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(EllipseInstance, color0),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(EllipseInstance, color1),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(EllipseInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(EllipseInstance, grad),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                5,
                field_offset!(EllipseInstance, bits),
                wgpu::VertexFormat::Uint32,
            ),
        ]);
        let ellipse_border_attrs = vattrs(&[
            (
                0,
                field_offset!(EllipseBorderInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(EllipseBorderInstance, color0),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(EllipseBorderInstance, color1),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(EllipseBorderInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(EllipseBorderInstance, grad),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                5,
                field_offset!(EllipseBorderInstance, bits),
                wgpu::VertexFormat::Uint32,
            ),
            (
                6,
                field_offset!(EllipseBorderInstance, stroke),
                wgpu::VertexFormat::Float32,
            ),
            (
                7,
                field_offset!(EllipseBorderInstance, pad),
                wgpu::VertexFormat::Float32,
            ),
        ]);

        make_content_pipeline!(rects, "rect", RectInstance, &rect_attrs);
        make_content_pipeline!(borders, "border", BorderInstance, &border_attrs);
        make_content_pipeline!(ellipses, "ellipse", EllipseInstance, &ellipse_attrs);
        make_content_pipeline!(
            ellipse_borders,
            "ellipse_border",
            EllipseBorderInstance,
            &ellipse_border_attrs
        );

        let arc_attrs = vattrs(&[
            (
                0,
                field_offset!(ArcInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(ArcInstance, color0),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(ArcInstance, color1),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(ArcInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(ArcInstance, grad),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                5,
                field_offset!(ArcInstance, bits),
                wgpu::VertexFormat::Uint32,
            ),
            (
                6,
                field_offset!(ArcInstance, start_angle),
                wgpu::VertexFormat::Float32,
            ),
            (
                7,
                field_offset!(ArcInstance, sweep_angle),
                wgpu::VertexFormat::Float32,
            ),
            (
                8,
                field_offset!(ArcInstance, stroke),
                wgpu::VertexFormat::Float32,
            ),
            (
                9,
                field_offset!(ArcInstance, pad),
                wgpu::VertexFormat::Float32,
            ),
        ]);

        make_content_pipeline!(arcs, "arc", ArcInstance, &arc_attrs);

        let shadow_attrs = vattrs(&[
            (
                0,
                field_offset!(ShadowInstance, xywh),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                1,
                field_offset!(ShadowInstance, radii),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                2,
                field_offset!(ShadowInstance, color),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                3,
                field_offset!(ShadowInstance, fwd_mat),
                wgpu::VertexFormat::Float32x4,
            ),
            (
                4,
                field_offset!(ShadowInstance, half_px),
                wgpu::VertexFormat::Float32x2,
            ),
            (
                5,
                field_offset!(ShadowInstance, sigma_px),
                wgpu::VertexFormat::Float32x2,
            ),
        ]);
        make_content_pipeline!(shadows, "shadow", ShadowInstance, &shadow_attrs);

        // Text (mask)
        let text_mask_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("text.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/text.wgsl"))),
        });
        // Text (color)
        let text_color_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("text_color.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/text_color.wgsl"
            ))),
        });
        let text_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("text pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(text_bind_layout)],
            immediate_size: 0,
        });
        let glyph_vertex = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<GlyphInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 32,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: 48,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let make_text_pipeline = |module: &wgpu::ShaderModule, entry, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("text pipeline (mask)"),
                layout: Some(&text_pipeline_layout),
                vertex: wgpu::VertexState {
                    module,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(glyph_vertex.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(stencil_for_content.clone()),
                multisample: msaa_state,
                multiview_mask: None,
                cache: None,
            })
        };
        let text_mask = make_text_pipeline(
            &text_mask_shader,
            "fs_main",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let text_lcd = (format.has_srgb_suffix()
            && device
                .features()
                .contains(wgpu::Features::DUAL_SOURCE_BLENDING)
            && !cfg!(target_os = "android"))
        .then(|| {
            let source = concat!(
                "enable dual_source_blending;\n",
                include_str!("shaders/text.wgsl"),
                include_str!("shaders/text_lcd.wgsl.inc"),
            );
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("text LCD"),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
            });
            make_text_pipeline(
                &shader,
                "fs_lcd",
                wgpu::BlendState {
                    color: wgpu::BlendComponent {
                        src_factor: wgpu::BlendFactor::One,
                        dst_factor: wgpu::BlendFactor::OneMinusSrc1,
                        operation: wgpu::BlendOperation::Add,
                    },
                    alpha: wgpu::BlendComponent::OVER,
                },
            )
        });
        let text_color = make_text_pipeline(
            &text_mask_shader,
            "fs_color",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let image_pipeline =
            |label: &'static str, blend: wgpu::BlendState| -> wgpu::RenderPipeline {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&text_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &text_color_shader,
                        entry_point: Some("vs_main"),
                        buffers: &[Some(glyph_vertex.clone())],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &text_color_shader,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(stencil_for_content.clone()),
                    multisample: msaa_state,
                    multiview_mask: None,
                    cache: None,
                })
            };
        let image_rgba = image_pipeline(
            "image pipeline",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        // Fixed-function blend variants for `ImageBlended`, indexed like
        // `FIXED_FUNCTION_BLENDS`.
        let image_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()] =
            std::array::from_fn(|index| {
                let blend = fixed_function_blend(FIXED_FUNCTION_BLENDS[index])
                    .unwrap_or(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                image_pipeline("image pipeline (blend)", blend)
            });

        // Tinted A8 coverage composite. Same vertex attributes (GlyphInstance)
        // and bind groups (globals + texture/sampler) as the text color path,
        // sampling R8 tiles uploaded via `register_coverage_a8`.
        let coverage_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("coverage.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/coverage.wgsl"))),
        });
        let coverage = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("coverage pipeline (tinted a8)"),
            layout: Some(&text_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &coverage_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(glyph_vertex.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &coverage_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_content.clone()),
            multisample: msaa_state,
            multiview_mask: None,
            cache: None,
        });

        let blur_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blur_separable.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/blur_separable.wgsl"
            ))),
        });
        let blur_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blur pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(text_bind_layout)],
            immediate_size: 0,
        });
        let blur_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BlurInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 32,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: 48,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 4,
                    offset: 56,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 5,
                    offset: 72,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    shader_location: 6,
                    offset: 76,
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    shader_location: 7,
                    offset: 80,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let blur = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blur pipeline"),
            layout: Some(&blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blur_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(blur_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_shader,
                entry_point: Some("fs_alpha"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_content.clone()),
            multisample: msaa_state,
            multiview_mask: None,
            cache: None,
        });

        let inset_shadow = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("inset shadow pipeline"),
            layout: Some(&blur_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &blur_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(blur_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blur_shader,
                entry_point: Some("fs_inset"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_content.clone()),
            multisample: msaa_state,
            multiview_mask: None,
            cache: None,
        });

        let blur_content_pipeline = |label: &'static str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&blur_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &blur_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(blur_layout.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &blur_shader,
                    entry_point: Some("fs_color"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(stencil_for_content.clone()),
                multisample: msaa_state,
                multiview_mask: None,
                cache: None,
            })
        };
        let blur_content = blur_content_pipeline(
            "blur content pipeline",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let blur_content_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()] =
            std::array::from_fn(|index| {
                let blend = fixed_function_blend(FIXED_FUNCTION_BLENDS[index])
                    .unwrap_or(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                blur_content_pipeline("blur content pipeline (blend)", blend)
            });

        // NV12 Image Pipeline
        let image_nv12_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("image_nv12.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/image_nv12.wgsl"
            ))),
        });
        let image_nv12_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image nv12 pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(image_bind_layout_nv12)],
            immediate_size: 0,
        });
        let nv12_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Nv12Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 32,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: 48,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    shader_location: 4,
                    offset: 52,
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    shader_location: 5,
                    offset: 56,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let nv12_pipeline =
            |label: &'static str, blend: wgpu::BlendState| -> wgpu::RenderPipeline {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&image_nv12_layout),
                    vertex: wgpu::VertexState {
                        module: &image_nv12_shader,
                        entry_point: Some("vs_main"),
                        buffers: &[Some(nv12_vertex_layout.clone())],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &image_nv12_shader,
                        entry_point: Some("fs_main"),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: Some(stencil_for_content.clone()),
                    multisample: msaa_state,
                    multiview_mask: None,
                    cache: None,
                })
            };
        let image_nv12 = nv12_pipeline(
            "image nv12 pipeline",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let image_nv12_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()] =
            std::array::from_fn(|index| {
                let blend = fixed_function_blend(FIXED_FUNCTION_BLENDS[index])
                    .unwrap_or(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                nv12_pipeline("image nv12 pipeline (blend)", blend)
            });

        let clip_color_target = wgpu::ColorTargetState {
            format,
            blend: None,
            write_mask: wgpu::ColorWrites::empty(),
        };

        // Clipping
        let clip_shader_bin = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("clip_round_rect_bin.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/clip_round_rect_bin.wgsl"
            ))),
        });
        let clip_bin = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clip pipeline (bin)"),
            layout: Some(clip_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &clip_shader_bin,
                entry_point: Some("vs_main"),
                buffers: &[Some(clip_vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &clip_shader_bin,
                entry_point: Some("fs_main"),
                targets: &[Some(clip_color_target.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_clip_inc.clone()),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });
        let clip_dec = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("clip pipeline (dec)"),
            layout: Some(clip_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &clip_shader_bin,
                entry_point: Some("vs_main"),
                buffers: &[Some(clip_vertex_layout.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &clip_shader_bin,
                entry_point: Some("fs_main"),
                targets: &[Some(clip_color_target.clone())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_clip_dec.clone()),
            multisample: wgpu::MultisampleState {
                count: sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        });

        let slug = Some(slug::create_pipeline(
            device,
            format,
            sample_count,
            stencil_for_content,
        ));

        // Tessellated vector mesh pipeline (host-supplied vertex/index data).
        let mesh_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("shaders/mesh.wgsl"))),
        });
        let mesh_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(mesh_bind_layout)],
            immediate_size: 0,
        });
        let mesh_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 8,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 24,
                    format: wgpu::VertexFormat::Float32x2,
                },
            ],
        };
        let mesh_instance_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<MeshInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 4,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        let make_mesh_pipeline =
            |label: &str, depth: &wgpu::DepthStencilState, color: &wgpu::ColorTargetState| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&mesh_pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &mesh_shader,
                        entry_point: Some("vs_main"),
                        buffers: &[
                            Some(mesh_vertex_layout.clone()),
                            Some(mesh_instance_layout.clone()),
                        ],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &mesh_shader,
                        entry_point: Some("fs_main"),
                        targets: &[Some(color.clone())],
                        compilation_options: wgpu::PipelineCompilationOptions::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleList,
                        ..Default::default()
                    },
                    depth_stencil: Some(depth.clone()),
                    multisample: msaa_state,
                    multiview_mask: None,
                    cache: None,
                })
            };
        let mesh_color_target = wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let mut stencil_for_mesh = stencil_for_content.clone();
        stencil_for_mesh.stencil.front.compare = wgpu::CompareFunction::Equal;
        stencil_for_mesh.stencil.back.compare = wgpu::CompareFunction::Equal;
        let mut stencil_for_overlay = stencil_for_content.clone();
        stencil_for_overlay.stencil.front.compare = wgpu::CompareFunction::LessEqual;
        stencil_for_overlay.stencil.back.compare = wgpu::CompareFunction::LessEqual;
        let mesh = make_mesh_pipeline("mesh pipeline", &stencil_for_mesh, &mesh_color_target);
        let mesh_overlay = make_mesh_pipeline(
            "mesh overlay pipeline",
            &stencil_for_overlay,
            &mesh_color_target,
        );
        let mesh_clip_inc = make_mesh_pipeline(
            "mesh clip (inc) pipeline",
            stencil_for_clip_inc,
            &clip_color_target,
        );
        let mesh_clip_dec = make_mesh_pipeline(
            "mesh clip (dec) pipeline",
            stencil_for_clip_dec,
            &clip_color_target,
        );
        let mesh_blend_target = |blend: wgpu::BlendState| wgpu::ColorTargetState {
            format,
            blend: Some(blend),
            write_mask: wgpu::ColorWrites::ALL,
        };
        let mesh_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()] =
            std::array::from_fn(|index| {
                let mode = FIXED_FUNCTION_BLENDS[index];
                let blend = fixed_function_blend(mode).unwrap_or(wgpu::BlendState::REPLACE);
                make_mesh_pipeline(
                    match mode {
                        repose_core::BlendMode::Add => "mesh pipeline (add)",
                        repose_core::BlendMode::Multiply => "mesh pipeline (multiply)",
                        repose_core::BlendMode::Screen => "mesh pipeline (screen)",
                        repose_core::BlendMode::Darken => "mesh pipeline (darken)",
                        _ => "mesh pipeline (lighten)",
                    },
                    &stencil_for_mesh,
                    &mesh_blend_target(blend),
                )
            });
        // Projective layer composite (perspective flattening). Same
        // bind groups as the text/image path (globals + layer texture), with
        // per-instance projected corners. Like `image_rgba` it draws into the
        // parent target, so it shares the content stencil state.
        let projective_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("projective_layer.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/projective_layer.wgsl"
            ))),
        });
        let projective_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("projective layer pipeline layout"),
                bind_group_layouts: &[Some(globals_layout), Some(text_bind_layout)],
                immediate_size: 0,
            });
        let projective_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ProjectiveInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 8,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: 24,
                    format: wgpu::VertexFormat::Float32x2,
                },
                wgpu::VertexAttribute {
                    shader_location: 4,
                    offset: 32,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 5,
                    offset: 48,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 6,
                    offset: field_offset!(ProjectiveInstance, alpha),
                    format: wgpu::VertexFormat::Float32,
                },
                wgpu::VertexAttribute {
                    shader_location: 7,
                    offset: field_offset!(ProjectiveInstance, tint),
                    format: wgpu::VertexFormat::Float32x3,
                },
            ],
        };
        let projective_pipeline = |label: &'static str, blend: wgpu::BlendState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&projective_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &projective_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[Some(projective_vertex_layout.clone())],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &projective_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(blend),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: Some(stencil_for_content.clone()),
                multisample: msaa_state,
                multiview_mask: None,
                cache: None,
            })
        };
        let projective_layer = projective_pipeline(
            "projective layer composite pipeline",
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        );
        let projective_blends: [wgpu::RenderPipeline; FIXED_FUNCTION_BLENDS.len()] =
            std::array::from_fn(|index| {
                let blend = fixed_function_blend(FIXED_FUNCTION_BLENDS[index])
                    .unwrap_or(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                projective_pipeline("projective layer composite pipeline (blend)", blend)
            });

        let blend_layer_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blend_layer.wgsl"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "shaders/blend_layer.wgsl"
            ))),
        });
        let blend_layer_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blend layer pipeline layout"),
            bind_group_layouts: &[
                Some(globals_layout),
                Some(text_bind_layout),
                Some(text_bind_layout),
            ],
            immediate_size: 0,
        });
        let blend_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BlendInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: field_offset!(BlendInstance, xywh),
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: field_offset!(BlendInstance, uv),
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: field_offset!(BlendInstance, color),
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 3,
                    offset: field_offset!(BlendInstance, fwd_mat),
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 4,
                    offset: field_offset!(BlendInstance, filter_color),
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 5,
                    offset: field_offset!(BlendInstance, mode),
                    format: wgpu::VertexFormat::Uint32,
                },
                wgpu::VertexAttribute {
                    shader_location: 6,
                    offset: field_offset!(BlendInstance, filter_mode),
                    format: wgpu::VertexFormat::Uint32,
                },
            ],
        };
        let blend_layer = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("blend layer pipeline"),
            layout: Some(&blend_layer_layout),
            vertex: wgpu::VertexState {
                module: &blend_layer_shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(blend_vertex_layout)],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &blend_layer_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(stencil_for_content.clone()),
            multisample: msaa_state,
            multiview_mask: None,
            cache: None,
        });

        Self {
            rects,
            borders,
            ellipses,
            ellipse_borders,
            arcs,
            shadows,
            text_mask,
            text_lcd,
            text_color,
            image_rgba,
            image_blends,
            image_nv12,
            image_nv12_blends,
            coverage,
            blur,
            inset_shadow,
            blur_content,
            blur_content_blends,
            clip_bin,
            clip_dec,
            slug,
            mesh,
            mesh_blends,
            blend_layer,
            mesh_overlay,
            mesh_clip_inc,
            mesh_clip_dec,
            projective_layer,
            projective_blends,
        }
    }
}

/// Whether a transform must be flattened through the projective pipeline.
/// True for a non-trivial projective row (legacy `perspective` or a perspective
/// 3D rotation), and also for a bare 3D rotation: its foreshortening lives in
/// `projective_matrix()`'s linear part, which the 2D `linear()` fast path does
/// not see. Pure 2D transforms (all new fields zero) return false and keep the
/// existing instance fast path byte for byte.
fn transform_is_projective(transform: &Transform) -> bool {
    transform.rotation_x != 0.0 || transform.rotation_y != 0.0 || {
        let m = transform.projective_matrix();
        m[6] != 0.0 || m[7] != 0.0 || m[8] != 1.0
    }
}

/// Build a `ProjectiveInstance` from a full 3x3 projective map and a source
/// rect, projecting the four corners into the destination's NDC. Returns
/// `None` when the whole rect lies behind the viewer.
fn make_projective_instance(
    map: &[f32; 9],
    rect: repose_core::Rect,
    fb_w: f32,
    fb_h: f32,
    uv: [f32; 4],
    alpha: f32,
    tint: [f32; 3],
) -> Option<ProjectiveInstance> {
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.w, rect.y),
        (rect.x + rect.w, rect.y + rect.h),
        (rect.x, rect.y + rect.h),
    ];
    let mut ndc = [[0.0f32; 2]; 4];
    let mut ws = [1.0f32; 4];
    let mut all_behind = true;
    for (i, (x, y)) in corners.iter().enumerate() {
        let w_raw = map[6] * x + map[7] * y + map[8];
        let w = if w_raw.abs() < 1e-6 {
            if w_raw < 0.0 { -1e-6 } else { 1e-6 }
        } else {
            w_raw
        };
        if w > 0.0 {
            all_behind = false;
        }
        let px = (map[0] * x + map[1] * y + map[2]) / w;
        let py = (map[3] * x + map[4] * y + map[5]) / w;
        ndc[i] = [px / fb_w * 2.0 - 1.0, 1.0 - py / fb_h * 2.0];
        ws[i] = w;
    }
    if all_behind {
        return None;
    }
    Some(ProjectiveInstance {
        c0: ndc[0],
        c1: ndc[1],
        c2: ndc[2],
        c3: ndc[3],
        uv,
        w: ws,
        alpha,
        tint,
    })
}

/// AABB of a rect under the *plain affine* part of a transform (linear +
/// translation, no origin re-pivot).
fn affine_aabb(transform: &Transform, rect: &repose_core::Rect) -> repose_core::Rect {
    let m = transform.linear();
    let (tx, ty) = (transform.translate_x, transform.translate_y);
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.w, rect.y),
        (rect.x, rect.y + rect.h),
        (rect.x + rect.w, rect.y + rect.h),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        let wx = m[0] * x + m[1] * y + tx;
        let wy = m[2] * x + m[3] * y + ty;
        min_x = min_x.min(wx);
        min_y = min_y.min(wy);
        max_x = max_x.max(wx);
        max_y = max_y.max(wy);
    }
    repose_core::Rect {
        x: min_x,
        y: min_y,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    }
}

/// Convert a local-space rect + transform to NDC center-based position+size
/// plus the forward rotation/shear 2x2 (row-major `[m00, m01, m10, m11]`,
/// scale-free: scale rides in the NDC size). Shaders apply it to quad corners
/// and its adjugate/determinant inverse to sample positions.
fn rect_to_instance_ndc(
    rect: repose_core::Rect,
    transform: &Transform,
    fb_w: f32,
    fb_h: f32,
) -> ([f32; 4], [f32; 4]) {
    let cx = rect.x + rect.w * 0.5;
    let cy = rect.y + rect.h * 0.5;

    let m = transform.linear();
    let tx = m[0] * cx + m[1] * cy + transform.translate_x;
    let ty = m[2] * cx + m[3] * cy + transform.translate_y;

    let ndc_cx = (tx / fb_w) * 2.0 - 1.0;
    let ndc_cy = 1.0 - (ty / fb_h) * 2.0;
    // NDC size (after scale only, no rotation - rotation is done in shader)
    let ndc_w = (rect.w * transform.scale_x / fb_w) * 2.0;
    let ndc_h = (rect.h * transform.scale_y / fb_h) * 2.0;

    ([ndc_cx, ndc_cy, ndc_w, ndc_h], forward_rs_mat(transform))
}

/// Forward rotation+shear 2x2 (row-major, scale-free) for instance
/// attributes. Identity for untransformed content; degenerate shear (only
/// from absurd inputs) falls back to identity.
fn forward_rs_mat(transform: &Transform) -> [f32; 4] {
    let c = transform.rotate.cos();
    let s = transform.rotate.sin();
    let (hx, hy) = (transform.shear_x, transform.shear_y);
    let m = [c - s * hy, c * hx - s, s + c * hy, s * hx + c];
    if (m[0] * m[3] - m[1] * m[2]).abs() < 1e-6 {
        return [1.0, 0.0, 0.0, 1.0];
    }
    m
}

/// A segment of the frame that draws into a single render target.
#[derive(Clone)]
struct Pass {
    id: u64,
    target: PassTarget,
    /// The scissor to apply when the pass is opened.
    initial_scissor: (u32, u32, u32, u32),
    /// The currently active scissor in the translated pass. `None` means an
    /// empty intersection and all draws must be suppressed.
    active_scissor: Option<(u32, u32, u32, u32)>,
    /// `None` means `LoadOp::Load` (resume existing content);
    /// `Some(c)` means `LoadOp::Clear(c)`.
    clear_color: Option<[f32; 4]>,
    cmds: Vec<Cmd>,
}

struct LayerState {
    layer_id: u32,
    parent_target: PassTarget,
    parent_scissors: Vec<repose_core::Rect>,
    parent_root_clip: repose_core::Rect,
    parent_size: (f32, f32),
    parent_transform: Transform,
    parent_scissor: Option<(u32, u32, u32, u32)>,
    parent_clips: Vec<ActiveClip>,
    alpha: f32,
    blur: (f32, f32),
    rectangle_edge: bool,
    blend_mode: BlendMode,
    color_filter: ColorFilter,
    compositing_strategy: CompositingStrategy,
    /// Whether the layer's parent transform carries true perspective. When it
    /// does the layer is flattened through a scratch texture with the
    /// projective composite pipeline before the normal blend/filter composite.
    projective: bool,
}

/// One translator-flattened perspective layer (see
/// `push_perspective_layer`): the projective map and everything needed to
/// restore the parent target on the matching pop.
struct FlattenRecord {
    /// `transform_stack.len()` before this flatten pushed its two entries
    /// (stripped affine + layer-local shift).
    stack_len: usize,
    layer_id: u32,
    /// Full projective map (row-major 3x3): affine ancestors over the
    /// perspective node, in parent-target coordinates.
    map: [f32; 9],
    /// Layer rect in the parent target's coordinates.
    layer_rect: repose_core::Rect,
    saved_scissor_stack: Vec<repose_core::Rect>,
    saved_root: repose_core::Rect,
    saved_size: (f32, f32),
    saved_active_scissor: Option<(u32, u32, u32, u32)>,
    saved_clips: Vec<ActiveClip>,
}

/// First translator-owned flatten layer id. Producer ids start at 1 per
/// scene, so this range never collides; ids are drained from the layer pool
/// after each frame, so reuse across frames is safe.
const FLATTEN_ID_BASE: u32 = 0xF000_0000;
const MAX_GRAPHICS_LAYERS: usize = 128;
const MAX_GRAPHICS_LAYER_BYTES: u64 = 256 * 1024 * 1024;
const MAX_TRANSIENT_GRAPHICS_LAYERS: usize = 64;
const MAX_TRANSIENT_GRAPHICS_LAYER_BYTES: u64 = 128 * 1024 * 1024;
const STENCIL_BASE: u32 = 128;
const STENCIL_MAX_DEPTH: u32 = 127;

#[allow(non_snake_case)]
#[derive(Clone)]
enum Cmd {
    ClipPush {
        off: u64,
        cnt: u32,
        scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
    },
    ClipPop {
        off: u64,
        cnt: u32,
        /// Scissor restored for the draws that follow the pop (the parent clip).
        scissor: (u32, u32, u32, u32),
        /// Scissor the matching push drew its stencil pass with; the decrement
        /// must use it so both passes touch the same pixels.
        stencil_scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
    },
    Rect {
        off: u64,
        cnt: u32,
    },
    Border {
        off: u64,
        cnt: u32,
    },
    Ellipse {
        off: u64,
        cnt: u32,
    },
    EllipseBorder {
        off: u64,
        cnt: u32,
    },
    Arc {
        off: u64,
        cnt: u32,
    },
    Shadow {
        off: u64,
        cnt: u32,
    },
    GlyphsMask {
        off: u64,
        cnt: u32,
        linear: bool,
        lcd: bool,
    },
    GlyphsColor {
        off: u64,
        cnt: u32,
        linear: bool,
    },
    GlyphsVector {
        off: u64,
        cnt: u32,
    },
    ImageRgba {
        off: u64,
        cnt: u32,
        handle: u64,
        filter: ImageFilter,
        /// Bind to the repeating samplers so `ImageFit::Tile` UVs wrap.
        tile: bool,
        /// Fixed-function blend mode; `Alpha` uses `image_rgba`.
        blend: repose_core::BlendMode,
    },
    /// Composite a tinted A8 coverage tile (`SceneNode::Coverage`). The
    /// instance lives in `self.glyph_color.ring` (a `GlyphInstance`); the
    /// bind comes from the coverage registry.
    Coverage {
        off: u64,
        cnt: u32,
        handle: u64,
    },
    ImageNv12 {
        off: u64,
        cnt: u32,
        handle: u64,
        filter: ImageFilter,
        /// Fixed-function blend mode; `Alpha` uses `image_nv12`.
        blend: repose_core::BlendMode,
    },
    /// Composite a previously-rendered graphics layer back into the
    /// current target as a textured quad. The quad's vertex buffer
    /// lives in `self.glyph_color.ring` (a `GlyphInstance`). `blend` selects a
    /// fixed-function blend pipeline; `color` is the group tint/alpha applied
    /// to the layer at composite time.
    CompositeLayer {
        off: u64,
        cnt: u32,
        layer_id: u32,
        blend: repose_core::BlendMode,
        color: [f32; 4],
    },
    /// Separable gaussian blur, alpha channel only: the horizontal pass into a
    /// scratch layer, and the vertical pass that tints the result as a drop
    /// shadow. `layer_id` names the texture to sample, which is the source
    /// layer for the first pass and the scratch for the second. The quad's
    /// vertex buffer lives in `self.blur_ring` (a `BlurInstance`).
    CompositeShadow {
        off: u64,
        cnt: u32,
        layer_id: u32,
        /// Silhouette growth in px, already baked into the instance quad.
        spread_px: f32,
        inset: bool,
    },
    /// Separable gaussian blur over full RGBA, for `Modifier::blur`. Two
    /// stages exactly like [`Cmd::CompositeShadow`].
    CompositeBlur {
        off: u64,
        cnt: u32,
        layer_id: u32,
        blend: BlendMode,
    },
    /// Composite a flattened perspective layer through its projective map.
    /// The instance lives in `self.projective_ring` (a `ProjectiveInstance`
    /// with CPU-projected NDC corners); sampled from the layer's texture
    /// with perspective-correct UVs by the `projective_layer` pipeline.
    CompositeProjective {
        off: u64,
        cnt: u32,
        layer_id: u32,
        blend: BlendMode,
    },
    /// Draw a tessellated vector mesh (solid or gradient paint).
    VectorMesh {
        mesh: MeshGpu,
        uoff: u64,
        /// Byte offset of this draw's placement transforms in
        /// `mesh_instances`, and how many of them to draw.
        ioff: u64,
        icnt: u32,
        blend: repose_core::BlendMode,
    },
    /// Composite an isolated source layer over the current target with a
    /// backdrop-dependent CSS blend mode. The shader samples both textures
    /// and composites source-over by hand, so the pass runs REPLACE.
    /// `parent` records which target the composite draws into (surface or
    /// layer); the instance NDC is mapped against it, so any parent origin
    /// works.
    BlendLayer {
        off: u64,
        cnt: u32,
        src_layer: u32,
        dst_layer: Option<u32>,
        parent: PassTarget,
        scissor: (u32, u32, u32, u32),
    },
    /// Draw a screen-space overlay mesh (identity transform, device pixels).
    VectorOverlay {
        mesh: MeshGpu,
        uoff: u64,
        ioff: u64,
        icnt: u32,
    },
    /// Increment the stencil buffer with a tessellated vector mask.
    /// `difference` marks an inverse (`\iclip`-style) mask: content draws
    /// *outside* it. The counting still balances (push increments, pop
    /// decrements); only the depth bookkeeping differs (see executor).
    VectorClipPush {
        mesh: MeshGpu,
        uoff: u64,
        ioff: u64,
        icnt: u32,
        scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
    },
    /// Decrement the stencil buffer with the matching vector mask.
    VectorClipPop {
        mesh: MeshGpu,
        uoff: u64,
        ioff: u64,
        icnt: u32,
        scissor: (u32, u32, u32, u32),
        stencil_scissor: (u32, u32, u32, u32),
        difference: bool,
        applied: bool,
    },
    Callback {
        rect: repose_core::Rect,
        clip_rect: repose_core::Rect,
        scissor: (u32, u32, u32, u32),
        restore_scissor: (u32, u32, u32, u32),
        callback_id: usize,
        payload: repose_core::PaintCallbackPayload,
    },
}

/// A registered A8 coverage tile: single-channel mask sampled as coverage
/// by `SceneNode::Coverage`. Tiles are immutable; producers re-register on
/// geometry change and `remove_coverage` stale handles (unused tiles also
/// age out via the image eviction policy).
struct CoverageTex {
    // Held to keep the GPU texture alive (freed on remove/evict).
    #[allow(dead_code)]
    tex: wgpu::Texture,
    bind: wgpu::BindGroup,
    w: u32,
    h: u32,
    last_used_frame: u64,
    bytes: u64,
}

struct ImageBinds {
    linear: wgpu::BindGroup,
    nearest: wgpu::BindGroup,
    /// `ImageFit::Tile` variants, bound to repeating samplers.
    tile_linear: wgpu::BindGroup,
    tile_nearest: wgpu::BindGroup,
}

impl ImageBinds {
    fn get(&self, filter: ImageFilter, tile: bool) -> &wgpu::BindGroup {
        match (filter, tile) {
            (ImageFilter::Linear, false) => &self.linear,
            (ImageFilter::Nearest, false) => &self.nearest,
            (ImageFilter::Linear, true) => &self.tile_linear,
            (ImageFilter::Nearest, true) => &self.tile_nearest,
        }
    }
}

enum ImageTex {
    Rgba {
        tex: wgpu::Texture,
        binds: ImageBinds,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
        last_used_frame: u64,
        bytes: u64,
    },
    /// For a user-provided texture view.
    User {
        binds: ImageBinds,
        w: u32,
        h: u32,
        last_used_frame: u64,
        bytes: u64,
    },
    /// Host-owned wgpu texture presented through the image path (for
    /// example a map renderer's frame). Never evicted; replaced wholesale
    /// by newer registrations under the same handle.
    External {
        tex: wgpu::Texture,
        binds: ImageBinds,
        w: u32,
        h: u32,
        last_used_frame: u64,
    },
    Nv12 {
        tex_y: wgpu::Texture,
        tex_uv: wgpu::Texture,
        binds: ImageBinds,
        yuv_buf: wgpu::Buffer,
        w: u32,
        h: u32,
        pixel_format: PixelFormat,
        fourcc: Option<u32>,
        color_info: ColorInfo,
        external: bool,
        last_used_frame: u64,
        bytes: u64,
    },
}

impl ImageTex {
    fn evictable(&self) -> bool {
        match self {
            Self::Rgba { .. } => true,
            Self::User { .. } | Self::External { .. } => false,
            Self::Nv12 { external, .. } => !*external,
        }
    }
}

#[derive(Clone)]
struct RetainedImage {
    w: u32,
    h: u32,
    format: wgpu::TextureFormat,
    rgba: Vec<u8>,
    last_used_frame: u64,
}

struct ResolvedImageSource {
    width: f32,
    height: f32,
    uv_min: [f32; 2],
    uv_max: [f32; 2],
}

fn resolve_image_source(
    source_rect: Option<ImageSourceRect>,
    image_width: u32,
    image_height: u32,
) -> Option<ResolvedImageSource> {
    if image_width == 0 || image_height == 0 {
        return None;
    }
    let Some(source) = source_rect else {
        return Some(ResolvedImageSource {
            width: image_width as f32,
            height: image_height as f32,
            uv_min: [0.0, 0.0],
            uv_max: [1.0, 1.0],
        });
    };
    if source.is_empty() {
        return None;
    }
    let right = source.x.checked_add(source.width)?;
    let bottom = source.y.checked_add(source.height)?;
    if right > image_width || bottom > image_height {
        return None;
    }
    Some(ResolvedImageSource {
        width: source.width as f32,
        height: source.height as f32,
        uv_min: [
            source.x as f32 / image_width as f32,
            source.y as f32 / image_height as f32,
        ],
        uv_max: [
            right as f32 / image_width as f32,
            bottom as f32 / image_height as f32,
        ],
    })
}

/// Draw rect and UV range for `fit` inside `rect`.
///
/// Mirrors Compose's `PainterNode.draw`: scale the source by
/// `ContentScale.computeScaleFactor`, align the result within the bounds, then
/// clip to those bounds. Clipping remaps the UVs rather than pushing a clip
/// rect, matching what Compose's `clipToBounds` and Godot's `clip_contents`
/// produce visually without the extra pass. Modes that scale past an edge
/// (`Cover`, `FitWidth`, `FitHeight`, `None`) rely on it to stay in bounds.
fn image_fit_geometry(
    rect: repose_core::Rect,
    fit: ImageFit,
    alignment: ImageAlignment,
    source: &ResolvedImageSource,
) -> Option<(repose_core::Rect, [f32; 4])> {
    let src_w = source.width;
    let src_h = source.height;
    let dst_w = rect.w.max(0.0);
    let dst_h = rect.h.max(0.0);
    if src_w <= 0.0 || src_h <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 {
        return None;
    }

    // Slack placement inside the destination rect: `alignment` picks which
    // corner the fitted image hugs (CSS `object-position`).
    let slack = |content: f32, extent: f32| match alignment {
        ImageAlignment::Center => (extent - content) * 0.5,
        ImageAlignment::Begin => 0.0,
        ImageAlignment::End => extent - content,
    };

    // A tiled draw covers the bounds at native resolution, so its UVs run past
    // 1.0 and the sampler wraps (see address-mode selection at draw time).
    let tiled = matches!(fit, ImageFit::Tile);
    let (scale_x, scale_y) = fit.scale_factor((src_w, src_h), (dst_w, dst_h));
    let drawn = if tiled {
        repose_core::Rect {
            x: rect.x,
            y: rect.y,
            w: dst_w,
            h: dst_h,
        }
    } else {
        let (w, h) = (src_w * scale_x, src_h * scale_y);
        repose_core::Rect {
            x: rect.x + slack(w, dst_w),
            y: rect.y + slack(h, dst_h),
            w,
            h,
        }
    };

    let uv_min = source.uv_min;
    let uv_max = source.uv_max;
    let repeats = if tiled {
        [dst_w / src_w, dst_h / src_h]
    } else {
        [1.0, 1.0]
    };
    let mut uv = [
        uv_min[0],
        uv_max[1],
        uv_min[0] + (uv_max[0] - uv_min[0]) * repeats[0],
        uv_max[1] - (uv_max[1] - uv_min[1]) * repeats[1],
    ];

    let clipped = intersect(drawn, rect);
    if clipped.w <= 0.0 || clipped.h <= 0.0 {
        return None;
    }
    let du = uv[2] - uv[0];
    let dv = uv[3] - uv[1];
    uv = [
        uv[0] + du * (clipped.x - drawn.x) / drawn.w,
        uv[1] + dv * (clipped.y - drawn.y) / drawn.h,
        uv[0] + du * (clipped.x + clipped.w - drawn.x) / drawn.w,
        uv[1] + dv * (clipped.y + clipped.h - drawn.y) / drawn.h,
    ];
    Some((clipped, uv))
}

struct GlyphAtlas<K> {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    size: u32,
    next_x: u32,
    next_y: u32,
    row_h: u32,
    map: HashMap<K, GlyphInfo>,
    /// Summed `w * h` of every live entry. The pixel budget is what actually
    /// binds a shelf packer, so eviction trims on area, not entry count.
    used_area: u64,
}

impl<K> GlyphAtlas<K> {
    fn new(device: &wgpu::Device, size: u32, format: wgpu::TextureFormat) -> Self {
        let tex = glyph_atlas_texture(device, size, format);
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        Self {
            tex,
            view,
            size,
            next_x: 1,
            next_y: 1,
            row_h: 0,
            map: HashMap::new(),
            used_area: 0,
        }
    }

    fn reserve(&mut self, w: u32, h: u32, pending: &mut AtlasPending) -> Option<(u32, u32)> {
        let (x, y, row_h) = if self.next_x + w < self.size {
            (self.next_x, self.next_y, self.row_h)
        } else {
            (1, self.next_y + self.row_h, 0)
        };
        if self.map.len() >= MAX_GLYPH_ATLAS_ENTRIES {
            pending.compact = true;
        } else if x + w < self.size && y + h < self.size {
            self.next_x = x + w + 1;
            self.next_y = y;
            self.row_h = row_h.max(h + 1);
            self.used_area += u64::from(w) * u64::from(h);
            return Some((x, y));
        } else if self.size < MAX_GLYPH_ATLAS_SIZE {
            pending.grow = true;
        } else {
            pending.compact = true;
        }
        None
    }
}

/// Work an atlas could not do yet, applied at the next frame boundary. Both
/// growth and compaction re-pack the atlas, which would invalidate UVs already
/// batched into the frame in flight, so neither may run mid-frame.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum AtlasWriteKind {
    Mask,
    Lcd,
    Color,
}

impl AtlasWriteKind {
    fn bpp(self) -> u32 {
        match self {
            Self::Mask => 1,
            Self::Lcd | Self::Color => 4,
        }
    }
}

struct PendingGlyphWrite {
    kind: AtlasWriteKind,
    epoch: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    data: Vec<u8>,
}

#[derive(Default, Clone, Copy)]
struct AtlasPending {
    /// A cell did not fit and the atlas is still below its size cap.
    grow: bool,
    /// The atlas is at its cap, so the only remedy left is dropping cold
    /// entries.
    compact: bool,
}

#[derive(Clone, Copy)]
struct GlyphInfo {
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    w: f32,
    h: f32,
    left: i32,
    top: i32,
    /// `cache_touch_clock` at the last request, and the frame this glyph was
    /// last batched into. Entries in flight are never evicted: the instance
    /// buffer already holds their UVs, and a repack would move them.
    last_touch: u64,
    last_used_frame: u64,
    /// Bytes this entry accounts for in the mask atlas. Zero for LCD glyphs,
    /// whose pixels live in their own texture.
    mask_area: u64,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct MaskKey {
    glyph: repose_text::CacheKey,
    bin_x: u8,
    hinted: bool,
    lcd: bool,
}

#[derive(Clone)]
struct GlyphAtlasBindings {
    nearest: wgpu::BindGroup,
    linear: wgpu::BindGroup,
}

impl GlyphAtlasBindings {
    fn select(&self, linear: bool) -> &wgpu::BindGroup {
        if linear { &self.linear } else { &self.nearest }
    }
}

/// Instance data for one shape. The brush enums share `bits` rather than
/// taking a varying each, and `grad_p0`/`grad_p1` merge into one `grad`
/// vector, to keep the fragment stage inside the varying budget that
/// `field_offset!` in `Pipelines::create` derives the attribute table from.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RectInstance {
    xywh: [f32; 4],
    radii: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    fwd_mat: [f32; 4],
    grad: [f32; 4],
    bits: u32,
    _pad: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BorderInstance {
    xywh: [f32; 4],
    radii: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    fwd_mat: [f32; 4],
    grad: [f32; 4],
    bits: u32,
    stroke: f32,
    dash: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ShadowInstance {
    xywh: [f32; 4],
    radii: [f32; 4],
    color: [f32; 4],
    fwd_mat: [f32; 4],
    half_px: [f32; 2],
    sigma_px: [f32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EllipseInstance {
    xywh: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    fwd_mat: [f32; 4],
    grad: [f32; 4],
    bits: u32,
    _pad: [f32; 1],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct EllipseBorderInstance {
    xywh: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    fwd_mat: [f32; 4],
    grad: [f32; 4],
    bits: u32,
    stroke: f32,
    pad: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ArcInstance {
    xywh: [f32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    fwd_mat: [f32; 4],
    grad: [f32; 4],
    bits: u32,
    start_angle: f32,
    sweep_angle: f32,
    stroke: f32,
    pad: f32,
    _pad: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GlyphInstance {
    xywh: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    fwd_mat: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlurInstance {
    xywh: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    sigma_px: [f32; 2],
    fwd_mat: [f32; 4],
    axis: u32,
    edge_mode: u32,
    /// Corner radii, in source texels, shaping the blurred silhouette. All zero
    /// leaves it unshaped. Read only by the source-reading axis; the axis that
    /// samples the scratch must leave this zero.
    shape: [f32; 4],
}

/// Projective layer-composite instance: the four layer-rect corners projected
/// to NDC (`c0..c3`, counter-clockwise from top-left) with their homogeneous
/// `w`, the layer-texture uv bounds, and a group alpha. Matches
/// `projective_layer.wgsl` (offsets: c0@0 c1@8 c2@16 c3@24 uv@32 w@48
/// alpha@64; stride 80).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjectiveInstance {
    c0: [f32; 2],
    c1: [f32; 2],
    c2: [f32; 2],
    c3: [f32; 2],
    uv: [f32; 4],
    w: [f32; 4],
    alpha: f32,
    /// Group tint (linear RGB) multiplied into the layer color at composite.
    tint: [f32; 3],
}

/// CPU-computed Y′CbCr -> R′G′B′ transform uploaded as a uniform buffer.
/// Layout matches the WGSL `YuvTransform` struct (5 × vec4<f32>).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct YuvTransformRaw {
    row0: [f32; 4],
    row1: [f32; 4],
    row2: [f32; 4],
    b: [f32; 4],
    transfer: [f32; 4],
}

fn make_yuv_transform_raw(color_info: ColorInfo, pixel_format: PixelFormat) -> YuvTransformRaw {
    let yuv = color_info.to_yuv_transform();
    let sample_scale = match pixel_format {
        PixelFormat::P010 => 65535.0 / (64.0 * 1020.0),
        _ => 1.0,
    };
    let transfer_mode = match color_info.transfer {
        repose_core::color::Transfer::Srgb => 0.0,
        repose_core::color::Transfer::Bt709 => 1.0,
        repose_core::color::Transfer::Linear => 2.0,
        repose_core::color::Transfer::Pq => 3.0,
        repose_core::color::Transfer::Hlg => 4.0,
    };
    YuvTransformRaw {
        row0: [yuv.m[0][0], yuv.m[0][1], yuv.m[0][2], 0.0],
        row1: [yuv.m[1][0], yuv.m[1][1], yuv.m[1][2], 0.0],
        row2: [yuv.m[2][0], yuv.m[2][1], yuv.m[2][2], 0.0],
        b: [yuv.b[0], yuv.b[1], yuv.b[2], sample_scale],
        transfer: [transfer_mode, 0.0, 0.0, 0.0],
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Nv12Instance {
    xywh: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    uv_x_offset: f32,
    uv_y_offset: f32,
    fwd_mat: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ClipInstance {
    xywh: [f32; 4],
    radii: [f32; 4],
    fwd_mat: [f32; 4],
}

/// Backdrop-blend composite instance: a `GlyphInstance`-shaped quad plus the
/// `BlendMode` discriminant consumed by `blend_layer.wgsl`. `color` carries the
/// group tint/alpha applied to the source before blending; `filter_color` and
/// `filter_mode` apply an optional color filter to the source first (mode 0 =
/// none). Matches the WGSL `vs_main` inputs.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct BlendInstance {
    xywh: [f32; 4],
    uv: [f32; 4],
    color: [f32; 4],
    fwd_mat: [f32; 4],
    filter_color: [f32; 4],
    mode: u32,
    filter_mode: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshVertex {
    pos: [f32; 2],
    color: [f32; 4],
    uv: [f32; 2],
}

#[derive(Clone)]
struct MeshGpu {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    vertex_count: u32,
    index_count: u32,
    bytes: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MeshCacheKey {
    source: usize,
    index: usize,
    kind: u8,
    vertex_len: usize,
    index_len: usize,
}

#[derive(Clone)]
enum MeshOwner {
    Object(Arc<repose_core::VectorMeshData>),
    Overlay(Arc<[repose_core::VectorMeshData]>),
    Shape(Arc<ShapePath>, u32, Option<u32>, u8),
}

struct MeshCacheEntry {
    owner: MeshOwner,
    gpu: MeshGpu,
    last_used_frame: u64,
    last_touch_frame: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct SlugDrawKey {
    cache_key: repose_text::CacheKey,
    fill: bool,
    /// The stroke parameters themselves, not a digest of them: a hash
    /// collision here would serve another stroke's tessellation.
    stroke: Option<slug::StrokeTessKey>,
    transform: [u32; 11],
    origin: [u32; 2],
    px_bits: u32,
    target: [u32; 2],
    color: [u32; 4],
}

struct SlugDrawCacheEntry {
    vertices: Arc<[slug::TessVertex]>,
    bytes: u64,
    last_used_frame: u64,
    last_touch_frame: u64,
}

/// Vector outline for one glyph, cached so repeated text at the same size does
/// not re-run outline extraction. `commands` is `None` for glyphs the extractor
/// rejects; that negative result is cached too, so a bad glyph is not retried.
struct GlyphOutlineEntry {
    commands: Option<Arc<[repose_text::Command]>>,
    last_touch: u64,
}

/// Drop least-recently-used atlas entries until the live set fits `target_area`
/// pixels, skipping glyphs batched into the frame in flight. Never empties the
/// atlas, so a repack always has something left to pack around. Returns false
/// when nothing is evictable.
fn evict_atlas_lru<K: Clone + Eq + std::hash::Hash>(
    map: &mut HashMap<K, GlyphInfo>,
    used_area: &mut u64,
    frame_index: u64,
    target_area: u64,
) -> bool {
    let mut victims: Vec<(u64, K)> = map
        .iter()
        // Keep this frame's and the previous frame's glyphs: compaction runs
        // after the frame counter advances, so last frame's batch would
        // otherwise be evictable while still in flight.
        .filter(|(_, info)| info.last_used_frame.saturating_add(1) < frame_index)
        .map(|(key, info)| (info.last_touch, key.clone()))
        .collect();
    if victims.is_empty() {
        return false;
    }
    // Ties are equally cold, so their relative order does not matter.
    victims.sort_unstable_by_key(|victim| victim.0);
    let mut evicted = false;
    for (_, key) in victims {
        if *used_area <= target_area || map.len() <= 1 {
            break;
        }
        if let Some(info) = map.remove(&key) {
            *used_area = used_area.saturating_sub(glyph_cell_area(&info));
            evicted = true;
        }
    }
    evicted
}

/// Pixels a packed cell occupies. `w`/`h` are exact small integers by the time
/// they reach `GlyphInfo`, so the round trip through `f32` is lossless.
fn glyph_cell_area(info: &GlyphInfo) -> u64 {
    info.mask_area
}

/// Remember that a glyph had no room, so it is skipped instead of re-rasterized
/// every frame until the next repack. Capped like the failure sets; dropping
/// the oldest entries only costs an earlier retry.
fn defer_atlas_glyph<K: Eq + std::hash::Hash>(deferred: &mut HashSet<K>, key: K) {
    if deferred.len() >= MAX_GLYPH_ATLAS_ENTRIES {
        deferred.clear();
    }
    deferred.insert(key);
}

/// What one slug draw cache entry really costs: the vertex array plus the key,
/// the entry record and the map slot holding it. Charging only the array makes
/// the byte budget silently optimistic.
fn slug_draw_cache_entry_bytes(vertices: usize) -> u64 {
    let per_entry = (std::mem::size_of::<SlugDrawKey>()
        + std::mem::size_of::<SlugDrawCacheEntry>()
        + std::mem::size_of::<(SlugDrawKey, SlugDrawCacheEntry)>()) as u64;
    u64::try_from(vertices)
        .ok()
        .and_then(|count| count.checked_mul(std::mem::size_of::<slug::TessVertex>() as u64))
        .and_then(|payload| payload.checked_add(per_entry))
        .unwrap_or(u64::MAX)
}

/// Per-draw vector mesh uniform. Field order and every member width are
/// load-bearing: the WGSL `MeshUniform` in `shaders/mesh.wgsl` must match it
/// member for member, and uniform address space forces 16-byte alignment, so
/// the two-point gradient endpoints are padded out to `vec4`s and the stop
/// table is one `vec4` per colour plus four offsets per `vec4` (never a bare
/// `array<f32>`). `paint.z` carries the live stop count (0..=8).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshUniform {
    paint: [u32; 4],
    color0: [f32; 4],
    color1: [f32; 4],
    grad_start: [f32; 2],
    _p3: [f32; 2],
    grad_end: [f32; 2],
    _p4: [f32; 2],
    stop_colors: [[f32; 4]; MAX_GRADIENT_STOPS],
    stop_offsets: [[f32; 4]; MAX_GRADIENT_STOPS / 4],
}

/// Bytes `MeshUniform` occupies. `tests::mesh_uniform_matches_the_wgsl_member_layout`
/// parses `shaders/mesh.wgsl` and checks every member offset and the total
/// size against the struct, so the two halves cannot drift apart.
const MESH_UNIFORM_BYTES: usize = 240;
const _: () = assert!(std::mem::size_of::<MeshUniform>() == MESH_UNIFORM_BYTES);

const MESH_UNIFORM_CAP: u64 = 4 * 1024 * 1024;

/// One placement of a mesh, as a per-instance vertex record. Slot order is the
/// canonical `[A, B, tx, C, D, ty]` consumed by `vs_main`: rows land in
/// `xf0`/`xf1`, matching `combine_mesh_affine` and `mesh_aabb`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeshInstance {
    xf0: [f32; 4],
    xf1: [f32; 4],
}

impl MeshInstance {
    fn new(affine: [f32; 6]) -> Self {
        Self {
            xf0: [affine[0], affine[1], affine[2], 0.0],
            xf1: [affine[3], affine[4], affine[5], 0.0],
        }
    }
}

/// Placement records per frame. 32 B each, so this holds 262144 placements -
/// far past a dense 2D frame, and past the point where the CPU-side walk is
/// the bottleneck rather than the draw count.
const MESH_INSTANCE_CAP: u64 = 8 * 1024 * 1024;

/// Canonical identity placement, for meshes already baked in world space
/// (vector clips and screen-space overlays).
const IDENTITY_AFFINE: [f32; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
const MAX_RETAINED_IMAGE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_RETAINED_IMAGES: usize = 512;
const MAX_BLEND_SNAPSHOT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_BLEND_SNAPSHOT_POOL_ENTRIES: usize = 64;
const MAX_GLYPH_ATLAS_ENTRIES: usize = 32768;
/// Hard ceiling on atlas edge length. Past this the atlas is compacted instead
/// of grown, dropping least-recently-used glyphs.
const MAX_GLYPH_ATLAS_SIZE: u32 = 4096;
/// Fraction of the live set a compaction keeps. Trimming to a fraction of the
/// current area (rather than an absolute budget) guarantees a repack always
/// reclaims shelf space, even when the atlas is only a few large glyphs deep.
const ATLAS_COMPACT_KEEP_NUM: u64 = 3;
const ATLAS_COMPACT_KEEP_DEN: u64 = 4;
/// Minimum frames between compactions. A working set that genuinely exceeds
/// atlas capacity then costs a few missing glyphs per interval instead of
/// re-uploading the whole atlas every frame.
const ATLAS_COMPACT_MIN_FRAME_INTERVAL: u64 = 30;
const MAX_GPU_RESOURCE_BYTES: u64 = 1024 * 1024 * 1024;
const MAX_UPLOAD_RING_BYTES: u64 = 64 * 1024 * 1024;
const MAX_MESH_CACHE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_MESH_CACHE_ENTRIES: usize = 512;
const MAX_SLUG_DRAW_CACHE_ENTRIES: usize = 2048;
const MAX_SLUG_DRAW_CACHE_BYTES: u64 = 32 * 1024 * 1024;
const MAX_GLYPH_OUTLINE_CACHE_ENTRIES: usize = 4096;
const MAX_IMAGE_DECODE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_CALLBACK_SCOPES: usize = 256;
const NV12_FOURCC: u32 = 0x3231_564e;
const P010_FOURCC: u32 = 0x3031_3050;

fn canonical_fourcc(format: PixelFormat) -> u32 {
    match format {
        PixelFormat::P010 => P010_FOURCC,
        _ => NV12_FOURCC,
    }
}

impl MeshUniform {
    fn identity() -> Self {
        Self {
            paint: [0; 4],
            color0: [0.0; 4],
            color1: [0.0; 4],
            grad_start: [0.0; 2],
            _p3: [0.0; 2],
            grad_end: [0.0; 2],
            _p4: [0.0; 2],
            stop_colors: [[0.0; 4]; MAX_GRADIENT_STOPS],
            stop_offsets: [[0.0; 4]; MAX_GRADIENT_STOPS / 4],
        }
    }
}

/// Colours, packed offsets and the live count, ready for `MeshUniform`.
type PackedStops = (
    [[f32; 4]; MAX_GRADIENT_STOPS],
    [[f32; 4]; MAX_GRADIENT_STOPS / 4],
    u32,
);

/// Packs a stop table for the uniform: one `vec4` per colour, four offsets per
/// `vec4`, plus the live count (0..=8). Offsets are clamped to `0..=1` and
/// forced non-decreasing so the shader can scan them in order without sorting;
/// a NaN offset folds to the previous stop's (`f32::max` drops NaN). Order is
/// otherwise preserved, so repeated offsets stay a hard stop at that position.
fn pack_gradient_stops(stops: &GradientStops) -> PackedStops {
    let mut stop_colors = [[0.0f32; 4]; MAX_GRADIENT_STOPS];
    let mut flat = [0.0f32; MAX_GRADIENT_STOPS];
    let mut count = 0u32;
    let mut prev = 0.0f32;
    for ((color, offset), stop) in stop_colors
        .iter_mut()
        .zip(flat.iter_mut())
        .zip(stops.as_slice())
    {
        let clamped = stop.offset.clamp(0.0, 1.0).max(prev);
        prev = clamped;
        *color = stop.color.to_linear();
        *offset = clamped;
        count += 1;
    }
    let mut stop_offsets = [[0.0f32; 4]; MAX_GRADIENT_STOPS / 4];
    for (dst, src) in stop_offsets.iter_mut().zip(flat.as_chunks::<4>().0) {
        *dst = *src;
    }
    (stop_colors, stop_offsets, count)
}

fn mesh_uniform_from_paint(paint: &repose_core::PaintDesc) -> MeshUniform {
    let no_stops = GradientStops::default();
    let (paint_type, paint_kind, stops, color0, color1, grad_start, grad_end) = match paint {
        repose_core::PaintDesc::Solid => {
            (0u32, 0u32, no_stops, [0.0; 4], [0.0; 4], [0.0; 2], [0.0; 2])
        }
        repose_core::PaintDesc::Linear {
            start,
            end,
            start_color,
            end_color,
        } => (
            1u32,
            0u32,
            no_stops,
            start_color.to_linear(),
            end_color.to_linear(),
            [start.x, start.y],
            [end.x, end.y],
        ),
        repose_core::PaintDesc::Radial {
            center,
            radius,
            start_color,
            end_color,
        } => (
            1u32,
            1u32,
            no_stops,
            start_color.to_linear(),
            end_color.to_linear(),
            [center.x, center.y],
            [radius.max(0.0), 0.0],
        ),
        repose_core::PaintDesc::Sweep {
            center,
            start_color,
            end_color,
        } => (
            1u32,
            2u32,
            no_stops,
            start_color.to_linear(),
            end_color.to_linear(),
            [center.x, center.y],
            [0.0, 0.0],
        ),
        repose_core::PaintDesc::LinearStops { start, end, stops } => (
            1u32,
            3u32,
            *stops,
            [0.0; 4],
            [0.0; 4],
            [start.x, start.y],
            [end.x, end.y],
        ),
        repose_core::PaintDesc::RadialStops {
            center,
            radius,
            stops,
        } => (
            1u32,
            4u32,
            *stops,
            [0.0; 4],
            [0.0; 4],
            [center.x, center.y],
            [radius.max(0.0), 0.0],
        ),
        _ => (0u32, 0u32, no_stops, [0.0; 4], [0.0; 4], [0.0; 2], [0.0; 2]),
    };
    let (stop_colors, stop_offsets, count) = pack_gradient_stops(&stops);
    MeshUniform {
        paint: [paint_type, paint_kind, count, 0],
        color0,
        color1,
        grad_start,
        _p3: [0.0; 2],
        grad_end,
        _p4: [0.0; 2],
        stop_colors,
        stop_offsets,
    }
}

fn combine_mesh_affine(current: &Transform, mesh: [f32; 6]) -> [f32; 6] {
    let cm = current.linear();
    let (cm00, cm01, cm10, cm11) = (cm[0], cm[1], cm[2], cm[3]);
    let mm00 = mesh[0];
    let mm01 = mesh[1];
    let mm10 = mesh[2];
    let mm11 = mesh[3];
    let mtx = mesh[4];
    let mty = mesh[5];
    let r00 = cm00 * mm00 + cm01 * mm10;
    let r01 = cm00 * mm01 + cm01 * mm11;
    let r10 = cm10 * mm00 + cm11 * mm10;
    let r11 = cm10 * mm01 + cm11 * mm11;
    let tx = cm00 * mtx + cm01 * mty + current.translate_x;
    let ty = cm10 * mtx + cm11 * mty + current.translate_y;
    // Canonical slot order consumed by `MeshUniform`/shader and `mesh_aabb`:
    // [A, B, tx, C, D, ty] where world = [[A,B],[C,D]] * local + (tx, ty).
    [r00, r01, tx, r10, r11, ty]
}

/// True when this mesh+paint+blend combination cannot be drawn straight into
/// the current pass: a backdrop-dependent mode always needs its own isolated
/// source layer, and a fixed-function blend needs one too when the geometry or
/// paint is translucent (the pipeline would otherwise blend against itself).
/// Such draws cannot share an instance run, so they take the per-placement
/// path.
fn mesh_blend_needs_isolation(
    blend: repose_core::BlendMode,
    mesh: &repose_core::VectorMeshData,
    paint: &repose_core::PaintDesc,
) -> bool {
    if blend.needs_isolation() {
        return true;
    }
    let paint_alpha = match paint {
        repose_core::PaintDesc::Linear {
            start_color,
            end_color,
            ..
        }
        | repose_core::PaintDesc::Radial {
            start_color,
            end_color,
            ..
        }
        | repose_core::PaintDesc::Sweep {
            start_color,
            end_color,
            ..
        } => Some(start_color.3.min(end_color.3) as f32 / 255.0),
        repose_core::PaintDesc::LinearStops { stops, .. }
        | repose_core::PaintDesc::RadialStops { stops, .. } => Some(stops.min_alpha()),
        _ => None,
    };
    matches!(
        blend,
        repose_core::BlendMode::Add
            | repose_core::BlendMode::Multiply
            | repose_core::BlendMode::Screen
            | repose_core::BlendMode::Darken
            | repose_core::BlendMode::Lighten
    ) && (mesh.vertices.iter().any(|vertex| vertex.color[3] < 0.9999)
        || paint_alpha.is_some_and(|alpha| alpha < 0.9999))
}

fn mesh_aabb(mesh: &repose_core::VectorMeshData, affine: [f32; 6]) -> repose_core::Rect {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for v in mesh.vertices.iter() {
        let x = affine[0] * v.pos[0] + affine[1] * v.pos[1] + affine[2];
        let y = affine[3] * v.pos[0] + affine[4] * v.pos[1] + affine[5];
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }
    let w = (max_x - min_x).max(0.0);
    let h = (max_y - min_y).max(0.0);
    if !min_x.is_finite() || !min_y.is_finite() {
        return repose_core::Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    repose_core::Rect {
        x: min_x,
        y: min_y,
        w,
        h,
    }
}

fn quantize_subpixel_x(x: f32) -> (i32, u8) {
    let quarters = (x * 4.0).round() as i32;
    (quarters.div_euclid(4), quarters.rem_euclid(4) as u8)
}

impl WgpuSceneRenderer {
    /// Construct a renderer for `output_format` with `msaa_samples` samples.
    ///
    /// Validates what is checkable without an adapter: `wgpu` only accepts
    /// sample counts of 1, 2, 4, 8 or 16, and an unrenderable or
    /// unblendable output format fails later as a validation error rather
    /// than here. Prefer
    /// [`try_from_device_with_adapter`](Self::try_from_device_with_adapter)
    /// whenever an adapter is available - it also checks the format's
    /// render-attachment, blend and multisample-resolve support and picks a
    /// supported sample count.
    pub fn from_device(
        device: wgpu::Device,
        queue: wgpu::Queue,
        output_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> anyhow::Result<Self> {
        validate_sample_count("msaa_samples", msaa_samples)?;
        Self::from_device_with_working_space_msaa(
            device,
            queue,
            output_format,
            msaa_samples,
            msaa_samples,
        )
    }

    /// Validated constructor with an adapter: rejects an output format that
    /// cannot back the UI pipelines and clamps `requested_msaa` to the
    /// largest supported count at or below it.
    pub fn try_from_device_with_adapter(
        adapter: &wgpu::Adapter,
        device: wgpu::Device,
        queue: wgpu::Queue,
        output_format: wgpu::TextureFormat,
        requested_msaa: u32,
    ) -> anyhow::Result<Self> {
        let msaa = pick_surface_msaa(adapter, output_format, requested_msaa);
        validate_render_target_format(adapter, output_format, msaa)?;
        let working_space_msaa =
            pick_surface_msaa_for_mode(adapter, wgpu::TextureFormat::Rgba16Float, msaa, true);
        let mut renderer = Self::from_device_with_working_space_msaa(
            device,
            queue,
            output_format,
            msaa,
            working_space_msaa,
        )?;
        // Only the adapter knows the device's downlevel capabilities, so
        // publish them for callbacks to read via
        // `resources.get::<wgpu::DownlevelCapabilities>()`.
        renderer
            .callback_resources
            .insert(adapter.get_downlevel_capabilities());
        Ok(renderer)
    }

    /// Point the renderer at a surface whose texture format differs from
    /// [`Self::output_format`], as a canvas configured with `viewFormats` does.
    /// Call this before the first frame.
    pub fn with_surface_format(
        mut self,
        surface_format: wgpu::TextureFormat,
    ) -> anyhow::Result<Self> {
        if surface_format != self.output_format
            && surface_format.add_srgb_suffix() != self.output_format
        {
            anyhow::bail!(
                "surface format {surface_format:?} cannot be reinterpreted as {:?}",
                self.output_format
            );
        }
        if self.surface_format != surface_format {
            self.surface_format = surface_format;
            self.recreate_msaa_and_depth_stencil();
        }
        Ok(self)
    }

    pub fn from_device_with_working_space_msaa(
        device: wgpu::Device,
        queue: wgpu::Queue,
        output_format: wgpu::TextureFormat,
        msaa_samples: u32,
        working_space_msaa_samples: u32,
    ) -> anyhow::Result<Self> {
        validate_sample_count("msaa_samples", msaa_samples)?;
        validate_sample_count("working_space_msaa_samples", working_space_msaa_samples)?;
        let msaa_samples = msaa_samples.max(1);
        let working_space_msaa_samples = working_space_msaa_samples.max(1);
        let mesh_uniform_size = std::mem::size_of::<MeshUniform>() as u64;
        let base_mesh_alignment =
            u64::from(device.limits().min_uniform_buffer_offset_alignment).max(4);
        let mesh_uniform_alignment = mesh_uniform_stride(mesh_uniform_size, base_mesh_alignment);
        let mesh_instance_cap = MESH_INSTANCE_CAP
            .min(device.limits().max_buffer_size)
            .max(4);
        let mesh_uniform_cap = align_up(
            MESH_UNIFORM_CAP
                .min(device.limits().max_buffer_size)
                .max(mesh_uniform_alignment),
            base_mesh_alignment,
        )
        .unwrap_or(mesh_uniform_alignment);
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals buf"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals bind"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buf.as_entire_binding(),
            }],
        });
        let globals_staging_cap =
            (64 * std::mem::size_of::<Globals>() as u64).max(std::mem::size_of::<Globals>() as u64);
        let globals_staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals staging"),
            size: globals_staging_cap,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });

        let shape_stops_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("shape gradient stops layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                }],
            });
        let shape_stops_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("shape gradient stops"),
            size: wgpu::Extent3d {
                width: SHAPE_STOPS_TEXELS,
                height: MAX_SHAPE_GRADIENT_TABLES,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shape_stops_view = shape_stops_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let shape_stops_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("shape gradient stops bind"),
            layout: &shape_stops_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&shape_stops_view),
            }],
        });

        let ds_format = wgpu::TextureFormat::Depth24PlusStencil8;

        let stencil_for_content = wgpu::DepthStencilState {
            format: ds_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: wgpu::StencilFaceState {
                    // Equal (not LessEqual): inverse (`Difference`) vector
                    // masks work by keeping the depth while incrementing the
                    // masked pixels, so content must test exact equality.
                    // Outcomes match LessEqual everywhere except pre-existing
                    // stencil leaks, which now fail visibly instead of
                    // drawing through (unbalanced clips already warn).
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                },
                back: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Equal,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::Keep,
                },
                read_mask: 0xFF,
                write_mask: 0x00,
            },
            bias: wgpu::DepthBiasState::default(),
        };

        let stencil_for_clip_inc = wgpu::DepthStencilState {
            format: ds_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::IncrementClamp,
                },
                back: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::IncrementClamp,
                },
                read_mask: 0xFF,
                write_mask: 0xFF,
            },
            bias: wgpu::DepthBiasState::default(),
        };

        let stencil_for_clip_dec = wgpu::DepthStencilState {
            format: ds_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState {
                front: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::DecrementClamp,
                },
                back: wgpu::StencilFaceState {
                    compare: wgpu::CompareFunction::Always,
                    fail_op: wgpu::StencilOperation::Keep,
                    depth_fail_op: wgpu::StencilOperation::Keep,
                    pass_op: wgpu::StencilOperation::DecrementClamp,
                },
                read_mask: 0xFF,
                write_mask: 0xFF,
            },
            bias: wgpu::DepthBiasState::default(),
        };

        let _multisample_state = wgpu::MultisampleState {
            count: msaa_samples,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };

        // PIPELINES

        // Single shared sampler for images/text
        let image_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image/text sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let image_sampler_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image nearest sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // `ImageFit::Tile` emits UVs past 1.0 and relies on wrapping, so it
        // needs its own samplers rather than the clamped pair above.
        let image_sampler_repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image repeat sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let image_sampler_repeat_nearest = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image repeat nearest sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // linear filtering only blurs them; nearest keeps the blit crisp.
        let layer_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("layer nearest sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        // Linear taps for Gaussian blur/shadow passes; nearest is kept for
        // the sharp 1:1 layer composite.
        let layer_sampler_linear = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("layer linear sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        // Layout for Text / RGBA Images (Texture + Sampler)
        let text_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("text/rgba bind layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        // We reuse this for RGBA images for simplicity, or create a distinct one
        let image_bind_layout_rgba = text_bind_layout.clone();

        // Layout for NV12 Images (TextureY + TextureUV + Sampler + YuvTransform uniform)
        let image_bind_layout_nv12 =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("image bind layout nv12"),
                entries: &[
                    // Y plane
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    // UV plane
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    // Sampler
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    // YUV transform uniform buffer
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });

        // Clipping layout
        let clip_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("clip pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let clip_vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ClipInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &[
                wgpu::VertexAttribute {
                    shader_location: 0,
                    offset: 0,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 1,
                    offset: 16,
                    format: wgpu::VertexFormat::Float32x4,
                },
                wgpu::VertexAttribute {
                    shader_location: 2,
                    offset: 32,
                    format: wgpu::VertexFormat::Float32x4,
                },
            ],
        };
        // Bind layout for per-draw vector mesh uniforms (dynamic offset).
        let mesh_bind_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh uniform layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(mesh_uniform_size),
                },
                count: None,
            }],
        });
        let mesh_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh uniform buffer"),
            size: mesh_uniform_cap,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mesh_instance_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh instance buffer"),
            size: mesh_instance_cap,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mesh_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh uniform bind"),
            layout: &mesh_bind_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &mesh_uniform_buf,
                    offset: 0,
                    size: NonZeroU64::new(mesh_uniform_size),
                }),
            }],
        });

        // Two sets of pipelines: one for the MSAA surface pass, one for layer
        // render-to-texture passes (sample_count = 1).
        let surface_pipes = Pipelines::create(
            &device,
            output_format,
            msaa_samples,
            &globals_layout,
            &shape_stops_layout,
            &text_bind_layout,
            &image_bind_layout_nv12,
            &clip_pipeline_layout,
            &stencil_for_content,
            &stencil_for_clip_inc,
            &stencil_for_clip_dec,
            &clip_vertex_layout,
            &mesh_bind_layout,
        );
        let working_space_pipes = Pipelines::create(
            &device,
            wgpu::TextureFormat::Rgba16Float,
            working_space_msaa_samples,
            &globals_layout,
            &shape_stops_layout,
            &text_bind_layout,
            &image_bind_layout_nv12,
            &clip_pipeline_layout,
            &stencil_for_content,
            &stencil_for_clip_inc,
            &stencil_for_clip_dec,
            &clip_vertex_layout,
            &mesh_bind_layout,
        );
        let layer_pipes = if msaa_samples == 1 {
            surface_pipes.clone()
        } else {
            Pipelines::create(
                &device,
                output_format,
                1,
                &globals_layout,
                &shape_stops_layout,
                &text_bind_layout,
                &image_bind_layout_nv12,
                &clip_pipeline_layout,
                &stencil_for_content,
                &stencil_for_clip_inc,
                &stencil_for_clip_dec,
                &clip_vertex_layout,
                &mesh_bind_layout,
            )
        };
        let working_space_layer_pipes = if working_space_msaa_samples == 1 {
            working_space_pipes.clone()
        } else {
            Pipelines::create(
                &device,
                wgpu::TextureFormat::Rgba16Float,
                1,
                &globals_layout,
                &shape_stops_layout,
                &text_bind_layout,
                &image_bind_layout_nv12,
                &clip_pipeline_layout,
                &stencil_for_content,
                &stencil_for_clip_inc,
                &stencil_for_clip_dec,
                &clip_vertex_layout,
                &mesh_bind_layout,
            )
        };

        // Vector glyph rendering always available with tessellation+MSAA approach.
        let slug_enabled = true;

        // Blur composite ring (for graphics-layer drop shadows)
        let blur_ring = UploadRing::new(
            &device,
            "blur ring",
            1024 * 1024,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );

        // Atlases
        let atlas_mask = init_atlas_mask(&device);
        let atlas_color = init_atlas_color(&device);
        let atlas_bindings = |view| {
            glyph_atlas_bindings(
                &device,
                &text_bind_layout,
                view,
                &image_sampler_nearest,
                &image_sampler,
            )
        };
        let atlas_mask_bind = atlas_bindings(&atlas_mask.view);
        let atlas_color_bind = atlas_bindings(&atlas_color.view);

        // Upload rings
        let ring_rect = UploadRing::new(
            &device,
            "ring rect",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_border = UploadRing::new(
            &device,
            "ring border",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_ellipse = UploadRing::new(
            &device,
            "ring ellipse",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_ellipse_border = UploadRing::new(
            &device,
            "ring ellipse border",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_arc = UploadRing::new(
            &device,
            "ring arc",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_shadow = UploadRing::new(
            &device,
            "ring shadow",
            1 << 18,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_glyph_mask = UploadRing::new(
            &device,
            "ring glyph mask",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_glyph_color = UploadRing::new(
            &device,
            "ring glyph color",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_slug = UploadRing::new(
            &device,
            "ring slug",
            1 << 22,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_clip = UploadRing::new(
            &device,
            "ring clip",
            1 << 16,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let blend_ring = UploadRing::new(
            &device,
            "ring blend",
            1 << 16,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_projective = UploadRing::new(
            &device,
            "ring projective",
            1 << 16,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let ring_nv12 = UploadRing::new(
            &device,
            "ring nv12",
            1 << 20,
            wgpu::BufferUsages::VERTEX
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        // Placeholder textures
        let depth_stencil_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("temp ds"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_stencil_view =
            depth_stencil_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let mut renderer = WgpuSceneRenderer {
            device,
            queue,
            output_format,
            surface_format: output_format,
            output_width: 0,
            output_height: 0,
            pixels_per_point: 1.0,

            surface_pipes,
            working_space_pipes,
            layer_pipes,
            working_space_layer_pipes,

            rects: InstancedPipe::new(ring_rect),
            borders: InstancedPipe::new(ring_border),
            ellipses: InstancedPipe::new(ring_ellipse),
            ellipse_borders: InstancedPipe::new(ring_ellipse_border),
            arcs: InstancedPipe::new(ring_arc),
            shadows: InstancedPipe::new(ring_shadow),
            glyph_mask: InstancedPipe::new(ring_glyph_mask),
            glyph_color: InstancedPipe::new(ring_glyph_color),

            text_bind_layout,

            image_bind_layout_rgba,
            image_bind_layout_nv12,
            image_sampler,
            image_sampler_nearest,
            image_sampler_repeat,
            image_sampler_repeat_nearest,
            layer_sampler,
            layer_sampler_linear,

            blur_ring,

            slug_enabled,
            slug_ring: ring_slug,
            slug_cache: slug::GlyphSlugCache::new(),
            slug_draw_cache: HashMap::new(),
            slug_draw_cache_bytes_total: 0,

            clip_ring: ring_clip,

            nv12: InstancedPipe::new(ring_nv12),

            mesh_cache: HashMap::new(),
            mesh_cache_bytes_total: 0,
            mesh_uniform_buf,
            mesh_bind,
            mesh_uniform_head: 0,
            mesh_uniform_alignment,
            mesh_uniform_cap,
            mesh_instance_buf,
            mesh_instance_head: 0,
            mesh_instance_cap,

            projective_ring: ring_projective,
            blend_ring,
            flatten_layer_ids: Vec::new(),
            blur_scratch_ids: HashMap::new(),
            blur_scratch_next: 0,
            blend_snapshots: std::collections::HashMap::new(),
            blend_snapshot_pool: HashMap::new(),
            blend_copies: Vec::new(),

            msaa_samples,
            working_space_msaa_samples,
            depth_stencil_tex,
            depth_stencil_view,
            msaa_tex: None,
            msaa_view: None,
            ws_msaa_tex: None,
            ws_msaa_view: None,
            surface_resolve_tex: None,
            surface_resolve_view: None,
            surface_resolve_bytes: 0,
            msaa_bytes: 0,
            ws_msaa_bytes: 0,
            depth_stencil_bytes: 0,
            working_space_bytes: 0,
            gpu_budget_bytes: MAX_GPU_RESOURCE_BYTES,
            globals_bind,
            globals_buf,
            globals_staging,
            globals_staging_cap,
            shape_stops_tex,
            shape_stops_bind,

            atlas_mask,
            atlas_color,
            atlas_mask_bind,
            atlas_color_bind,
            atlas_lcd: None,
            atlas_generation: repose_text::font_generation(),
            atlas_mask_pending: AtlasPending::default(),
            atlas_color_pending: AtlasPending::default(),
            atlas_pending_writes: Vec::new(),
            atlas_mask_epoch: 0,
            atlas_color_epoch: 0,
            atlas_last_compact_frame: 0,
            atlas_mask_failures: HashSet::new(),
            atlas_color_failures: HashSet::new(),
            atlas_mask_deferred: HashSet::new(),
            atlas_color_deferred: HashSet::new(),
            glyph_outline_cache: HashMap::new(),

            next_image_handle: 1,
            images: HashMap::new(),
            retained: HashMap::new(),
            retained_bytes_total: 0,

            next_coverage_handle: 1,
            coverages: HashMap::new(),

            frame_index: 0,
            cache_touch_clock: 0,
            image_bytes_total: 0,
            image_evict_after_frames: 600,         // ~10s @ 60fps
            image_budget_bytes: 512 * 1024 * 1024, // 512 MB
            layer_pool: HashMap::new(),
            producer_layer_ids: HashSet::new(),
            layer_bytes_total: 0,
            transient_layer_bytes_total: 0,

            working_space: false,
            ws_tex: None,
            ws_view: None,
            ws_bind: None,
            display_pipeline: None,
            display_layout: None,

            callback_resources: CallbackResources::default(),
            callback_scoped_resources: HashMap::new(),
            callback_scope_uses: HashMap::new(),
            callback_scope_payloads: HashMap::new(),
            callback_scope_clock: 0,
            blend_snapshot_bytes_total: 0,
            frame_active: false,
            last_render_error: None,
            last_render_stats: RenderStats::default(),
            scene_generation: 0,
            scene_generation_set: false,
            retained_passes: None,
        };

        renderer.recreate_msaa_and_depth_stencil();
        Ok(renderer)
    }
}

/// wgpu backend names accepted by [`parse_backends`], mapped from the
/// canonical [`wgpu::Backend::to_str`] spelling plus the aliases people
/// actually type.
#[cfg(not(target_arch = "wasm32"))]
fn backend_by_name(name: &str) -> Option<wgpu::Backend> {
    match name {
        "gl" | "opengl" | "opengles" | "webgl" => Some(wgpu::Backend::Gl),
        "webgpu" | "browser-webgpu" => Some(wgpu::Backend::BrowserWebGpu),
        "metal" => Some(wgpu::Backend::Metal),
        "vulkan" => Some(wgpu::Backend::Vulkan),
        "dx12" | "d3d12" => Some(wgpu::Backend::Dx12),
        _ => None,
    }
}

/// Parse a comma/space separated wgpu backend list such as `gl` or
/// `vulkan,gl`. Unknown names are dropped with a warning rather than
/// failing the whole spec, and `None` means "nothing valid was requested".
#[cfg(not(target_arch = "wasm32"))]
pub fn parse_backends(spec: &str) -> Option<wgpu::Backends> {
    let mut bits = wgpu::Backends::empty();
    for name in spec.split([',', ' ', '+']).filter(|n| !n.is_empty()) {
        match backend_by_name(&name.to_ascii_lowercase()) {
            Some(backend) => bits |= wgpu::Backends::from(backend),
            None => log::warn!(
                "REPOSE_WGPU_BACKENDS: ignoring unknown backend {name:?}; \
                 expected one of noop, vulkan, metal, dx12, gl, webgpu"
            ),
        }
    }
    (!bits.is_empty()).then_some(bits)
}

#[cfg(feature = "winit-surface")]
pub(crate) async fn surface_instance(
    display: Option<winit::event_loop::OwnedDisplayHandle>,
) -> (Instance, wgpu::Backends) {
    // The display handle is what lets wgpu's GLES backend reach a real
    // platform surface. Without it wgpu falls back to a surfaceless/legacy-EGL
    // display, and on Wayland the GL adapter is then rejected outright as
    // surface-incompatible, which kills the OpenGL fallback entirely.
    let mut desc = match display {
        Some(handle) => wgpu::InstanceDescriptor::new_with_display_handle(Box::new(handle)),
        None => wgpu::InstanceDescriptor::new_without_display_handle(),
    };
    if cfg!(target_arch = "wasm32") {
        desc.backends = wgpu::Backends::BROWSER_WEBGPU | wgpu::Backends::GL;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(spec) = std::env::var("REPOSE_WGPU_BACKENDS")
        && let Some(bits) = parse_backends(&spec)
    {
        log::info!("REPOSE_WGPU_BACKENDS={spec} -> {bits:?}");
        desc.backends = bits;
    }

    let backends = desc.backends;
    let instance = if cfg!(target_arch = "wasm32") {
        wgpu::util::new_instance_with_webgpu_detection(desc).await
    } else {
        wgpu::Instance::new(desc)
    };
    (instance, backends)
}

impl WgpuSurfaceBackend {
    #[cfg(feature = "winit-surface")]
    pub async fn new_async(
        window: Arc<winit::window::Window>,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        Self::new_async_with_options(window, None, 4, PresentModePref::Auto).await
    }

    /// Create a windowed surface backend, honoring the requested MSAA sample
    /// count (falling back to the largest supported count <= `msaa_samples`).
    #[cfg(feature = "winit-surface")]
    pub async fn new_async_with_msaa(
        window: Arc<winit::window::Window>,
        msaa_samples: u32,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        Self::new_async_with_options(window, None, msaa_samples, PresentModePref::Auto).await
    }

    /// Create a windowed surface backend, honoring the requested MSAA sample
    /// count and present-mode preference.
    ///
    /// `display` must be the event loop's owned display handle on native
    /// platforms, otherwise the GL backend cannot present (see
    /// [`surface_instance`]).
    #[cfg(feature = "winit-surface")]
    pub async fn new_async_with_options(
        window: Arc<winit::window::Window>,
        display: Option<winit::event_loop::OwnedDisplayHandle>,
        msaa_samples: u32,
        present_mode: PresentModePref,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        let (instance, backends) = surface_instance(display).await;

        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| {
                anyhow::anyhow!("no adapter for this window (enabled backends {backends:?}): {e:?}")
            })?;
        log::info!(
            "wgpu adapter: {} backend={:?} driver={:?} type={:?}",
            adapter.get_info().name,
            adapter.get_info().backend,
            adapter.get_info().driver,
            adapter.get_info().device_type,
        );

        #[cfg(target_os = "android")]
        let retained_adapter = Some(adapter.clone());
        let limits = adapter.limits();

        let features = {
            let available = adapter.features();
            let mut features = wgpu::Features::empty();
            if !cfg!(target_os = "android") && adapter.get_info().backend != wgpu::Backend::Gl {
                features |= available & wgpu::Features::DUAL_SOURCE_BLENDING;
            }
            if available.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM) {
                features |= wgpu::Features::TEXTURE_FORMAT_16BIT_NORM;
            }
            // wgpu 31: Vulkan external-memory extensions are enabled whenever
            // the adapter supports them (features removed); no request needed.
            features
        };

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("repose-rs device"),
                required_features: features,
                required_limits: limits,
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                default_queue: wgpu::QueueDescriptor { label: None },
                memory_hints: wgpu::MemoryHints::default(),
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|e| anyhow::anyhow!("request_device failed: {e:?}"))?;

        let device_lost = Arc::new(Mutex::new(None));
        {
            let device_lost = device_lost.clone();
            device.set_device_lost_callback(move |reason, message| {
                log::error!("wgpu device lost ({reason:?}): {message}");
                if let Ok(mut slot) = device_lost.lock() {
                    *slot = Some((reason, message));
                }
            });
        }

        let size = window.inner_size();

        let caps = surface.get_capabilities(&adapter);

        let Some(format) = caps.formats.first().copied() else {
            anyhow::bail!(
                "surface exposes no presentable formats (adapter {})",
                adapter.get_info().name
            );
        };

        let (format, view_format) = if cfg!(target_arch = "wasm32")
            && adapter
                .get_downlevel_capabilities()
                .flags
                .contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS)
        {
            let non_srgb = caps
                .formats
                .iter()
                .copied()
                .find(|f| !f.has_srgb_suffix())
                .unwrap_or(format);
            (non_srgb, Some(non_srgb.add_srgb_suffix()))
        } else if cfg!(target_arch = "wasm32") {
            let fmt = caps
                .formats
                .iter()
                .copied()
                .find(|f| f.has_srgb_suffix())
                .unwrap_or(format);
            (fmt, None)
        } else {
            let fmt = caps
                .formats
                .iter()
                .copied()
                .find(|f| f.has_srgb_suffix())
                .unwrap_or(format);
            (fmt, None)
        };

        let present_mode = pick_present_mode(&caps, present_mode);
        let alpha_mode = *caps
            .alpha_modes
            .first()
            .ok_or_else(|| anyhow::anyhow!("surface exposes no alpha modes"))?;

        let is_gl = adapter.get_info().backend == wgpu::Backend::Gl;
        let render_format = view_format.unwrap_or(format);
        let msaa_samples = pick_surface_msaa(&adapter, render_format, msaa_samples);
        let mut renderer = WgpuSceneRenderer::try_from_device_with_adapter(
            &adapter,
            device,
            queue,
            render_format,
            msaa_samples,
        )?
        .with_surface_format(format)?;
        set_current_device(renderer.device.clone(), renderer.queue.clone(), format);
        let (fw, fh) = clamp_output_size(
            size.width,
            size.height,
            renderer.device.limits().max_texture_dimension_2d,
        );
        renderer.resize(fw, fh);

        let view_formats = view_format.into_iter().collect::<Vec<_>>();

        // `COPY_SRC` lets an isolated blend snapshot the backdrop straight from
        // the swapchain when there is no multisample resolve target to copy
        // from. Canvas textures may not be storage-bound, but copying from them
        // is allowed. Not every backend grants it - GL surfaces are
        // render-target only - and the snapshot path already skips a source
        // without `COPY_SRC`, so request the intersection rather than making
        // `configure` fail and taking down every backend that lacks the usage.
        let wanted_usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let surface_usage = wanted_usage & caps.usages;
        if surface_usage != wanted_usage {
            log::warn!(
                "surface {format:?} cannot be used as {:?}; swapchain-sourced blend snapshots \
                 are skipped on this backend",
                wanted_usage - surface_usage
            );
        }
        let config = wgpu::SurfaceConfiguration {
            usage: surface_usage,
            format,
            width: fw.max(1),
            height: fh.max(1),
            present_mode,
            alpha_mode,
            color_space: wgpu::SurfaceColorSpace::Auto,
            view_formats,
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&renderer.device, &config);

        Ok(WgpuSurfaceBackend {
            #[cfg(feature = "winit-surface")]
            instance: Some(instance),
            #[cfg(feature = "winit-surface")]
            window: Some(window),
            #[cfg(target_os = "android")]
            external_surface: None,
            surface: Some(surface),
            #[cfg(target_os = "android")]
            adapter: retained_adapter,
            surface_config: Some(config),
            pending_reconfigure: false,
            renderer,
            device_lost,
            is_gl,
        })
    }

    #[cfg(all(feature = "winit-surface", not(target_arch = "wasm32")))]
    pub fn new(window: Arc<winit::window::Window>) -> anyhow::Result<WgpuSurfaceBackend> {
        pollster::block_on(Self::new_async(window))
    }

    #[cfg(all(feature = "winit-surface", not(target_arch = "wasm32")))]
    pub fn new_with_msaa(
        window: Arc<winit::window::Window>,
        msaa_samples: u32,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        pollster::block_on(Self::new_async_with_msaa(window, msaa_samples))
    }

    #[cfg(all(feature = "winit-surface", not(target_arch = "wasm32")))]
    pub fn new_with_options(
        window: Arc<winit::window::Window>,
        display: Option<winit::event_loop::OwnedDisplayHandle>,
        msaa_samples: u32,
        present_mode: PresentModePref,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        pollster::block_on(Self::new_async_with_options(
            window,
            display,
            msaa_samples,
            present_mode,
        ))
    }

    #[cfg(all(feature = "winit-surface", target_arch = "wasm32"))]
    pub fn new(_window: Arc<winit::window::Window>) -> anyhow::Result<WgpuSurfaceBackend> {
        anyhow::bail!("Use WgpuSurfaceBackend::new_async(window).await on wasm32")
    }

    #[cfg(all(feature = "winit-surface", target_arch = "wasm32"))]
    pub fn new_with_msaa(
        _window: Arc<winit::window::Window>,
        _msaa_samples: u32,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        anyhow::bail!("Use WgpuSurfaceBackend::new_async_with_msaa(window, msaa).await on wasm32")
    }

    #[cfg(all(feature = "winit-surface", target_arch = "wasm32"))]
    pub fn new_with_options(
        _window: Arc<winit::window::Window>,
        _display: Option<winit::event_loop::OwnedDisplayHandle>,
        _msaa_samples: u32,
        _present_mode: PresentModePref,
    ) -> anyhow::Result<WgpuSurfaceBackend> {
        anyhow::bail!(
            "Use WgpuSurfaceBackend::new_async_with_options(window, display, msaa, mode).await on wasm32"
        )
    }

    /// Reason the device was lost, consumed once. `None` while healthy and
    /// after an ordinary `Destroyed`, which is what dropping this backend
    /// produces; runners use this to tell a crash/reset apart from teardown
    /// and rebuild the backend.
    pub fn take_device_lost(&self) -> Option<String> {
        let (reason, message) = self.device_lost.lock().ok()?.take()?;
        (reason != wgpu::DeviceLostReason::Destroyed).then_some(message)
    }
}

/// Pick the swapchain present mode honoring `pref`, falling back to an "auto"
/// Fifo-first selection when the preferred mode is unavailable.
#[cfg(feature = "winit-surface")]
fn pick_present_mode(caps: &wgpu::SurfaceCapabilities, pref: PresentModePref) -> wgpu::PresentMode {
    let auto = || {
        caps.present_modes
            .iter()
            .copied()
            .find(|m| *m == wgpu::PresentMode::Fifo)
            .or_else(|| {
                caps.present_modes
                    .iter()
                    .copied()
                    .find(|m| *m == wgpu::PresentMode::Mailbox)
            })
            .unwrap_or(wgpu::PresentMode::Immediate)
    };
    match pref {
        PresentModePref::Auto => auto(),
        PresentModePref::Fifo if caps.present_modes.contains(&wgpu::PresentMode::Fifo) => {
            wgpu::PresentMode::Fifo
        }
        PresentModePref::Mailbox if caps.present_modes.contains(&wgpu::PresentMode::Mailbox) => {
            wgpu::PresentMode::Mailbox
        }
        PresentModePref::Immediate
            if caps.present_modes.contains(&wgpu::PresentMode::Immediate) =>
        {
            wgpu::PresentMode::Immediate
        }
        _ => auto(),
    }
}

/// `wgpu` only accepts these sample counts; anything else (3, 5, 17, 0) is
/// a hard validation error at pipeline creation.
const VALID_SAMPLE_COUNTS: [u32; 5] = [1, 2, 4, 8, 16];

fn validate_sample_count(label: &str, samples: u32) -> anyhow::Result<()> {
    if !VALID_SAMPLE_COUNTS.contains(&samples) {
        anyhow::bail!(
            "{label} must be one of {VALID_SAMPLE_COUNTS:?} (wgpu-supported sample counts), got {samples}"
        );
    }
    Ok(())
}

/// Every UI pipeline writes `output_format` with premultiplied-alpha
/// blending, so those two properties have to hold before any pipeline is
/// built. Multisample resolve is only required when more than one sample is
/// actually in use: a format that is renderable and blendable but cannot
/// resolve is fine at x1, which is what [`pick_surface_msaa`] falls back to.
fn validate_render_target_format(
    adapter: &wgpu::Adapter,
    output_format: wgpu::TextureFormat,
    samples: u32,
) -> anyhow::Result<()> {
    let features = adapter.get_texture_format_features(output_format);
    let flags = features.flags;
    for (needed, what) in [
        (wgpu::TextureUsages::RENDER_ATTACHMENT, "render attachment"),
        (wgpu::TextureUsages::TEXTURE_BINDING, "texture binding"),
    ] {
        if !features.allowed_usages.contains(needed) {
            anyhow::bail!("{output_format:?} cannot be used as a {what}");
        }
    }
    if !flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE) {
        anyhow::bail!("{output_format:?} cannot be blended into");
    }
    if samples > 1 && !flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE) {
        anyhow::bail!(
            "{output_format:?} cannot resolve the requested {samples}x multisampled attachment"
        );
    }
    // `set_working_space` renders into Rgba16Float and resolves into it.
    let ws = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
    if !ws
        .allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        || !ws
            .allowed_usages
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
    {
        anyhow::bail!(
            "{:?} cannot be used for linear working-space rendering",
            wgpu::TextureFormat::Rgba16Float
        );
    }
    Ok(())
}

/// Pick the MSAA sample count for the surface pass, honoring `requested` and
/// falling back to the largest supported count <= it.
pub fn pick_surface_msaa(
    adapter: &wgpu::Adapter,
    format: wgpu::TextureFormat,
    requested: u32,
) -> u32 {
    pick_surface_msaa_for_mode(adapter, format, requested, false)
}

pub fn pick_surface_msaa_for_mode(
    adapter: &wgpu::Adapter,
    format: wgpu::TextureFormat,
    requested: u32,
    working_space: bool,
) -> u32 {
    let requested = requested.max(1);
    let color_feat = adapter.get_texture_format_features(format);
    let working_space_feat = adapter.get_texture_format_features(wgpu::TextureFormat::Rgba16Float);
    let depth_feat = adapter.get_texture_format_features(wgpu::TextureFormat::Depth24PlusStencil8);
    let supported = |n: u32| {
        color_feat
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            && color_feat.flags.sample_count_supported(n)
            && (!working_space
                || (working_space_feat
                    .allowed_usages
                    .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
                    && working_space_feat.flags.sample_count_supported(n)
                    && (n == 1
                        || working_space_feat
                            .flags
                            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE))))
            && (n == 1
                || color_feat
                    .flags
                    .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE))
            && depth_feat
                .allowed_usages
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
            && depth_feat.flags.sample_count_supported(n)
    };
    let mut candidates = vec![requested];
    for n in [8, 4, 2, 1] {
        if n < requested {
            candidates.push(n);
        }
    }
    let chosen = candidates.into_iter().find(|&n| supported(n)).unwrap_or(1);
    if chosen != requested {
        log::info!("requested MSAA x{requested}, using x{chosen}");
    }
    chosen
}

impl WgpuSceneRenderer {
    // Image API

    pub fn set_image_from_bytes(
        &mut self,
        handle: u64,
        data: &[u8],
        srgb: bool,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        let max_dimension = self.device.limits().max_texture_dimension_2d;
        let (w, h, rgba) = decode_image_rgba8(data, max_dimension)?;
        self.set_image_rgba8(handle, w, h, &rgba, srgb)?;
        // Encoded uploads have no size at the call site, so publish it here for
        // layout - only once the pixels are actually on the GPU.
        repose_core::set_image_intrinsic_size(handle, w, h);
        Ok(())
    }

    pub fn set_image_rgba8(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        rgba: &[u8],
        srgb: bool,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        validate_texture_dimensions(&self.device, w, h)?;
        let expected = checked_image_bytes_usize(w, h, 4)?;
        if rgba.len() < expected {
            return Err(anyhow::anyhow!(
                "RGBA buffer too small: {} < {}",
                rgba.len(),
                expected
            ));
        }

        let format = if srgb {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };

        let needs_recreate = match self.images.get(&handle) {
            Some(ImageTex::Rgba {
                w: cw,
                h: ch,
                format: cf,
                ..
            }) => *cw != w || *ch != h || *cf != format,
            _ => true,
        };

        if needs_recreate {
            self.remove_image(handle);

            let (tex, binds) = self.create_rgba_tex(w, h, format);
            let bytes = checked_image_bytes(w, h, 4)?;
            self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);

            self.images.insert(
                handle,
                ImageTex::Rgba {
                    tex,
                    binds,
                    w,
                    h,
                    format,
                    last_used_frame: self.frame_index,
                    bytes,
                },
            );
        } else if let Some(ImageTex::Rgba {
            last_used_frame, ..
        }) = self.images.get_mut(&handle)
        {
            *last_used_frame = self.frame_index;
        }

        if let Some(old) = self.retained.remove(&handle) {
            self.retained_bytes_total = self
                .retained_bytes_total
                .saturating_sub(old.rgba.len() as u64);
        }
        self.retained_bytes_total = self.retained_bytes_total.saturating_add(expected as u64);
        self.retained.insert(
            handle,
            RetainedImage {
                w,
                h,
                format,
                rgba: rgba[..expected].to_vec(),
                last_used_frame: self.frame_index,
            },
        );
        self.evict_retained_excess();

        let tex = match self.images.get(&handle) {
            Some(ImageTex::Rgba { tex, .. }) => tex,
            _ => unreachable!(),
        };

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &rgba[..expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        // Ensure budget limits
        self.evict_budget_excess();

        Ok(())
    }

    /// Create (but do not populate) the GPU texture, view and bind group for an
    /// RGBA image. Pixels are written separately via `write_texture`.
    fn create_image_binds(
        &self,
        view: &wgpu::TextureView,
        label: &str,
        sampler: Option<&wgpu::Sampler>,
    ) -> ImageBinds {
        let make = |name: &str, sampler: &wgpu::Sampler| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(name),
                layout: &self.image_bind_layout_rgba,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        match sampler {
            Some(sampler) => {
                let bind = make(label, sampler);
                ImageBinds {
                    linear: make(label, sampler),
                    nearest: bind.clone(),
                    tile_linear: bind.clone(),
                    tile_nearest: bind,
                }
            }
            None => ImageBinds {
                linear: make(label, &self.image_sampler),
                nearest: make(label, &self.image_sampler_nearest),
                tile_linear: make(label, &self.image_sampler_repeat),
                tile_nearest: make(label, &self.image_sampler_repeat_nearest),
            },
        }
    }

    fn create_nv12_binds(
        &self,
        view_y: &wgpu::TextureView,
        view_uv: &wgpu::TextureView,
        yuv_buf: &wgpu::Buffer,
        label: &str,
    ) -> ImageBinds {
        let make = |name: &str, sampler: &wgpu::Sampler| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(name),
                layout: &self.image_bind_layout_nv12,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view_y),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(view_uv),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                            buffer: yuv_buf,
                            offset: 0,
                            size: None,
                        }),
                    },
                ],
            })
        };
        ImageBinds {
            linear: make(label, &self.image_sampler),
            nearest: make(label, &self.image_sampler_nearest),
            tile_linear: make(label, &self.image_sampler_repeat),
            tile_nearest: make(label, &self.image_sampler_repeat_nearest),
        }
    }

    fn create_rgba_tex(
        &self,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
    ) -> (wgpu::Texture, ImageBinds) {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("user image rgba"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let binds = self.create_image_binds(&view, "image bind rgba", None);
        (tex, binds)
    }

    /// Register an externally-created `wgpu::TextureView` as an image (zero-copy).
    fn validate_native_texture_view(
        &self,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> anyhow::Result<()> {
        if width == 0 || height == 0 {
            anyhow::bail!("native texture dimensions must be non-zero");
        }
        let texture = view.texture();
        if texture.sample_count() != 1
            || texture.dimension() != wgpu::TextureDimension::D2
            || texture.depth_or_array_layers() != 1
            || texture.mip_level_count() == 0
        {
            anyhow::bail!("native texture must be a single-sample 2D texture with mip levels");
        }
        if width > self.device.limits().max_texture_dimension_2d
            || height > self.device.limits().max_texture_dimension_2d
        {
            anyhow::bail!("native texture dimensions exceed the device limit");
        }
        if !texture
            .usage()
            .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            anyhow::bail!("native texture lacks TEXTURE_BINDING usage");
        }
        if !native_format_supported(texture.format(), self.device.features()) {
            anyhow::bail!(
                "native texture format {:?} is not a filterable alpha color format",
                texture.format()
            );
        }
        if texture.width() < width || texture.height() < height {
            anyhow::bail!(
                "native texture is {}x{}, smaller than requested {width}x{height}",
                texture.width(),
                texture.height()
            );
        }
        Ok(())
    }

    pub fn set_image_external_texture(
        &mut self,
        handle: u64,
        texture: wgpu::Texture,
        w: u32,
        h: u32,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        validate_texture_dimensions(&self.device, w, h)?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.validate_native_texture_view(&view, w, h)?;
        let binds = self.create_image_binds(&view, "external image", None);
        self.remove_image(handle);
        self.images.insert(
            handle,
            ImageTex::External {
                tex: texture,
                binds,
                w,
                h,
                last_used_frame: self.frame_index,
            },
        );
        Ok(())
    }

    pub fn register_native_texture(
        &mut self,
        view: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> u64 {
        if let Err(error) = self.validate_native_texture_view(view, width, height) {
            log::warn!("register_native_texture: {error:#}");
            return 0;
        }
        let handle = self.next_image_handle;
        self.next_image_handle += 1;
        let binds = self.create_image_binds(view, "user native image", None);
        self.images.insert(
            handle,
            ImageTex::User {
                binds,
                w: width,
                h: height,
                last_used_frame: self.frame_index,
                bytes: 0,
            },
        );
        handle
    }

    /// Like `register_native_texture` but with custom sampler descriptor.
    pub fn register_native_texture_with_sampler(
        &mut self,
        view: &wgpu::TextureView,
        sampler_desc: wgpu::SamplerDescriptor<'_>,
        width: u32,
        height: u32,
    ) -> u64 {
        if let Err(error) = self.validate_native_texture_view(view, width, height) {
            log::warn!("register_native_texture: {error:#}");
            return 0;
        }
        if let Err(error) = validate_sampler_descriptor(&self.device, &sampler_desc) {
            log::warn!("register_native_texture: {error:#}");
            return 0;
        }
        let handle = self.next_image_handle;
        self.next_image_handle += 1;
        let sampler = self.device.create_sampler(&sampler_desc);
        let binds = self.create_image_binds(view, "user native image sampleropts", Some(&sampler));
        self.images.insert(
            handle,
            ImageTex::User {
                binds,
                w: width,
                h: height,
                last_used_frame: self.frame_index,
                bytes: 0,
            },
        );
        handle
    }

    /// Update an existing native texture handle with a new view (reuse handle).
    pub fn update_native_texture(&mut self, handle: u64, view: &wgpu::TextureView) {
        if handle == 0 {
            log::warn!("update_native_texture: reserved handle");
            return;
        }
        let Some((w, h)) = self.images.get(&handle).and_then(|entry| match entry {
            ImageTex::User { w, h, .. } => Some((*w, *h)),
            _ => None,
        }) else {
            log::warn!("update_native_texture: handle {handle} is not a native image");
            return;
        };
        if let Err(error) = self.validate_native_texture_view(view, w, h) {
            log::warn!("update_native_texture: {error:#}");
            return;
        }
        let binds = self.create_image_binds(view, "user native image update", None);
        if let Some(entry) = self.images.get_mut(&handle) {
            *entry = ImageTex::User {
                binds,
                w,
                h,
                last_used_frame: self.frame_index,
                bytes: 0,
            };
        }
    }

    pub fn set_image_nv12(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        y: &[u8],
        uv: &[u8],
        color_info: ColorInfo,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        validate_texture_dimensions(&self.device, w, h)?;
        if self
            .images
            .get(&handle)
            .is_some_and(|image| matches!(image, ImageTex::Nv12 { external: true, .. }))
        {
            anyhow::bail!("cannot overwrite an external DMA-BUF image");
        }
        let y_expected = checked_image_bytes_usize(w, h, 1)?;
        let uv_w = w.div_ceil(2);
        let uv_h = h.div_ceil(2);
        let uv_expected = checked_image_bytes_usize(uv_w, uv_h, 2)?;

        if y.len() < y_expected {
            return Err(anyhow::anyhow!("Y plane too small"));
        }
        if uv.len() < uv_expected {
            return Err(anyhow::anyhow!("UV plane too small"));
        }

        let needs_recreate = match self.images.get(&handle) {
            Some(ImageTex::Nv12 {
                w: ww,
                h: hh,
                pixel_format,
                ..
            }) => *ww != w || *hh != h || *pixel_format != PixelFormat::Nv12,
            _ => true,
        };

        // Compute the YUV->RGB transform on the CPU.
        let yuv_raw = make_yuv_transform_raw(color_info, PixelFormat::Nv12);

        if needs_recreate {
            self.remove_image(handle);

            let tex_y = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("nv12 Y"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view_y = tex_y.create_view(&wgpu::TextureViewDescriptor::default());

            let tex_uv = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("nv12 UV"),
                size: wgpu::Extent3d {
                    width: uv_w,
                    height: uv_h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view_uv = tex_uv.create_view(&wgpu::TextureViewDescriptor::default());

            // Create a uniform buffer for the YUV transform (per-image).
            let yuv_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("nv12 yuv transform"),
                size: std::mem::size_of::<YuvTransformRaw>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

            // Write initial transform.
            self.queue
                .write_buffer(&yuv_buf, 0, bytemuck::bytes_of(&yuv_raw));

            let binds = self.create_nv12_binds(&view_y, &view_uv, &yuv_buf, "nv12 bind");

            let bytes = checked_image_bytes(w, h, 1)?
                .checked_add(checked_image_bytes(uv_w, uv_h, 2)?)
                .and_then(|bytes| bytes.checked_add(std::mem::size_of::<YuvTransformRaw>() as u64))
                .ok_or_else(|| anyhow::anyhow!("NV12 image byte size overflow"))?;
            self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);

            self.images.insert(
                handle,
                ImageTex::Nv12 {
                    tex_y,
                    tex_uv,
                    binds,
                    yuv_buf,
                    w,
                    h,
                    pixel_format: PixelFormat::Nv12,
                    fourcc: Some(NV12_FOURCC),
                    color_info,
                    external: false,
                    last_used_frame: self.frame_index,
                    bytes,
                },
            );
        } else {
            // Re-use existing textures; just update the YUV transform if needed.
            if let Some(ImageTex::Nv12 {
                yuv_buf,
                color_info: stored_color,
                last_used_frame,
                ..
            }) = self.images.get_mut(&handle)
            {
                *stored_color = color_info;
                *last_used_frame = self.frame_index;
                self.queue
                    .write_buffer(yuv_buf, 0, bytemuck::bytes_of(&yuv_raw));
            }
        }

        let (tex_y, tex_uv, _binds) = match self.images.get(&handle) {
            Some(ImageTex::Nv12 {
                tex_y,
                tex_uv,
                binds,
                ..
            }) => (tex_y, tex_uv, binds),
            _ => return Err(anyhow::anyhow!("Handle is not NV12")),
        };

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex_y,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &y[..y_expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex_uv,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &uv[..uv_expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(2 * uv_w),
                rows_per_image: Some(uv_h),
            },
            wgpu::Extent3d {
                width: uv_w,
                height: uv_h,
                depth_or_array_layers: 1,
            },
        );

        self.evict_budget_excess();
        Ok(())
    }

    pub fn set_image_planes(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        pixel_format: PixelFormat,
        planes: &[&[u8]],
        color_info: ColorInfo,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        if planes.len() != pixel_format.num_planes() as usize {
            anyhow::bail!(
                "{} requires {} planes, got {}",
                match pixel_format {
                    PixelFormat::Nv12 => "NV12",
                    PixelFormat::P010 => "P010",
                    PixelFormat::I420 => "I420",
                    PixelFormat::I444 => "I444",
                    PixelFormat::Rgba => "RGBA",
                },
                pixel_format.num_planes(),
                planes.len()
            );
        }
        match pixel_format {
            PixelFormat::Nv12 => {
                let y = planes.first().ok_or(anyhow::anyhow!("missing Y plane"))?;
                let uv = planes.get(1).ok_or(anyhow::anyhow!("missing UV plane"))?;
                self.set_image_nv12(handle, w, h, y, uv, color_info)
            }
            PixelFormat::P010 => {
                let y = planes.first().ok_or(anyhow::anyhow!("missing Y plane"))?;
                let uv = planes.get(1).ok_or(anyhow::anyhow!("missing UV plane"))?;
                self.set_image_p010(handle, w, h, y, uv, color_info)
            }
            PixelFormat::I420 | PixelFormat::I444 => Err(anyhow::anyhow!(
                "I420/I444 not implemented and unlikely -> cheap to convert to NV12 (better for the GPU too)"
            )),
            PixelFormat::Rgba => {
                let rgba = planes
                    .first()
                    .ok_or(anyhow::anyhow!("missing RGBA plane"))?;
                self.set_image_rgba8(handle, w, h, rgba, false)
            }
        }
    }

    fn set_image_p010(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        y: &[u8],
        uv: &[u8],
        color_info: ColorInfo,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        validate_texture_dimensions(&self.device, w, h)?;
        if self
            .images
            .get(&handle)
            .is_some_and(|image| matches!(image, ImageTex::Nv12 { external: true, .. }))
        {
            anyhow::bail!("cannot overwrite an external DMA-BUF image");
        }
        if !self
            .device
            .features()
            .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        {
            anyhow::bail!("P010 requires TEXTURE_FORMAT_16BIT_NORM");
        }
        let uv_w = w.div_ceil(2);
        let uv_h = h.div_ceil(2);

        let y_expected = checked_image_bytes_usize(w, h, 2)?;
        let uv_expected = checked_image_bytes_usize(uv_w, uv_h, 4)?;

        if y.len() < y_expected {
            return Err(anyhow::anyhow!("P010 Y plane too small"));
        }
        if uv.len() < uv_expected {
            return Err(anyhow::anyhow!("P010 UV plane too small"));
        }

        // P010 reuses the NV12 pipeline (same bind group layout -> wgpu
        // abstracts the storage format so R16Unorm/Rg16Unorm are
        // filterable float textures just like R8Unorm/Rg8Unorm).
        let needs_recreate = match self.images.get(&handle) {
            Some(ImageTex::Nv12 {
                w: ww,
                h: hh,
                pixel_format,
                ..
            }) => *ww != w || *hh != h || *pixel_format != PixelFormat::P010,
            _ => true,
        };

        let yuv_raw = make_yuv_transform_raw(color_info, PixelFormat::P010);

        if needs_recreate {
            self.remove_image(handle);

            let tex_y = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("p010 Y"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R16Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view_y = tex_y.create_view(&wgpu::TextureViewDescriptor::default());

            let tex_uv = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("p010 UV"),
                size: wgpu::Extent3d {
                    width: uv_w,
                    height: uv_h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg16Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view_uv = tex_uv.create_view(&wgpu::TextureViewDescriptor::default());

            let yuv_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("p010 yuv transform"),
                size: std::mem::size_of::<YuvTransformRaw>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.queue
                .write_buffer(&yuv_buf, 0, bytemuck::bytes_of(&yuv_raw));

            let binds = self.create_nv12_binds(&view_y, &view_uv, &yuv_buf, "p010 bind");

            let bytes = checked_image_bytes(w, h, 2)?
                .checked_add(checked_image_bytes(uv_w, uv_h, 4)?)
                .and_then(|bytes| bytes.checked_add(std::mem::size_of::<YuvTransformRaw>() as u64))
                .ok_or_else(|| anyhow::anyhow!("P010 image byte size overflow"))?;
            self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);

            self.images.insert(
                handle,
                ImageTex::Nv12 {
                    tex_y,
                    tex_uv,
                    binds,
                    yuv_buf,
                    w,
                    h,
                    pixel_format: PixelFormat::P010,
                    fourcc: Some(P010_FOURCC),
                    color_info,
                    external: false,
                    last_used_frame: self.frame_index,
                    bytes,
                },
            );
        } else {
            if let Some(ImageTex::Nv12 {
                yuv_buf,
                color_info: stored_color,
                last_used_frame,
                ..
            }) = self.images.get_mut(&handle)
            {
                *stored_color = color_info;
                *last_used_frame = self.frame_index;
                self.queue
                    .write_buffer(yuv_buf, 0, bytemuck::bytes_of(&yuv_raw));
            }
        }

        let (tex_y, tex_uv, _binds) = match self.images.get(&handle) {
            Some(ImageTex::Nv12 {
                tex_y,
                tex_uv,
                binds,
                ..
            }) => (tex_y, tex_uv, binds),
            _ => return Err(anyhow::anyhow!("Handle is not P010/NV12")),
        };

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex_y,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &y[..y_expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(
                    w.checked_mul(2)
                        .ok_or_else(|| anyhow::anyhow!("P010 row size overflow"))?,
                ),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: tex_uv,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &uv[..uv_expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(
                    uv_w.checked_mul(4)
                        .ok_or_else(|| anyhow::anyhow!("P010 UV row size overflow"))?,
                ),
                rows_per_image: Some(uv_h),
            },
            wgpu::Extent3d {
                width: uv_w,
                height: uv_h,
                depth_or_array_layers: 1,
            },
        );

        self.evict_budget_excess();
        Ok(())
    }

    #[cfg(target_os = "linux")]
    pub fn set_image_dmabuf(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        fds: Vec<std::os::unix::io::OwnedFd>,
        modifier: u64,
        strides: Vec<u32>,
        offsets: Vec<u64>,
        color_info: ColorInfo,
    ) -> anyhow::Result<()> {
        self.set_image_dmabuf_fourcc(
            handle,
            w,
            h,
            fds,
            NV12_FOURCC,
            modifier,
            strides,
            offsets,
            color_info,
        )
    }

    #[cfg(target_os = "linux")]
    pub fn set_image_dmabuf_fourcc(
        &mut self,
        handle: u64,
        w: u32,
        h: u32,
        fds: Vec<std::os::unix::io::OwnedFd>,
        fourcc: u32,
        modifier: u64,
        strides: Vec<u32>,
        offsets: Vec<u64>,
        color_info: ColorInfo,
    ) -> anyhow::Result<()> {
        validate_image_handle(handle)?;
        checked_image_bytes(w, h, 1)?;
        if w == 0
            || h == 0
            || w > self.device.limits().max_texture_dimension_2d
            || h > self.device.limits().max_texture_dimension_2d
        {
            anyhow::bail!("DMA-BUF dimensions are outside the device texture limit");
        }
        if modifier == u64::MAX {
            anyhow::bail!("DMA-BUF modifier is invalid");
        }
        if fds.len() != 2 || strides.len() != 2 || offsets.len() != 2 {
            anyhow::bail!(
                "DMA-BUF import requires two fds, strides, and offsets (got {}, {}, {})",
                fds.len(),
                strides.len(),
                offsets.len()
            );
        }
        let pixel_format = match fourcc {
            0x3231_564e | 0x4e56_3132 => PixelFormat::Nv12,
            0x3031_3050 | 0x5030_3130 => PixelFormat::P010,
            _ => anyhow::bail!("unsupported DMA-BUF fourcc 0x{fourcc:08x}"),
        };
        // wgpu 31 removed VULKAN_EXTERNAL_MEMORY_* features: the extensions
        // are enabled whenever the adapter supports them. DMA-BUF import is
        // Vulkan-only (see create_texture_from_hal below), so bail early on
        // other backends instead of panicking inside HAL import.
        if self.device.adapter_info().backend != wgpu::Backend::Vulkan {
            anyhow::bail!("DMA-BUF import requires the Vulkan backend");
        }
        if pixel_format == PixelFormat::P010
            && !self
                .device
                .features()
                .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        {
            anyhow::bail!("P010 DMA-BUF requires TEXTURE_FORMAT_16BIT_NORM");
        }
        let bytes_per_pixel = if pixel_format == PixelFormat::P010 {
            2
        } else {
            1
        };
        let uv_w = w.div_ceil(2);
        let uv_h = h.div_ceil(2);
        let y_file_size =
            validate_dmabuf_plane(&fds[0], offsets[0], strides[0], w, h, bytes_per_pixel)?;
        let uv_file_size = validate_dmabuf_plane(
            &fds[1],
            offsets[1],
            strides[1],
            uv_w,
            uv_h,
            bytes_per_pixel * 2,
        )?;
        let yuv_raw = make_yuv_transform_raw(color_info, pixel_format);
        let (y_format, uv_format) = if pixel_format == PixelFormat::P010 {
            (
                wgpu::TextureFormat::R16Unorm,
                wgpu::TextureFormat::Rg16Unorm,
            )
        } else {
            (wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm)
        };
        let hal_y_desc = wgpu::hal::TextureDescriptor {
            label: Some("dmabuf y"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: y_format,
            usage: wgpu::wgt::TextureUses::RESOURCE,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![],
            texture_binding_view_dimension: None,
        };
        let hal_uv_desc = wgpu::hal::TextureDescriptor {
            label: Some("dmabuf uv"),
            size: wgpu::Extent3d {
                width: uv_w,
                height: uv_h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: uv_format,
            usage: wgpu::wgt::TextureUses::RESOURCE,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: vec![],
            texture_binding_view_dimension: None,
        };
        let wgpu_y_desc = wgpu::TextureDescriptor {
            label: Some("dmabuf y"),
            size: hal_y_desc.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: y_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let wgpu_uv_desc = wgpu::TextureDescriptor {
            label: Some("dmabuf uv"),
            size: hal_uv_desc.size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: uv_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };

        let (tex_y, view_y, tex_uv, view_uv) = unsafe {
            let hal_guard = self
                .device
                .as_hal::<wgpu::hal::vulkan::Api>()
                .ok_or_else(|| anyhow::anyhow!("device is not Vulkan"))?;
            let mut fds = fds.into_iter();
            let y_fd = fds.next().expect("validated fd count");
            let uv_fd = fds.next().expect("validated fd count");
            let y_texture = hal_guard.texture_from_dmabuf_fd(
                y_fd,
                &hal_y_desc,
                modifier,
                strides[0] as u64,
                offsets[0],
            );
            let y_texture =
                y_texture.map_err(|error| anyhow::anyhow!("import Y DMA-BUF: {error:?}"))?;
            let uv_texture = hal_guard.texture_from_dmabuf_fd(
                uv_fd,
                &hal_uv_desc,
                modifier,
                strides[1] as u64,
                offsets[1],
            );
            let uv_texture =
                uv_texture.map_err(|error| anyhow::anyhow!("import UV DMA-BUF: {error:?}"))?;
            drop(hal_guard);
            let tex_y = self
                .device
                .create_texture_from_hal::<wgpu::hal::vulkan::Api>(
                    y_texture,
                    &wgpu_y_desc,
                    wgpu::wgt::TextureUses::UNINITIALIZED,
                    true,
                );
            let tex_uv = self
                .device
                .create_texture_from_hal::<wgpu::hal::vulkan::Api>(
                    uv_texture,
                    &wgpu_uv_desc,
                    wgpu::wgt::TextureUses::UNINITIALIZED,
                    true,
                );
            let view_y = tex_y.create_view(&wgpu::TextureViewDescriptor::default());
            let view_uv = tex_uv.create_view(&wgpu::TextureViewDescriptor::default());
            (tex_y, view_y, tex_uv, view_uv)
        };

        let yuv_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("dmabuf yuv transform"),
            size: std::mem::size_of::<YuvTransformRaw>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&yuv_buf, 0, bytemuck::bytes_of(&yuv_raw));
        let binds = self.create_nv12_binds(&view_y, &view_uv, &yuv_buf, "dmabuf yuv bind");
        let bytes = y_file_size
            .checked_add(uv_file_size)
            .and_then(|value| value.checked_add(std::mem::size_of::<YuvTransformRaw>() as u64))
            .ok_or_else(|| anyhow::anyhow!("DMA-BUF byte size overflow"))?;
        self.evict_budget_excess();
        let replaced_bytes = self
            .images
            .get(&handle)
            .map(|image| match image {
                ImageTex::Rgba { bytes, .. }
                | ImageTex::Nv12 { bytes, .. }
                | ImageTex::User { bytes, .. } => *bytes,
                ImageTex::External { .. } => 0,
            })
            .unwrap_or(0);
        let projected = self
            .image_bytes_total
            .saturating_sub(replaced_bytes)
            .checked_add(bytes)
            .ok_or_else(|| anyhow::anyhow!("DMA-BUF image budget overflow"))?;
        if projected > self.image_budget_bytes {
            anyhow::bail!("DMA-BUF image budget exceeded");
        }
        self.remove_image(handle);
        self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);
        self.images.insert(
            handle,
            ImageTex::Nv12 {
                tex_y,
                tex_uv,
                binds,
                yuv_buf,
                w,
                h,
                pixel_format,
                fourcc: Some(canonical_fourcc(pixel_format)),
                color_info,
                external: true,
                last_used_frame: self.frame_index,
                bytes,
            },
        );
        self.evict_budget_excess();
        Ok(())
    }

    pub fn image_fourcc(&self, handle: u64) -> Option<u32> {
        match self.images.get(&handle) {
            Some(ImageTex::Nv12 { fourcc, .. }) => *fourcc,
            _ => None,
        }
    }

    pub fn remove_image(&mut self, handle: u64) {
        if let Some(img) = self.images.remove(&handle) {
            let b = match &img {
                ImageTex::Rgba { bytes, .. } => *bytes,
                ImageTex::Nv12 { bytes, .. } => *bytes,
                ImageTex::User { bytes, .. } => *bytes,
                ImageTex::External { .. } => 0,
            };
            self.image_bytes_total = self.image_bytes_total.saturating_sub(b);
        }
        if let Some(retained) = self.retained.remove(&handle) {
            self.retained_bytes_total = self
                .retained_bytes_total
                .saturating_sub(retained.rgba.len() as u64);
        }
    }

    fn evict_image_gpu(&mut self, handle: u64) -> u64 {
        let Some(img) = self.images.remove(&handle) else {
            return 0;
        };
        let b = match &img {
            ImageTex::Rgba { bytes, .. } => *bytes,
            ImageTex::Nv12 { bytes, .. } => *bytes,
            ImageTex::User { bytes, .. } => *bytes,
            ImageTex::External { .. } => 0,
        };
        self.image_bytes_total = self.image_bytes_total.saturating_sub(b);
        b
    }

    fn revive_retained_image(&mut self, handle: u64) -> anyhow::Result<bool> {
        if self.images.contains_key(&handle) {
            return Ok(true);
        }
        let Some(r) = self.retained.get_mut(&handle) else {
            return Ok(false);
        };
        r.last_used_frame = self.frame_index;
        let r = r.clone();
        let (tex, binds) = self.create_rgba_tex(r.w, r.h, r.format);

        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &r.rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * r.w),
                rows_per_image: Some(r.h),
            },
            wgpu::Extent3d {
                width: r.w,
                height: r.h,
                depth_or_array_layers: 1,
            },
        );

        let bytes = checked_image_bytes(r.w, r.h, 4)?;
        self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);
        self.images.insert(
            handle,
            ImageTex::Rgba {
                tex,
                binds,
                w: r.w,
                h: r.h,
                format: r.format,
                last_used_frame: self.frame_index,
                bytes,
            },
        );
        Ok(true)
    }

    fn resolve_image_for_draw(&mut self, handle: u64) -> Option<(u32, u32, bool)> {
        if let Some(retained) = self.retained.get_mut(&handle) {
            retained.last_used_frame = self.frame_index;
        }
        if let Some(t) = self.images.get_mut(&handle) {
            return match t {
                ImageTex::Rgba {
                    w,
                    h,
                    last_used_frame,
                    ..
                } => {
                    *last_used_frame = self.frame_index;
                    Some((*w, *h, false))
                }
                ImageTex::User {
                    w,
                    h,
                    last_used_frame,
                    ..
                } => {
                    *last_used_frame = self.frame_index;
                    Some((*w, *h, false))
                }
                ImageTex::External {
                    w,
                    h,
                    last_used_frame,
                    ..
                } => {
                    *last_used_frame = self.frame_index;
                    Some((*w, *h, false))
                }
                ImageTex::Nv12 {
                    w,
                    h,
                    last_used_frame,
                    ..
                } => {
                    *last_used_frame = self.frame_index;
                    Some((*w, *h, true))
                }
            };
        }
        if self.revive_retained_image(handle).unwrap_or(false)
            && let Some(ImageTex::Rgba {
                w,
                h,
                last_used_frame,
                ..
            }) = self.images.get_mut(&handle)
        {
            *last_used_frame = self.frame_index;
            return Some((*w, *h, false));
        }
        None
    }

    // Legacy support from Step 1 instructions (temporary until platform render logic is fully swapped)
    pub fn register_image_from_bytes(&mut self, data: &[u8], srgb: bool) -> u64 {
        let handle = self.next_image_handle;
        self.next_image_handle += 1;
        if let Err(e) = self.set_image_from_bytes(handle, data, srgb) {
            log::error!("Failed to register image: {e}");
        }
        handle
    }

    /// Register raw RGBA8 pixels (`w * h * 4` bytes) as an image, returning
    /// its handle for `SceneNode::Image`. Used by CPU-rasterized overlays
    /// (e.g. subtitle bitmap layers) that have no encoded image bytes.
    /// Pass `srgb = true` for sRGB overlays composited over video.
    pub fn register_image_rgba8(&mut self, w: u32, h: u32, rgba: &[u8], srgb: bool) -> u64 {
        let handle = self.next_image_handle;
        self.next_image_handle += 1;
        if let Err(e) = self.set_image_rgba8(handle, w, h, rgba, srgb) {
            log::error!("Failed to register image: {e}");
        }
        handle
    }

    /// Register an 8-bit coverage tile (`w * h` bytes, 0 = empty, 255 =
    /// fully covered) for `SceneNode::Coverage`, returning its handle.
    /// Coverage tiles are immutable: re-register on geometry change and
    /// `remove_coverage` handles you no longer emit (stale tiles also age
    /// out under the image eviction policy).
    pub fn register_coverage_a8(&mut self, w: u32, h: u32, coverage: &[u8]) -> u64 {
        if validate_texture_dimensions(&self.device, w, h).is_err() {
            log::error!("Coverage dimensions are outside the device limit");
            return 0;
        }
        let Ok(expected_bytes) = checked_image_bytes(w, h, 1) else {
            log::error!("Coverage dimensions overflow");
            return 0;
        };
        let Ok(expected) = usize::try_from(expected_bytes) else {
            log::error!("Coverage dimensions exceed addressable memory");
            return 0;
        };
        if coverage.len() < expected {
            log::error!("Coverage buffer too small: {} < {expected}", coverage.len());
            return 0;
        }
        let handle = self.next_coverage_handle;
        self.next_coverage_handle += 1;

        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("coverage tile a8"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("coverage bind a8"),
            layout: &self.image_bind_layout_rgba,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &coverage[..expected],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        let bytes = checked_image_bytes(w, h, 1).unwrap_or(u64::MAX);
        self.image_bytes_total = self.image_bytes_total.saturating_add(bytes);
        self.coverages.insert(
            handle,
            CoverageTex {
                tex,
                bind,
                w,
                h,
                last_used_frame: self.frame_index,
                bytes,
            },
        );
        self.evict_budget_excess();
        handle
    }

    /// Remove a coverage tile registered with [`register_coverage_a8`](Self::register_coverage_a8).
    pub fn remove_coverage(&mut self, handle: u64) {
        if let Some(tile) = self.coverages.remove(&handle) {
            self.image_bytes_total = self.image_bytes_total.saturating_sub(tile.bytes);
        }
    }

    /// Tile dimensions, marking the handle used (keeps it alive under the
    /// eviction policy). Returns `None` for unknown handles.
    pub fn coverage_dimensions(&mut self, handle: u64) -> Option<(u32, u32)> {
        if let Some(tile) = self.coverages.get_mut(&handle) {
            tile.last_used_frame = self.frame_index;
            return Some((tile.w, tile.h));
        }
        None
    }

    fn evict_retained_excess(&mut self) {
        let mut candidates: Vec<(u64, u64, u64)> = self
            .retained
            .iter()
            .map(|(handle, image)| (*handle, image.last_used_frame, image.rgba.len() as u64))
            .collect();
        candidates.sort_by_key(|candidate| candidate.1);
        for (handle, _last_used, bytes) in candidates {
            if self.retained.len() <= MAX_RETAINED_IMAGES
                && self.retained_bytes_total <= MAX_RETAINED_IMAGE_BYTES
            {
                break;
            }
            if let Some(image) = self.retained.remove(&handle) {
                self.retained_bytes_total = self
                    .retained_bytes_total
                    .saturating_sub(bytes.min(image.rgba.len() as u64));
            }
        }
    }

    fn evict_unused_images(&mut self) {
        let now = self.frame_index;
        let evict_after = self.image_evict_after_frames;

        // Time based eviction. Eviction only frees GPU memory: retained RGBA
        // sources stay so the image can be lazily re-uploaded when drawn again.
        let mut to_evict = Vec::new();
        for (h, t) in self.images.iter() {
            if !t.evictable() {
                continue;
            }
            let last = match t {
                ImageTex::Rgba {
                    last_used_frame, ..
                } => *last_used_frame,
                ImageTex::User {
                    last_used_frame, ..
                } => *last_used_frame,
                ImageTex::External {
                    last_used_frame, ..
                } => *last_used_frame,
                ImageTex::Nv12 {
                    last_used_frame, ..
                } => *last_used_frame,
            };
            if now.saturating_sub(last) > evict_after {
                to_evict.push(*h);
            }
        }
        for h in to_evict {
            if self.retained.contains_key(&h) {
                self.evict_image_gpu(h);
            } else {
                repose_core::clear_image_intrinsic_size(h);
                self.remove_image(h);
            }
        }

        // Coverage tiles have no retained CPU copies: age-out removes them.
        let mut stale = Vec::new();
        for (h, t) in self.coverages.iter() {
            if now.saturating_sub(t.last_used_frame) > evict_after {
                stale.push(*h);
            }
        }
        for h in stale {
            self.remove_coverage(h);
        }

        self.evict_budget_excess();
    }

    fn next_cache_touch(&mut self) -> u64 {
        let touch = self.cache_touch_clock;
        self.cache_touch_clock = self.cache_touch_clock.wrapping_add(1);
        touch
    }

    fn gpu_bytes_total(&self) -> u64 {
        self.image_bytes_total
            .saturating_add(self.layer_bytes_total)
            .saturating_add(self.blend_snapshot_bytes_total)
            .saturating_add(self.mesh_cache_bytes_total)
            .saturating_add(self.working_space_bytes)
            .saturating_add(self.surface_resolve_bytes)
            .saturating_add(self.msaa_bytes)
            .saturating_add(self.ws_msaa_bytes)
            .saturating_add(self.depth_stencil_bytes)
    }

    fn budget_exceeded(&self) -> bool {
        self.image_bytes_total > self.image_budget_bytes
            || self.gpu_bytes_total() > self.gpu_budget_bytes
    }

    fn evict_budget_excess(&mut self) {
        let image_over_budget = self.image_bytes_total > self.image_budget_bytes;
        let gpu_over_budget = self.gpu_bytes_total() > self.gpu_budget_bytes;
        if !image_over_budget && !gpu_over_budget {
            return;
        }
        let mut coverage_candidates: Vec<(u64, u64)> = self
            .coverages
            .iter()
            .map(|(handle, tile)| (*handle, tile.last_used_frame))
            .collect();
        coverage_candidates.sort_by_key(|candidate| candidate.1);
        let now = self.frame_index;
        for (handle, last_used) in coverage_candidates {
            if !self.budget_exceeded() {
                break;
            }
            if last_used == now {
                continue;
            }
            self.remove_coverage(handle);
        }
        if !self.budget_exceeded() {
            return;
        }
        // Collect (handle, last_used, bytes)
        let mut candidates: Vec<(u64, u64, u64)> = self
            .images
            .iter()
            .filter_map(|(h, t)| {
                if !t.evictable() {
                    return None;
                }
                let (last, bytes) = match t {
                    ImageTex::Rgba {
                        last_used_frame,
                        bytes,
                        ..
                    } => (*last_used_frame, *bytes),
                    ImageTex::User {
                        last_used_frame,
                        bytes,
                        ..
                    } => (*last_used_frame, *bytes),
                    ImageTex::External {
                        last_used_frame, ..
                    } => (*last_used_frame, 0),
                    ImageTex::Nv12 {
                        last_used_frame,
                        bytes,
                        ..
                    } => (*last_used_frame, *bytes),
                };
                Some((*h, last, bytes))
            })
            .collect();

        // Sort by last_used ascending (LRU first)
        candidates.sort_by_key(|k| k.1);

        for (h, last, _bytes) in candidates {
            if !self.budget_exceeded() {
                break;
            }
            if last == now {
                continue;
            }
            if self.retained.contains_key(&h) {
                self.evict_image_gpu(h);
            } else {
                repose_core::clear_image_intrinsic_size(h);
                self.remove_image(h);
            }
        }
        while self.gpu_bytes_total() > self.gpu_budget_bytes {
            if !self.evict_mesh_cache() {
                break;
            }
        }
        if self.gpu_bytes_total() > self.gpu_budget_bytes {
            log::warn!(
                "renderer GPU resource budget exceeded: {} > {}",
                self.gpu_bytes_total(),
                self.gpu_budget_bytes
            );
        }
    }

    /// Set pixels per point (DPI scale) for callback `ScreenDescriptor` / `PaintCallbackInfo`.
    pub fn set_pixels_per_point(&mut self, ppp: f32) {
        if ppp.is_finite() {
            self.pixels_per_point = ppp.clamp(0.5, 8.0);
        }
    }

    /// Enable or disable linear working-space rendering.
    /// When enabled, the scene is rendered into an Rgba16Float intermediate
    /// and a final full-screen pass applies the display OETF.
    pub fn set_working_space(&mut self, enabled: bool) {
        if enabled == self.working_space {
            return;
        }
        self.working_space = enabled;
        if enabled {
            self.ensure_display_pipeline();
            self.recreate_msaa_and_depth_stencil();
            self.recreate_working_space_texture();
        } else {
            self.ws_tex = None;
            self.ws_view = None;
            self.ws_bind = None;
            self.ws_msaa_tex = None;
            self.ws_msaa_view = None;
            self.surface_resolve_tex = None;
            self.surface_resolve_view = None;
            self.surface_resolve_bytes = 0;
            self.working_space_bytes = 0;
            self.recreate_msaa_and_depth_stencil();
        }
        self.evict_budget_excess();
    }

    fn ensure_display_pipeline(&mut self) {
        if self.display_pipeline.is_some() {
            return;
        }

        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("display transform layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            multisampled: false,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        self.display_layout = Some(layout);

        let display_source: Cow<'static, str> = if self.output_format.has_srgb_suffix() {
            Cow::Borrowed(include_str!("shaders/display_transform_passthrough.wgsl"))
        } else {
            Cow::Borrowed(include_str!("shaders/display_transform.wgsl"))
        };
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("display transform"),
                source: wgpu::ShaderSource::Wgsl(display_source),
            });

        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("display transform pipeline layout"),
                bind_group_layouts: &[None, self.display_layout.as_ref()],
                immediate_size: 0,
            });

        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("display transform pipeline"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.output_format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            });
        self.display_pipeline = Some(pipeline);
    }

    /// Resize the render target dimensions.
    ///
    /// Recreates MSAA, depth-stencil, and working-space textures to match the
    /// new size..
    pub fn resize(&mut self, width: u32, height: u32) {
        let (width, height) =
            clamp_output_size(width, height, self.device.limits().max_texture_dimension_2d);
        if self.output_width == width && self.output_height == height {
            return;
        }
        self.output_width = width;
        self.output_height = height;
        if width == 0 || height == 0 {
            self.msaa_tex = None;
            self.msaa_view = None;
            self.ws_msaa_tex = None;
            self.ws_msaa_view = None;
            self.surface_resolve_tex = None;
            self.surface_resolve_view = None;
            self.surface_resolve_bytes = 0;
            self.msaa_bytes = 0;
            self.ws_msaa_bytes = 0;
            self.depth_stencil_bytes = 0;
            self.working_space_bytes = 0;
            self.ws_tex = None;
            self.ws_view = None;
            self.ws_bind = None;
            self.evict_budget_excess();
            return;
        }
        self.recreate_msaa_and_depth_stencil();
        self.recreate_working_space_texture();
        self.evict_budget_excess();
    }

    fn recreate_working_space_texture(&mut self) {
        if !self.working_space || self.output_width == 0 || self.output_height == 0 {
            return;
        }
        self.working_space_bytes = 0;
        let w = self
            .output_width
            .clamp(1, self.device.limits().max_texture_dimension_2d);
        let h = self
            .output_height
            .clamp(1, self.device.limits().max_texture_dimension_2d);

        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("working space"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("working space bind"),
            layout: self.display_layout.as_ref().unwrap(),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });

        self.working_space_bytes =
            texture_storage_bytes(wgpu::TextureFormat::Rgba16Float, w, h).unwrap_or(0);
        self.ws_tex = Some(tex);
        self.ws_view = Some(view);
        self.ws_bind = Some(bind);
    }

    fn recreate_msaa_and_depth_stencil(&mut self) {
        if self.output_width == 0 || self.output_height == 0 {
            self.msaa_tex = None;
            self.msaa_view = None;
            self.ws_msaa_tex = None;
            self.ws_msaa_view = None;
            self.surface_resolve_tex = None;
            self.surface_resolve_view = None;
            self.surface_resolve_bytes = 0;
            self.msaa_bytes = 0;
            self.ws_msaa_bytes = 0;
            self.depth_stencil_bytes = 0;
            return;
        }
        self.msaa_bytes = 0;
        self.ws_msaa_bytes = 0;
        self.depth_stencil_bytes = 0;
        let aliased_surface = self.surface_format != self.output_format;
        let view_format_list = [self.output_format];
        let surface_view_formats: &[wgpu::TextureFormat] = if aliased_surface {
            &view_format_list
        } else {
            &[]
        };
        let surface_view = if aliased_surface {
            wgpu::TextureViewDescriptor {
                format: Some(self.output_format),
                ..Default::default()
            }
        } else {
            wgpu::TextureViewDescriptor::default()
        };
        if self.msaa_samples > 1 && !self.working_space {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("msaa color"),
                size: wgpu::Extent3d {
                    width: self.output_width.max(1),
                    height: self.output_height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: self.msaa_samples,
                dimension: wgpu::TextureDimension::D2,
                format: self.surface_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: surface_view_formats,
                texture_binding_view_dimension: None,
            });
            let view = tex.create_view(&surface_view);
            self.msaa_bytes = texture_storage_bytes_with_samples(
                self.surface_format,
                self.output_width.max(1),
                self.output_height.max(1),
                self.msaa_samples,
            )
            .unwrap_or(0);
            self.msaa_tex = Some(tex);
            self.msaa_view = Some(view);
        } else {
            self.msaa_tex = None;
            self.msaa_view = None;
        }
        if self.working_space && self.working_space_msaa_samples > 1 {
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("working space msaa color"),
                size: wgpu::Extent3d {
                    width: self.output_width.max(1),
                    height: self.output_height.max(1),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: self.working_space_msaa_samples,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            self.ws_msaa_bytes = texture_storage_bytes_with_samples(
                wgpu::TextureFormat::Rgba16Float,
                self.output_width.max(1),
                self.output_height.max(1),
                self.working_space_msaa_samples,
            )
            .unwrap_or(0);
            self.ws_msaa_tex = Some(tex);
            self.ws_msaa_view = Some(view);
        } else {
            self.ws_msaa_tex = None;
            self.ws_msaa_view = None;
        }
        self.surface_resolve_tex = None;
        self.surface_resolve_view = None;
        self.surface_resolve_bytes = 0;
        if self.msaa_samples > 1 && !self.working_space {
            let width = self.output_width.max(1);
            let height = self.output_height.max(1);
            let tex = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("surface resolve"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.surface_format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: surface_view_formats,
                texture_binding_view_dimension: None,
            });
            let view = tex.create_view(&surface_view);
            self.surface_resolve_bytes =
                texture_storage_bytes(self.surface_format, width, height).unwrap_or(0);
            self.surface_resolve_tex = Some(tex);
            self.surface_resolve_view = Some(view);
        }

        self.depth_stencil_bytes = texture_storage_bytes_with_samples(
            wgpu::TextureFormat::Depth24PlusStencil8,
            self.output_width.max(1),
            self.output_height.max(1),
            self.active_surface_msaa_samples(),
        )
        .unwrap_or(0);
        self.depth_stencil_tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth-stencil (stencil clips)"),
            size: wgpu::Extent3d {
                width: self.output_width.max(1),
                height: self.output_height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: self.active_surface_msaa_samples(),
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        self.depth_stencil_view = self
            .depth_stencil_tex
            .create_view(&wgpu::TextureViewDescriptor::default());
    }

    fn active_surface_msaa_samples(&self) -> u32 {
        if self.working_space {
            self.working_space_msaa_samples
        } else {
            self.msaa_samples
        }
    }

    fn layer_target_format(&self) -> wgpu::TextureFormat {
        if self.working_space {
            wgpu::TextureFormat::Rgba16Float
        } else {
            self.output_format
        }
    }

    fn get_or_create_layer(
        &mut self,
        layer_id: u32,
        width: u32,
        height: u32,
        rect: repose_core::Rect,
        transient: bool,
    ) -> bool {
        if width == 0
            || height == 0
            || width > self.device.limits().max_texture_dimension_2d
            || height > self.device.limits().max_texture_dimension_2d
        {
            return false;
        }
        let needs_alloc = match self.layer_pool.get(&layer_id) {
            Some(lt) => {
                lt.width != width || lt.height != height || lt.format != self.layer_target_format()
            }
            None => true,
        };
        if !needs_alloc {
            if let Some(lt) = self.layer_pool.get_mut(&layer_id) {
                lt.rect_px = (rect.x, rect.y, rect.w, rect.h);
            }
            return true;
        }
        let color_bytes =
            texture_storage_bytes(self.layer_target_format(), width.max(1), height.max(1))
                .unwrap_or(MAX_GRAPHICS_LAYER_BYTES + 1);
        let depth_bytes = checked_image_bytes(width.max(1), height.max(1), 4)
            .unwrap_or(MAX_GRAPHICS_LAYER_BYTES + 1);
        let bytes = color_bytes.saturating_add(depth_bytes);
        let old = self.layer_pool.get(&layer_id);
        let old_bytes = old.map_or(0, |layer| layer.bytes);
        let old_transient_bytes =
            old.map_or(0, |layer| if layer.transient { layer.bytes } else { 0 });
        let transient_count = self
            .layer_pool
            .values()
            .filter(|layer| layer.transient)
            .count();
        let transient_count = transient_count
            .saturating_sub(usize::from(old.is_some_and(|layer| layer.transient)))
            .saturating_add(usize::from(transient));
        let count = self.layer_pool.len() + usize::from(!self.layer_pool.contains_key(&layer_id));
        let total = self
            .layer_bytes_total
            .saturating_sub(old_bytes)
            .saturating_add(bytes);
        let projected_gpu = self
            .gpu_bytes_total()
            .saturating_sub(old_bytes)
            .saturating_add(bytes);
        let projected_transient = self
            .transient_layer_bytes_total
            .saturating_sub(old_transient_bytes)
            .saturating_add(if transient { bytes } else { 0 });
        if count > MAX_GRAPHICS_LAYERS
            || (transient
                && (transient_count > MAX_TRANSIENT_GRAPHICS_LAYERS
                    || projected_transient > MAX_TRANSIENT_GRAPHICS_LAYER_BYTES))
            || bytes > MAX_GRAPHICS_LAYER_BYTES
            || total > MAX_GRAPHICS_LAYER_BYTES
            || projected_gpu > self.gpu_budget_bytes
        {
            log::warn!("graphics layer budget exhausted; layer {layer_id} skipped");
            if let Some(old) = self.layer_pool.remove(&layer_id) {
                self.layer_bytes_total = self.layer_bytes_total.saturating_sub(old.bytes);
                if old.transient {
                    self.transient_layer_bytes_total =
                        self.transient_layer_bytes_total.saturating_sub(old.bytes);
                }
            }
            return false;
        }
        if let Some(old) = self.layer_pool.remove(&layer_id) {
            self.layer_bytes_total = self.layer_bytes_total.saturating_sub(old.bytes);
            if old.transient {
                self.transient_layer_bytes_total =
                    self.transient_layer_bytes_total.saturating_sub(old.bytes);
            }
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("graphics layer"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.layer_target_format(),
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layer bind"),
            layout: &self.image_bind_layout_rgba,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.layer_sampler),
                },
            ],
        });
        let bind_linear = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("layer bind linear"),
            layout: &self.image_bind_layout_rgba,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.layer_sampler_linear),
                },
            ],
        });
        let depth_stencil_view = self.create_layer_depth_stencil(width, height);
        self.layer_pool.insert(
            layer_id,
            LayerTarget {
                texture: tex,
                view,
                bind,
                bind_linear,
                depth_stencil_view,
                width,
                height,
                format: self.layer_target_format(),
                bytes,
                rect_px: (rect.x, rect.y, rect.w, rect.h),
                transient,
            },
        );
        self.layer_bytes_total = self.layer_bytes_total.saturating_add(bytes);
        if transient {
            self.transient_layer_bytes_total =
                self.transient_layer_bytes_total.saturating_add(bytes);
        }
        true
    }

    /// Allocate (or reuse) the padded scratch layer holding the horizontal half
    /// of a separable blur for `layer_id` in `slot`.
    ///
    /// Scratch ids are handed out from [`BLUR_SCRATCH_ID_BASE`] and remembered
    /// per `(layer_id, slot)` in [`Self::blur_scratch_ids`], so a stable layer
    /// reuses its allocation across frames while a content blur and a shadow
    /// on the same layer never share one. Allocation goes through the layer
    /// pool (as a transient layer) and therefore respects the layer budget;
    /// `None` means the caller should composite unblurred.
    fn acquire_blur_scratch(&mut self, layer_id: u32, slot: u32, pad: (f32, f32)) -> Option<u32> {
        let src = self.layer_pool.get(&layer_id)?;
        let width_f = (src.width as f32 + pad.0 * 2.0).ceil();
        let height_f = (src.height as f32 + pad.1 * 2.0).ceil();
        let max_dim = self.device.limits().max_texture_dimension_2d as f32;
        if !width_f.is_finite()
            || !height_f.is_finite()
            || width_f < 1.0
            || height_f < 1.0
            || width_f > max_dim
            || height_f > max_dim
        {
            log::warn!("blur scratch size {width_f}x{height_f} is invalid");
            return None;
        }
        let next = self.blur_scratch_next;
        let scratch_id = match self.blur_scratch_ids.get(&(layer_id, slot)) {
            Some(&id) => id,
            None => {
                let id = BLUR_SCRATCH_ID_BASE.wrapping_add(next);
                self.blur_scratch_next = next.wrapping_add(1);
                self.blur_scratch_ids.insert((layer_id, slot), id);
                id
            }
        };
        let allocated = self.get_or_create_layer(
            scratch_id,
            width_f as u32,
            height_f as u32,
            repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w: width_f,
                h: height_f,
            },
            true,
        );
        allocated.then_some(scratch_id)
    }

    /// Emit the horizontal half of a separable blur for `source_layer` into a
    /// padded scratch layer, and return that scratch's id so the caller can
    /// finish the vertical axis when it composites.
    ///
    /// The scratch pass is spliced between the pass being built and the pass the
    /// caller continues in, so ordering stays: everything drawn so far, the
    /// horizontal blur, then the vertical composite. `None` means no scratch
    /// could be allocated and the caller should composite without the blur.
    ///
    /// `slot` picks the scratch this blur owns, so concurrent blurs of one
    /// layer (content and shadow) get their own texture. The horizontal
    /// instance carries no tint: the scratch holds the raw blurred signal and
    /// the caller applies the group alpha / shadow colour on the vertical pass,
    /// which would otherwise square the alpha across the two axes.
    ///
    /// `alpha_only` selects the shadow kernel (alpha, premultiplied by the
    /// tint the caller applies vertically) over the full-RGBA kernel used by
    /// `Modifier::blur`.
    #[allow(clippy::too_many_arguments)]
    fn emit_separable_blur(
        &mut self,
        source_layer: u32,
        slot: u32,
        sigma: [f32; 2],
        pad: (f32, f32),
        spread: (f32, f32),
        edge_mode: u32,
        alpha_only: bool,
        shape: [f32; 4],
        passes: &mut Vec<Pass>,
        current_pass: &mut Pass,
        next_pass_id: &mut u64,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<u32> {
        let (source_w, source_h) = {
            let source = self.layer_pool.get(&source_layer)?;
            (source.width as f32, source.height as f32)
        };
        // Spread grows the silhouette before blurring: the source is sampled
        // into an `expanded` region, still surrounded by `pad` texels of blur
        // room. Scaling sigma by source/expanded keeps the on-screen blur
        // radius (and therefore `pad`) unchanged.
        let spread_x = spread.0.max(-pad.0).max((1.0 - source_w) * 0.5);
        let spread_y = spread.1.max(-pad.1).max((1.0 - source_h) * 0.5);
        let expanded_w = (source_w + 2.0 * spread_x).max(1.0);
        let expanded_h = (source_h + 2.0 * spread_y).max(1.0);
        let alloc_pad = (pad.0 + spread_x, pad.1 + spread_y);
        let scratch_id = self.acquire_blur_scratch(source_layer, slot, alloc_pad)?;
        let (scratch_w, scratch_h) = {
            let scratch = self.layer_pool.get(&scratch_id)?;
            (scratch.width, scratch.height)
        };
        // Scratch texel (x, y) samples the source at (x - pad) / expanded, so
        // the grown silhouette occupies exactly `expanded` texels in the
        // middle of the scratch and the padding still falls outside 0..1.
        let uv = [
            -pad.0 / expanded_w,
            -pad.1 / expanded_h,
            1.0 + pad.0 / expanded_w,
            1.0 + pad.1 / expanded_h,
        ];
        let ndc = [-1.0, -1.0, 2.0, 2.0];
        let inst = BlurInstance {
            xywh: [ndc[0] + ndc[2] * 0.5, ndc[1] + ndc[3] * 0.5, ndc[2], ndc[3]],
            uv,
            color: [1.0, 1.0, 1.0, 1.0],
            sigma_px: [
                sigma[0] * source_w / expanded_w,
                sigma[1] * source_h / expanded_h,
            ],
            fwd_mat: [1.0, 0.0, 0.0, 1.0],
            axis: 0,
            edge_mode,
            shape,
        };
        let cmd = match self.upload_blur_instance(&inst, encoder) {
            Some(off) if alpha_only => Cmd::CompositeShadow {
                off,
                cnt: 1,
                layer_id: source_layer,
                spread_px: 0.0,
                inset: false,
            },
            Some(off) => Cmd::CompositeBlur {
                off,
                cnt: 1,
                layer_id: source_layer,
                blend: BlendMode::Alpha,
            },
            None => return None,
        };
        let target = current_pass.target;
        let scissor = current_pass.active_scissor;
        let resumed_pass_id = *next_pass_id;
        *next_pass_id += 1;
        let saved = std::mem::replace(
            current_pass,
            Pass {
                id: resumed_pass_id,
                target,
                initial_scissor: scissor.unwrap_or((0, 0, 1, 1)),
                active_scissor: scissor,
                clear_color: None,
                cmds: Vec::new(),
            },
        );
        passes.push(saved);
        let scratch_pass_id = *next_pass_id;
        *next_pass_id += 1;
        passes.push(Pass {
            id: scratch_pass_id,
            target: PassTarget::Layer(scratch_id),
            initial_scissor: (0, 0, scratch_w, scratch_h),
            active_scissor: Some((0, 0, scratch_w, scratch_h)),
            clear_color: Some([0.0, 0.0, 0.0, 0.0]),
            cmds: vec![cmd],
        });
        Some(scratch_id)
    }

    fn upload_blur_instance(
        &mut self,
        inst: &BlurInstance,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Option<u64> {
        self.blur_ring
            .grow_to_fit(
                &self.device,
                encoder,
                std::mem::size_of::<BlurInstance>() as u64,
            )
            .ok()?;
        self.blur_ring
            .alloc_write(&self.queue, bytemuck::bytes_of(inst))
            .ok()
    }
    fn create_layer_depth_stencil(&self, width: u32, height: u32) -> wgpu::TextureView {
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("layer depth-stencil"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth24PlusStencil8,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    fn ensure_globals_staging(&mut self, pass_count: usize) -> bool {
        let size = std::mem::size_of::<Globals>() as u64;
        let needed = match (pass_count.max(1) as u64).checked_mul(size) {
            Some(needed) => needed,
            None => return false,
        };
        if needed <= self.globals_staging_cap {
            return true;
        }
        let cap = needed
            .next_power_of_two()
            .min(self.device.limits().max_buffer_size);
        if cap < needed {
            return false;
        }
        self.globals_staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals staging"),
            size: cap,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        self.globals_staging_cap = cap;
        true
    }

    fn reset_atlas_storage(&mut self) {
        self.atlas_mask_epoch = self.atlas_mask_epoch.wrapping_add(1);
        self.atlas_color_epoch = self.atlas_color_epoch.wrapping_add(1);
        self.retained_passes = None;
        self.atlas_mask = init_atlas_mask(&self.device);
        self.atlas_color = init_atlas_color(&self.device);
        self.atlas_mask_bind = self.glyph_atlas_bindings(&self.atlas_mask.view);
        self.atlas_color_bind = self.glyph_atlas_bindings(&self.atlas_color.view);
        self.atlas_lcd = None;
        self.atlas_mask_pending = AtlasPending::default();
        self.atlas_color_pending = AtlasPending::default();
        self.atlas_mask_deferred.clear();
        self.atlas_color_deferred.clear();
    }

    /// Apply atlas growth and compaction scheduled during the previous frame.
    /// Called from `begin_frame`, before any glyph is batched: both operations
    /// re-pack the atlas, so running them mid-frame would leave already-batched
    /// instances pointing at the old packing.
    fn apply_atlas_pending(&mut self) {
        if self.atlas_mask_pending.grow {
            self.atlas_mask_pending.grow = false;
            let size = (self.atlas_mask.size * 2).min(MAX_GLYPH_ATLAS_SIZE);
            self.repack_mask(size);
        }
        if self.atlas_color_pending.grow {
            self.atlas_color_pending.grow = false;
            let size = (self.atlas_color.size * 2).min(MAX_GLYPH_ATLAS_SIZE);
            self.repack_color(size);
        }
        if self.frame_index.wrapping_sub(self.atlas_last_compact_frame)
            < ATLAS_COMPACT_MIN_FRAME_INTERVAL
        {
            return;
        }
        // Stay armed when a compaction finds nothing evictable, so the deferred
        // glyphs it would rescue get another chance next frame.
        if self.atlas_mask_pending.compact && self.compact_atlas_mask() {
            self.atlas_mask_pending.compact = false;
        }
        if self.atlas_color_pending.compact && self.compact_atlas_color() {
            self.atlas_color_pending.compact = false;
        }
    }

    /// Drop the least recently used mask glyphs and re-pack at the same size.
    /// A shelf packer cannot hand back an individual cell, so reclaiming space
    /// means evicting cold entries and rebuilding around the warm ones. Returns
    /// false when there was nothing to evict.
    fn compact_atlas_mask(&mut self) -> bool {
        let target = self.atlas_mask.used_area / ATLAS_COMPACT_KEEP_DEN * ATLAS_COMPACT_KEEP_NUM;
        if !evict_atlas_lru(
            &mut self.atlas_mask.map,
            &mut self.atlas_mask.used_area,
            self.frame_index,
            target,
        ) {
            return false;
        }
        let size = self.atlas_mask.size;
        self.repack_mask(size);
        self.atlas_last_compact_frame = self.frame_index;
        true
    }

    fn compact_atlas_color(&mut self) -> bool {
        let target = self.atlas_color.used_area / ATLAS_COMPACT_KEEP_DEN * ATLAS_COMPACT_KEEP_NUM;
        if !evict_atlas_lru(
            &mut self.atlas_color.map,
            &mut self.atlas_color.used_area,
            self.frame_index,
            target,
        ) {
            return false;
        }
        let size = self.atlas_color.size;
        self.repack_color(size);
        self.atlas_last_compact_frame = self.frame_index;
        true
    }

    /// Re-pack the mask atlas into a `new_size` texture and re-upload every
    /// surviving entry, preserving its recency so a repack does not make warm
    /// glyphs look cold.
    fn repack_mask(&mut self, new_size: u32) {
        self.atlas_mask_epoch = self.atlas_mask_epoch.wrapping_add(1);
        self.retained_passes = None;
        let atlas = GlyphAtlas::new(&self.device, new_size, wgpu::TextureFormat::R8Unorm);
        let old = std::mem::replace(&mut self.atlas_mask, atlas);
        self.atlas_mask_bind = self.glyph_atlas_bindings(&self.atlas_mask.view);
        self.atlas_lcd = None;
        self.atlas_mask_deferred.clear();
        let mut survivors: Vec<_> = old.map.into_iter().collect();
        survivors.sort_unstable_by_key(|(_, info)| std::cmp::Reverse(info.h as u32));
        for (key, previous) in survivors {
            let _ = self.upload_glyph_mask(key.clone());
            if let Some(info) = self.atlas_mask.map.get_mut(&key) {
                info.last_touch = previous.last_touch;
                info.last_used_frame = previous.last_used_frame;
            }
        }
    }

    /// Re-pack the color atlas into a `new_size` texture. See [`Self::repack_mask`].
    fn repack_color(&mut self, new_size: u32) {
        self.atlas_color_epoch = self.atlas_color_epoch.wrapping_add(1);
        self.retained_passes = None;
        let atlas = GlyphAtlas::new(&self.device, new_size, wgpu::TextureFormat::Rgba8UnormSrgb);
        let old = std::mem::replace(&mut self.atlas_color, atlas);
        self.atlas_color_bind = self.glyph_atlas_bindings(&self.atlas_color.view);
        self.atlas_color_deferred.clear();
        let mut survivors: Vec<_> = old.map.into_iter().collect();
        survivors.sort_unstable_by_key(|(_, info)| std::cmp::Reverse(info.h as u32));
        for (key, previous) in survivors {
            let _ = self.upload_glyph_color(key.clone());
            if let Some(info) = self.atlas_color.map.get_mut(&key) {
                info.last_touch = previous.last_touch;
                info.last_used_frame = previous.last_used_frame;
            }
        }
    }

    fn sync_text_caches(&mut self) {
        let generation = repose_text::font_generation();
        if generation == self.atlas_generation {
            return;
        }
        self.atlas_generation = generation;
        self.reset_atlas_storage();
        self.atlas_mask_failures.clear();
        self.atlas_color_failures.clear();
        self.glyph_outline_cache.clear();
        self.slug_draw_cache.clear();
        self.slug_draw_cache_bytes_total = 0;
        self.slug_cache = slug::GlyphSlugCache::new();
    }

    fn shape_text_cached(
        &mut self,
        text: &Arc<str>,
        px: f32,
        line_height_ratio: f32,
        font_family: Option<&'static str>,
        font_weight: u16,
        font_style: u8,
        letter_spacing: f32,
        variation: Option<&Arc<str>>,
    ) -> Arc<repose_text::SharedShapedText> {
        repose_text::with_display_scale(self.pixels_per_point, || {
            repose_text::shape_line_cached(
                text.as_ref(),
                px,
                line_height_ratio,
                font_family,
                font_weight,
                font_style,
                letter_spacing,
                variation.map(AsRef::as_ref),
            )
        })
    }

    fn slug_draw_key(
        cache_key: &repose_text::CacheKey,
        fill: bool,
        stroke_key: Option<&slug::StrokeTessKey>,
        transform: &Transform,
        origin: (f32, f32),
        px: f32,
        target: (f32, f32),
        color: [f32; 4],
    ) -> SlugDrawKey {
        let linear = transform.linear();
        SlugDrawKey {
            cache_key: cache_key.clone(),
            fill,
            stroke: stroke_key.cloned(),
            transform: [
                linear[0].to_bits(),
                linear[1].to_bits(),
                linear[2].to_bits(),
                linear[3].to_bits(),
                transform.scale_x.to_bits(),
                transform.scale_y.to_bits(),
                transform.translate_x.to_bits(),
                transform.translate_y.to_bits(),
                transform.rotate.to_bits(),
                transform.shear_x.to_bits(),
                transform.shear_y.to_bits(),
            ],
            origin: [origin.0.to_bits(), origin.1.to_bits()],
            px_bits: px.to_bits(),
            target: [target.0.to_bits(), target.1.to_bits()],
            color: color.map(f32::to_bits),
        }
    }

    fn evict_slug_draw_cache(&mut self) -> bool {
        let victim = self
            .slug_draw_cache
            .iter()
            .filter(|(_, entry)| entry.last_used_frame != self.frame_index)
            .min_by_key(|(_, entry)| entry.last_touch_frame)
            .map(|(key, _)| key.clone());
        let Some(victim) = victim else {
            return false;
        };
        let Some(entry) = self.slug_draw_cache.remove(&victim) else {
            return false;
        };
        self.slug_draw_cache_bytes_total =
            self.slug_draw_cache_bytes_total.saturating_sub(entry.bytes);
        true
    }

    fn reserve_slug_draw_cache(&mut self, bytes: u64) -> bool {
        while self.slug_draw_cache.len() >= MAX_SLUG_DRAW_CACHE_ENTRIES
            || self.slug_draw_cache_bytes_total.saturating_add(bytes) > MAX_SLUG_DRAW_CACHE_BYTES
        {
            if !self.evict_slug_draw_cache() {
                return false;
            }
        }
        true
    }

    fn get_cached_slug_vertices(&mut self, key: &SlugDrawKey) -> Option<Arc<[slug::TessVertex]>> {
        let touch = self.next_cache_touch();
        self.slug_draw_cache.get_mut(key).map(|entry| {
            entry.last_used_frame = self.frame_index;
            entry.last_touch_frame = touch;
            entry.vertices.clone()
        })
    }

    fn cached_slug_vertices(
        &mut self,
        key: SlugDrawKey,
        vertices: Vec<slug::TessVertex>,
    ) -> Arc<[slug::TessVertex]> {
        let touch = self.next_cache_touch();
        if let Some(entry) = self.slug_draw_cache.get_mut(&key) {
            entry.last_used_frame = self.frame_index;
            entry.last_touch_frame = touch;
            return entry.vertices.clone();
        }
        let bytes = slug_draw_cache_entry_bytes(vertices.len());
        if bytes > MAX_SLUG_DRAW_CACHE_BYTES || !self.reserve_slug_draw_cache(bytes) {
            return Arc::from(vertices);
        }
        let touch = self.next_cache_touch();
        let vertices: Arc<[slug::TessVertex]> = Arc::from(vertices);
        self.slug_draw_cache.insert(
            key,
            SlugDrawCacheEntry {
                vertices: vertices.clone(),
                bytes,
                last_used_frame: self.frame_index,
                last_touch_frame: touch,
            },
        );
        self.slug_draw_cache_bytes_total = self.slug_draw_cache_bytes_total.saturating_add(bytes);
        vertices
    }

    fn cached_glyph_outline(
        &mut self,
        cache_key: &repose_text::CacheKey,
    ) -> Option<Arc<[repose_text::Command]>> {
        let touch = self.next_cache_touch();
        if let Some(entry) = self.glyph_outline_cache.get_mut(cache_key) {
            entry.last_touch = touch;
            return entry.commands.clone();
        }
        let commands = repose_text::extract_outline_commands(cache_key)
            .map(Arc::from)
            .filter(|commands: &Arc<[repose_text::Command]>| !commands.is_empty());
        if self.glyph_outline_cache.len() >= MAX_GLYPH_OUTLINE_CACHE_ENTRIES {
            self.trim_glyph_outline_cache();
        }
        self.glyph_outline_cache.insert(
            cache_key.clone(),
            GlyphOutlineEntry {
                commands: commands.clone(),
                last_touch: touch,
            },
        );
        commands
    }

    /// Drop the coldest outlines so a working set larger than the cap degrades
    /// into steady churn instead of a full rebuild on every miss.
    fn trim_glyph_outline_cache(&mut self) {
        let target = (MAX_GLYPH_OUTLINE_CACHE_ENTRIES / ATLAS_COMPACT_KEEP_DEN as usize)
            * ATLAS_COMPACT_KEEP_NUM as usize;
        let mut victims: Vec<(u64, repose_text::CacheKey)> = self
            .glyph_outline_cache
            .iter()
            .map(|(key, entry)| (entry.last_touch, key.clone()))
            .collect();
        victims.sort_unstable_by_key(|victim| victim.0);
        for (_, key) in victims {
            if self.glyph_outline_cache.len() <= target {
                break;
            }
            self.glyph_outline_cache.remove(&key);
        }
    }

    fn glyph_atlas_bindings(&self, view: &wgpu::TextureView) -> GlyphAtlasBindings {
        glyph_atlas_bindings(
            &self.device,
            &self.text_bind_layout,
            view,
            &self.image_sampler_nearest,
            &self.image_sampler,
        )
    }

    fn mark_atlas_mask_failure(&mut self, key: MaskKey) {
        if self.atlas_mask_failures.len() >= MAX_GLYPH_ATLAS_ENTRIES {
            self.atlas_mask_failures.clear();
        }
        self.atlas_mask_failures.insert(key);
    }

    fn mark_atlas_color_failure(&mut self, key: repose_text::CacheKey) {
        if self.atlas_color_failures.len() >= MAX_GLYPH_ATLAS_ENTRIES {
            self.atlas_color_failures.clear();
        }
        self.atlas_color_failures.insert(key);
    }

    fn upload_glyph_mask(&mut self, keyp: MaskKey) -> Option<GlyphInfo> {
        let touch = self.next_cache_touch();
        if let Some(info) = self.atlas_mask.map.get_mut(&keyp) {
            info.last_touch = touch;
            info.last_used_frame = self.frame_index;
            return Some(*info);
        }
        if self.atlas_mask_failures.contains(&keyp) || self.atlas_mask_deferred.contains(&keyp) {
            return None;
        }

        let Some(gb) = repose_text::rasterize_mask(&keyp.glyph, keyp.bin_x, keyp.hinted, keyp.lcd)
        else {
            self.mark_atlas_mask_failure(keyp);
            return None;
        };
        let w = gb.placement.width;
        let h = gb.placement.height;
        if w + 2 > MAX_GLYPH_ATLAS_SIZE || h + 2 > MAX_GLYPH_ATLAS_SIZE {
            self.mark_atlas_mask_failure(keyp);
            return None;
        }
        let Ok(expected) = checked_image_bytes_usize(w, h, if keyp.lcd { 4 } else { 1 }) else {
            self.mark_atlas_mask_failure(keyp);
            return None;
        };
        if gb.data.len() < expected {
            self.mark_atlas_mask_failure(keyp);
            return None;
        }
        let Some((x, y)) = self.atlas_mask.reserve(w, h, &mut self.atlas_mask_pending) else {
            defer_atlas_glyph(&mut self.atlas_mask_deferred, keyp);
            return None;
        };
        if keyp.lcd {
            // The shelf still reserves the space, but the pixels go to the LCD
            // atlas, so the mask budget must not be charged for them.
            self.atlas_mask.used_area = self
                .atlas_mask
                .used_area
                .saturating_sub(u64::from(w) * u64::from(h));
        }

        let kind = if keyp.lcd {
            let _ = self.atlas_lcd.get_or_insert_with(|| {
                let tex = glyph_atlas_texture(
                    &self.device,
                    self.atlas_mask.size,
                    wgpu::TextureFormat::Rgba8Unorm,
                );
                let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
                let bind = glyph_atlas_bind(
                    &self.device,
                    &self.text_bind_layout,
                    &view,
                    &self.image_sampler_nearest,
                );
                (tex, bind)
            });
            AtlasWriteKind::Lcd
        } else {
            AtlasWriteKind::Mask
        };
        self.atlas_pending_writes.push(PendingGlyphWrite {
            kind,
            epoch: self.atlas_mask_epoch,
            x,
            y,
            w,
            h,
            data: gb.data,
        });

        let info = GlyphInfo {
            u0: x as f32 / self.atlas_mask.size as f32,
            v0: y as f32 / self.atlas_mask.size as f32,
            u1: (x + w) as f32 / self.atlas_mask.size as f32,
            v1: (y + h) as f32 / self.atlas_mask.size as f32,
            w: w as f32,
            h: h as f32,
            left: gb.placement.left,
            top: gb.placement.top,
            last_touch: touch,
            last_used_frame: self.frame_index,
            mask_area: if keyp.lcd {
                0
            } else {
                u64::from(w) * u64::from(h)
            },
        };
        self.atlas_mask.map.insert(keyp, info);
        Some(info)
    }

    fn upload_glyph_color(&mut self, keyp: repose_text::CacheKey) -> Option<GlyphInfo> {
        let touch = self.next_cache_touch();
        if let Some(info) = self.atlas_color.map.get_mut(&keyp) {
            info.last_touch = touch;
            info.last_used_frame = self.frame_index;
            return Some(*info);
        }
        if self.atlas_color_failures.contains(&keyp) || self.atlas_color_deferred.contains(&keyp) {
            return None;
        }
        let Some(gb) = repose_text::rasterize_color(&keyp) else {
            self.mark_atlas_color_failure(keyp);
            return None;
        };
        let w = gb.placement.width;
        let h = gb.placement.height;
        if w == 0 || h == 0 {
            self.mark_atlas_color_failure(keyp);
            return None;
        }
        let Ok(expected) = checked_image_bytes_usize(w, h, 4) else {
            self.mark_atlas_color_failure(keyp);
            return None;
        };
        if gb.data.len() < expected {
            self.mark_atlas_color_failure(keyp);
            return None;
        }
        if w + 2 > MAX_GLYPH_ATLAS_SIZE || h + 2 > MAX_GLYPH_ATLAS_SIZE {
            self.mark_atlas_color_failure(keyp);
            return None;
        }
        let Some((x, y)) = self
            .atlas_color
            .reserve(w, h, &mut self.atlas_color_pending)
        else {
            defer_atlas_glyph(&mut self.atlas_color_deferred, keyp);
            return None;
        };

        self.atlas_pending_writes.push(PendingGlyphWrite {
            kind: AtlasWriteKind::Color,
            epoch: self.atlas_color_epoch,
            x,
            y,
            w,
            h,
            data: gb.data,
        });
        let info = GlyphInfo {
            u0: x as f32 / self.atlas_color.size as f32,
            v0: y as f32 / self.atlas_color.size as f32,
            u1: (x + w) as f32 / self.atlas_color.size as f32,
            v1: (y + h) as f32 / self.atlas_color.size as f32,
            w: w as f32,
            h: h as f32,
            left: gb.placement.left,
            top: gb.placement.top,
            last_touch: touch,
            last_used_frame: self.frame_index,
            mask_area: 0,
        };
        self.atlas_color.map.insert(keyp, info);
        Some(info)
    }

    fn flush_atlas_writes(&mut self) {
        let writes = std::mem::take(&mut self.atlas_pending_writes);
        for write in writes {
            let current_epoch = match write.kind {
                AtlasWriteKind::Mask | AtlasWriteKind::Lcd => self.atlas_mask_epoch,
                AtlasWriteKind::Color => self.atlas_color_epoch,
            };
            if write.epoch != current_epoch {
                continue;
            }
            if write.data.len() < (write.w * write.h) as usize * write.kind.bpp() as usize {
                continue;
            }
            let texture = match write.kind {
                AtlasWriteKind::Mask => &self.atlas_mask.tex,
                AtlasWriteKind::Lcd => match self.atlas_lcd.as_ref() {
                    Some((texture, _)) => texture,
                    None => continue,
                },
                AtlasWriteKind::Color => &self.atlas_color.tex,
            };
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfoBase {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: write.x,
                        y: write.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &write.data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(write.w * write.kind.bpp()),
                    rows_per_image: Some(write.h),
                },
                wgpu::Extent3d {
                    width: write.w,
                    height: write.h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }
}

/// Pack the shape brush enums into the single `bits` word the shaders read, so
/// they cost one flat varying instead of three locations.
fn pack_shape_bits(brush_type: u32, grad_kind: u32, tile_mode: u32, cap: u32) -> u32 {
    debug_assert!(brush_type < 4 && grad_kind < 4 && tile_mode < 4 && cap < 4);
    (brush_type & 3) | ((grad_kind & 3) << 2) | ((tile_mode & 3) << 4) | ((cap & 3) << 6)
}

fn tile_mode_bits(mode: TileMode) -> u32 {
    match mode {
        TileMode::Clamp => 0,
        TileMode::Repeated => 1,
        TileMode::Mirror => 2,
    }
}

fn pack_shape_bits_with_stops(
    brush_type: u32,
    grad_kind: u32,
    tile_mode: u32,
    cap: u32,
    stop_table: u32,
) -> u32 {
    pack_shape_bits(brush_type, grad_kind, tile_mode, cap) | ((stop_table & 0xFFF) << 8)
}

fn push_shape_stops(tables: &mut Vec<ShapeGradientStopsGpu>, stops: &GradientStops) -> u32 {
    let id = tables.len() as u32;
    if id < MAX_SHAPE_GRADIENT_TABLES {
        tables.push(ShapeGradientStopsGpu::from_stops(stops));
        id
    } else {
        0
    }
}

fn stop_endpoints(stops: &GradientStops) -> ([f32; 4], [f32; 4]) {
    let slice = stops.as_slice();
    match slice.first() {
        Some(first) => (
            first.color.to_linear(),
            slice
                .last()
                .map(|s| s.color.to_linear())
                .unwrap_or(first.color.to_linear()),
        ),
        None => ([0.0; 4], [0.0; 4]),
    }
}

/// Packed brush fields shared by the shape instances (border, ellipse,
/// ellipse border, arc). Gradient endpoints are shape-local px; the shaders
/// recenter `(0,0)` at the shape top-left. Radial packs `center` into
/// `grad_p0` and `radius` into `grad_p1.x`; sweep packs `center` into
/// `grad_p0`.
///
/// `rect` is the shape's scene-space bounds and `transform` the accumulated
/// scene transform.
/// Endpoints are converted from shape-local px through the inverse linear
/// part so rotation and uniform scale cancel against the shader's
/// un-rotation. Non-uniform scale and shear distort the gradient the same
/// way they distort the shape (the shader un-rotates but cannot un-scale
/// pixels).
fn brush_to_shape_fields(
    brush: &Brush,
    rect: &repose_core::Rect,
    transform: &Transform,
    stop_tables: &mut Vec<ShapeGradientStopsGpu>,
) -> (u32, u32, [f32; 4], [f32; 4], [f32; 2], [f32; 2], u32, u32) {
    let to_local = |p: Vec2| {
        let m = transform.linear();
        let det = m[0] * m[3] - m[1] * m[2];
        if det.abs() < 1e-12 {
            return [p.x, p.y];
        }
        [
            (m[3] * p.x - m[1] * p.y) / det,
            (-m[2] * p.x + m[0] * p.y) / det,
        ]
    };
    match brush {
        Brush::Solid(c) => (
            0u32,
            0u32,
            c.to_linear(),
            [0.0; 4],
            [0.0; 2],
            [0.0; 2],
            0u32,
            0u32,
        ),
        Brush::Linear {
            start,
            end,
            start_color,
            end_color,
        } => (
            1u32,
            0u32,
            start_color.to_linear(),
            end_color.to_linear(),
            to_local(*start),
            to_local(*end),
            0u32,
            0u32,
        ),
        Brush::LinearNormalized {
            start,
            end,
            start_color,
            end_color,
        } => (
            1u32,
            0u32,
            start_color.to_linear(),
            end_color.to_linear(),
            to_local(Vec2 {
                x: start.x * rect.w,
                y: start.y * rect.h,
            }),
            to_local(Vec2 {
                x: end.x * rect.w,
                y: end.y * rect.h,
            }),
            0u32,
            0u32,
        ),
        Brush::Radial {
            center,
            radius,
            start_color,
            end_color,
        } => (
            1u32,
            1u32,
            start_color.to_linear(),
            end_color.to_linear(),
            to_local(*center),
            [radius.max(0.0), 0.0],
            0u32,
            0u32,
        ),
        Brush::Sweep {
            center,
            start_color,
            end_color,
        } => (
            1u32,
            2u32,
            start_color.to_linear(),
            end_color.to_linear(),
            to_local(*center),
            [0.0, 0.0],
            0u32,
            0u32,
        ),
        Brush::LinearStops {
            start,
            end,
            stops,
            tile_mode,
        } => {
            let id = push_shape_stops(stop_tables, stops);
            let (color0, color1) = stop_endpoints(stops);
            (
                2u32,
                0u32,
                color0,
                color1,
                to_local(*start),
                to_local(*end),
                tile_mode_bits(*tile_mode),
                id,
            )
        }
        Brush::LinearNormalizedStops {
            start,
            end,
            stops,
            tile_mode,
        } => {
            let id = push_shape_stops(stop_tables, stops);
            let (color0, color1) = stop_endpoints(stops);
            (
                2u32,
                0u32,
                color0,
                color1,
                to_local(Vec2 {
                    x: start.x * rect.w,
                    y: start.y * rect.h,
                }),
                to_local(Vec2 {
                    x: end.x * rect.w,
                    y: end.y * rect.h,
                }),
                tile_mode_bits(*tile_mode),
                id,
            )
        }
        Brush::RadialStops {
            center,
            radius,
            stops,
            tile_mode,
        } => {
            let id = push_shape_stops(stop_tables, stops);
            let (color0, color1) = stop_endpoints(stops);
            (
                2u32,
                1u32,
                color0,
                color1,
                to_local(*center),
                [radius.max(0.0), 0.0],
                tile_mode_bits(*tile_mode),
                id,
            )
        }
        Brush::SweepStops {
            center,
            stops,
            tile_mode,
        } => {
            let id = push_shape_stops(stop_tables, stops);
            let (color0, color1) = stop_endpoints(stops);
            (
                2u32,
                2u32,
                color0,
                color1,
                to_local(*center),
                [0.0, 0.0],
                tile_mode_bits(*tile_mode),
                id,
            )
        }
        _ => (
            0u32, 0u32, [0.0; 4], [0.0; 4], [0.0; 2], [0.0; 2], 0u32, 0u32,
        ),
    }
}

/// Lyon path for a `ShapePath`, in px (each Dp command scaled by `ppp`).
fn shape_path_to_lyon(path: &ShapePath, ppp: f32) -> Option<lyon_path::Path> {
    use lyon_path::math::Point;

    let point = |x: Dp, y: Dp| Point::new(x.0 * ppp, y.0 * ppp);
    let finite = |p: Point| p.x.is_finite() && p.y.is_finite();
    let mut builder = lyon_path::Path::builder();
    let mut open = false;
    for command in &path.commands {
        match *command {
            PathCommand::MoveTo(x, y) => {
                let p = point(x, y);
                if !finite(p) {
                    return None;
                }
                if open {
                    builder.end(false);
                }
                builder.begin(p);
                open = true;
            }
            PathCommand::LineTo(x, y) => {
                if !open {
                    continue;
                }
                let p = point(x, y);
                if !finite(p) {
                    return None;
                }
                builder.line_to(p);
            }
            PathCommand::CubicTo { c1, c2, end } => {
                if !open {
                    continue;
                }
                let c1 = point(c1.0, c1.1);
                let c2 = point(c2.0, c2.1);
                let end = point(end.0, end.1);
                if !finite(c1) || !finite(c2) || !finite(end) {
                    return None;
                }
                builder.cubic_bezier_to(c1, c2, end);
            }
            PathCommand::Close => {
                if open {
                    builder.close();
                    open = false;
                }
            }
        }
    }
    if open {
        builder.end(false);
    }
    Some(builder.build())
}

fn shape_mesh_from_buffers(
    buffers: lyon_tessellation::VertexBuffers<lyon_path::math::Point, u16>,
) -> Option<repose_core::VectorMeshData> {
    if buffers.indices.is_empty() {
        return None;
    }
    let vertices: Arc<[repose_core::VectorVertex]> = buffers
        .vertices
        .iter()
        .map(|v| repose_core::VectorVertex {
            pos: [v.x, v.y],
            color: [1.0; 4],
            uv: [0.0, 0.0],
        })
        .collect();
    let indices: Arc<[u32]> = buffers.indices.iter().map(|&i| i as u32).collect();
    Some(repose_core::VectorMeshData { vertices, indices })
}

/// Tessellate a shape path into mesh-local px. `stroke` selects a stroked
/// outline instead of a filled interior. The caller applies the node's px
/// offset through the mesh transform, so gradient endpoints stay in the same
/// local space as the vertices.
fn tessellate_shape_path(
    path: &ShapePath,
    ppp: f32,
    stroke: Option<Px>,
    cap: StrokeCap,
) -> Option<repose_core::VectorMeshData> {
    use lyon_tessellation::{
        FillTessellator, StrokeTessellator, VertexBuffers, geometry_builder::simple_builder,
    };

    let lyon_path = shape_path_to_lyon(path, ppp)?;
    let mut buffers: VertexBuffers<lyon_path::math::Point, u16> = VertexBuffers::new();
    if let Some(width) = stroke {
        if !width.0.is_finite() || width.0 <= 0.0 {
            return None;
        }
        StrokeTessellator::new()
            .tessellate_path(
                &lyon_path,
                &lyon_tessellation::StrokeOptions::default()
                    .with_tolerance(0.25)
                    .with_line_width(width.0)
                    .with_line_cap(match cap {
                        StrokeCap::Butt => lyon_tessellation::LineCap::Butt,
                        StrokeCap::Round => lyon_tessellation::LineCap::Round,
                        StrokeCap::Square => lyon_tessellation::LineCap::Square,
                    }),
                &mut simple_builder(&mut buffers),
            )
            .ok()?;
    } else {
        FillTessellator::new()
            .tessellate_path(
                &lyon_path,
                &lyon_tessellation::FillOptions::default().with_tolerance(0.25),
                &mut simple_builder(&mut buffers),
            )
            .ok()?;
    }
    shape_mesh_from_buffers(buffers)
}

/// Ellipse inscribed in `rect`, tessellated in mesh-local px so the caller can
/// place it with the same transform machinery as a path clip.
fn tessellate_shape_ellipse(rect: repose_core::Rect) -> Option<repose_core::VectorMeshData> {
    use lyon_tessellation::{FillTessellator, VertexBuffers, geometry_builder::simple_builder};

    let rx = (rect.w * 0.5).max(0.0);
    let ry = (rect.h * 0.5).max(0.0);
    if !rx.is_finite() || !ry.is_finite() || rx <= 0.0 || ry <= 0.0 {
        return None;
    }
    let mut builder = lyon_path::Path::builder();
    builder.add_ellipse(
        lyon_path::math::Point::new(rect.w * 0.5, rect.h * 0.5),
        lyon_path::math::Vector::new(rx, ry),
        lyon_path::math::Angle::radians(0.0),
        lyon_path::Winding::Positive,
    );
    let path = builder.build();
    let mut buffers: VertexBuffers<lyon_path::math::Point, u16> = VertexBuffers::new();
    FillTessellator::new()
        .tessellate_path(
            &path,
            &lyon_tessellation::FillOptions::default().with_tolerance(0.25),
            &mut simple_builder(&mut buffers),
        )
        .ok()?;
    shape_mesh_from_buffers(buffers)
}

/// Conservative bounds of a shape path in scene px, used for culling without
/// tessellating every frame. Stroke width, when present, expands the bounds.
fn shape_path_aabb(
    path: &ShapePath,
    ppp: f32,
    offset: (f32, f32),
    stroke: Option<Px>,
) -> repose_core::Rect {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut include = |x: f32, y: f32| {
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    };
    let point = |x: Dp, y: Dp| (x.0 * ppp + offset.0, y.0 * ppp + offset.1);
    for command in &path.commands {
        match *command {
            PathCommand::MoveTo(x, y) | PathCommand::LineTo(x, y) => {
                let (x, y) = point(x, y);
                include(x, y);
            }
            PathCommand::CubicTo { c1, c2, end } => {
                for (x, y) in [c1, c2, end] {
                    let (x, y) = point(x, y);
                    include(x, y);
                }
            }
            PathCommand::Close => {}
        }
    }
    let pad = stroke.map_or(0.0, |w| w.0.max(0.0) * 0.5);
    if !min_x.is_finite() || !min_y.is_finite() {
        return repose_core::Rect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        };
    }
    repose_core::Rect {
        x: min_x - pad,
        y: min_y - pad,
        w: (max_x - min_x).max(0.0) + pad * 2.0,
        h: (max_y - min_y).max(0.0) + pad * 2.0,
    }
}

/// Convert a shape brush to a vector-mesh paint. Solid colors become a
/// degenerate two-stop linear ramp (both endpoints at the origin), which the
/// mesh shader evaluates as a constant; that keeps tessellated geometry
/// color-independent and cacheable. Gradient endpoints stay in mesh-local px,
/// matching the local vertices.
fn brush_to_paint_desc(brush: &Brush, rect: repose_core::Rect) -> repose_core::PaintDesc {
    use repose_core::PaintDesc as P;
    let scaled = |p: Vec2| Vec2 {
        x: p.x * rect.w,
        y: p.y * rect.h,
    };
    let stop_colors = |stops: &GradientStops| {
        let slice = stops.as_slice();
        let transparent = repose_core::Color::TRANSPARENT;
        (
            slice.first().map_or(transparent, |s| s.color),
            slice.last().map_or(transparent, |s| s.color),
        )
    };
    match *brush {
        Brush::Solid(c) => P::Linear {
            start: Vec2::ZERO,
            end: Vec2::ZERO,
            start_color: c,
            end_color: c,
        },
        Brush::Linear {
            start,
            end,
            start_color,
            end_color,
        } => P::Linear {
            start,
            end,
            start_color,
            end_color,
        },
        Brush::LinearNormalized {
            start,
            end,
            start_color,
            end_color,
        } => P::Linear {
            start: scaled(start),
            end: scaled(end),
            start_color,
            end_color,
        },
        Brush::Radial {
            center,
            radius,
            start_color,
            end_color,
        } => P::Radial {
            center,
            radius,
            start_color,
            end_color,
        },
        Brush::Sweep {
            center,
            start_color,
            end_color,
        } => P::Sweep {
            center,
            start_color,
            end_color,
        },
        Brush::LinearStops {
            start, end, stops, ..
        } => P::LinearStops { start, end, stops },
        Brush::LinearNormalizedStops {
            start, end, stops, ..
        } => P::LinearStops {
            start: scaled(start),
            end: scaled(end),
            stops,
        },
        Brush::RadialStops {
            center,
            radius,
            stops,
            ..
        } => P::RadialStops {
            center,
            radius,
            stops,
        },
        Brush::SweepStops { center, stops, .. } => {
            let (start_color, end_color) = stop_colors(&stops);
            P::Sweep {
                center,
                start_color,
                end_color,
            }
        }
        _ => P::Linear {
            start: Vec2::ZERO,
            end: Vec2::ZERO,
            start_color: repose_core::Color::TRANSPARENT,
            end_color: repose_core::Color::TRANSPARENT,
        },
    }
}

fn brush_to_instance_fields(brush: &Brush) -> (u32, [f32; 4], [f32; 4], [f32; 2], [f32; 2]) {
    match brush {
        Brush::Solid(c) => (
            0u32,
            c.to_linear(),
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
        ),
        Brush::Linear {
            start,
            end,
            start_color,
            end_color,
        } => (
            1u32,
            start_color.to_linear(),
            end_color.to_linear(),
            [start.x, start.y],
            [end.x, end.y],
        ),
        Brush::LinearNormalized {
            start,
            end,
            start_color,
            end_color,
        } => (
            1u32,
            start_color.to_linear(),
            end_color.to_linear(),
            [start.x, start.y],
            [end.x, end.y],
        ),
        Brush::Radial { start_color, .. } => (
            0u32,
            start_color.to_linear(),
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
        ),
        Brush::Sweep { start_color, .. } => (
            0u32,
            start_color.to_linear(),
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0],
            [0.0, 1.0],
        ),
        Brush::LinearStops {
            start, end, stops, ..
        }
        | Brush::LinearNormalizedStops {
            start, end, stops, ..
        } => {
            let (color0, color1) = stop_endpoints(stops);
            (1u32, color0, color1, [start.x, start.y], [end.x, end.y])
        }
        Brush::RadialStops { stops, .. } | Brush::SweepStops { stops, .. } => {
            let (color0, _) = stop_endpoints(stops);
            (0u32, color0, [0.0; 4], [0.0, 0.0], [0.0, 1.0])
        }
        _ => (0u32, [0.0; 4], [0.0; 4], [0.0; 2], [0.0; 2]),
    }
}

/// Fallback color when a [`Brush`] reaches a solid-only path (glyph atlas
/// uploads for gradient text). Uses the gradient's start color.
#[allow(dead_code)]
fn brush_to_solid_color(brush: &Brush) -> [f32; 4] {
    match brush {
        Brush::Solid(c) => c.to_linear(),
        Brush::Linear { start_color, .. } => start_color.to_linear(),
        Brush::LinearNormalized { start_color, .. } => start_color.to_linear(),
        Brush::Radial { start_color, .. } => start_color.to_linear(),
        Brush::Sweep { start_color, .. } => start_color.to_linear(),
        Brush::LinearStops { stops, .. }
        | Brush::LinearNormalizedStops { stops, .. }
        | Brush::RadialStops { stops, .. }
        | Brush::SweepStops { stops, .. } => stop_endpoints(stops).0,
        _ => [0.0; 4],
    }
}

fn glyph_atlas_bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("glyph atlas bind"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

fn glyph_atlas_bindings(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    view: &wgpu::TextureView,
    nearest: &wgpu::Sampler,
    linear: &wgpu::Sampler,
) -> GlyphAtlasBindings {
    GlyphAtlasBindings {
        nearest: glyph_atlas_bind(device, layout, view, nearest),
        linear: glyph_atlas_bind(device, layout, view, linear),
    }
}

fn glyph_atlas_texture(
    device: &wgpu::Device,
    size: u32,
    format: wgpu::TextureFormat,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("glyph atlas"),
        size: wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

fn init_atlas_mask(device: &wgpu::Device) -> GlyphAtlas<MaskKey> {
    GlyphAtlas::new(device, 1024, wgpu::TextureFormat::R8Unorm)
}

fn init_atlas_color(device: &wgpu::Device) -> GlyphAtlas<repose_text::CacheKey> {
    GlyphAtlas::new(device, 1024, wgpu::TextureFormat::Rgba8UnormSrgb)
}

#[cfg(feature = "winit-surface")]
impl WgpuSurfaceBackend {
    /// Drop the surface, keeping device/queue/pipelines. Releases the old
    /// native-window binding. Call `recreate_surface` to present again.
    pub fn take_surface(&mut self) -> Option<wgpu::Surface<'static>> {
        self.surface.take()
    }

    pub fn detach_window(&mut self) {
        self.surface = None;
        self.window = None;
        self.pending_reconfigure = false;
        self.renderer.resize(0, 0);
    }

    #[cfg(target_os = "android")]
    pub fn attach_external_surface(
        &mut self,
        native_window: ndk::native_window::NativeWindow,
        width: u32,
        height: u32,
    ) -> anyhow::Result<()> {
        self.detach_external_surface();
        let instance = self
            .instance
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no wgpu instance retained"))?;
        let config = self
            .surface_config
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("no surface config retained"))?
            .clone();
        let target = wgpu::SurfaceTarget::from_window_without_display(native_window);
        let surface = instance.create_surface(target)?;
        log::info!("external surface attached: requested {width}x{height}");
        let (width, height) = clamp_output_size(
            width,
            height,
            self.renderer.device.limits().max_texture_dimension_2d,
        );
        let mut config = config;
        config.width = width;
        config.height = height;
        if let Some(adapter) = self.adapter.as_ref() {
            let caps = surface.get_capabilities(adapter);
            if !caps.formats.contains(&config.format) {
                anyhow::bail!(
                    "external surface does not support renderer format {:?}",
                    config.format
                );
            }
            if !caps.present_modes.contains(&config.present_mode)
                && let Some(mode) = caps.present_modes.first().copied()
            {
                config.present_mode = mode;
            }
            if let Some(alpha) = caps.alpha_modes.first().copied() {
                config.alpha_mode = alpha;
            }
        }
        if width > 0 && height > 0 {
            surface.configure(&self.renderer.device, &config);
        }
        log::info!(
            "external surface configured: {}x{} format={:?}",
            config.width,
            config.height,
            config.format
        );
        self.external_surface = Some((surface, config));
        Ok(())
    }

    #[cfg(target_os = "android")]
    pub fn resize_external_surface(&mut self, width: u32, height: u32) {
        let Some((surface, config)) = self.external_surface.as_mut() else {
            return;
        };
        let (width, height) = clamp_output_size(
            width,
            height,
            self.renderer.device.limits().max_texture_dimension_2d,
        );
        if config.width == width && config.height == height {
            return;
        }
        config.width = width;
        config.height = height;
        if width > 0 && height > 0 {
            surface.configure(&self.renderer.device, config);
        }
    }

    #[cfg(target_os = "android")]
    pub fn external_surface_size(&self) -> (u32, u32) {
        self.external_surface
            .as_ref()
            .map(|(_, config)| (config.width, config.height))
            .unwrap_or((0, 0))
    }

    #[cfg(target_os = "android")]
    pub fn detach_external_surface(&mut self) {
        self.external_surface = None;
    }

    #[cfg(target_os = "android")]
    pub fn render_external_surface(&mut self, scene: &Scene) -> bool {
        let Some((surface, config)) = self.external_surface.as_ref() else {
            return false;
        };
        if config.width == 0 || config.height == 0 {
            return false;
        }
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                drop(frame);
                surface.configure(&self.renderer.device, config);
                return false;
            }
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.detach_external_surface();
                return false;
            }
            other => {
                log::debug!("external surface unavailable: {other:?}");
                return false;
            }
        };
        let (width, height) = (frame.texture.width(), frame.texture.height());
        if (width, height) != (config.width, config.height) {
            drop(frame);
            self.resize_external_surface(width, height);
            return false;
        }
        self.renderer.resize(width, height);
        if let Err(error) = self.renderer.begin_frame() {
            log::warn!("begin external frame: {error:#}");
            return false;
        }
        let retain = std::mem::take(&mut self.renderer.scene_generation_set);
        let presented = self.present_frame(frame, scene);
        self.renderer.scene_generation_set = retain;
        presented
    }

    /// Create a fresh surface for `window` on the retained instance and
    /// configure it. Recovers from `CurrentSurfaceTexture::Lost`, where
    /// reconfiguring the old surface object cannot help.
    pub fn recreate_surface(&mut self, window: &Arc<winit::window::Window>) -> anyhow::Result<()> {
        self.window = Some(window.clone());
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            self.surface = None;
            self.pending_reconfigure = false;
            self.renderer.resize(0, 0);
            anyhow::bail!("window has zero size; surface recreation deferred");
        }
        let Some(instance) = self.instance.as_ref() else {
            anyhow::bail!("no wgpu instance retained; cannot recreate surface")
        };
        let Some(config) = self.surface_config.as_mut() else {
            anyhow::bail!("no surface config retained; cannot recreate surface")
        };
        let (width, height) = clamp_output_size(
            size.width,
            size.height,
            self.renderer.device.limits().max_texture_dimension_2d,
        );
        config.width = width;
        config.height = height;
        let surface = instance.create_surface(window.clone())?;
        surface.configure(&self.renderer.device, config);
        self.surface = Some(surface);
        self.pending_reconfigure = false;
        self.renderer.resize(width, height);
        Ok(())
    }
}

#[cfg(feature = "winit-surface")]
impl RenderBackend for WgpuSurfaceBackend {
    fn configure_surface(&mut self, width: u32, height: u32) -> (u32, u32) {
        if width == 0 || height == 0 {
            self.renderer.resize(0, 0);
            self.pending_reconfigure = true;
            return (0, 0);
        }
        let (width, height) = clamp_output_size(
            width,
            height,
            self.renderer.device.limits().max_texture_dimension_2d,
        );
        if self.renderer.output_width == width
            && self.renderer.output_height == height
            && self
                .surface_config
                .as_ref()
                .is_none_or(|c| (c.width, c.height) == (width, height))
        {
            if let Some(ref mut config) = self.surface_config {
                config.width = width;
                config.height = height;
            }
            return (width, height);
        }
        if let Some(ref mut config) = self.surface_config {
            config.width = width;
            config.height = height;
        }
        self.renderer.resize(width, height);
        if let (Some(surface), Some(config)) = (self.surface.as_ref(), self.surface_config.as_ref())
        {
            surface.configure(&self.renderer.device, config);
        }
        (width, height)
    }

    fn frame(&mut self, scene: &Scene, _glyph_cfg: GlyphRasterConfig) -> bool {
        #[cfg(target_os = "android")]
        if let Some(config) = self.surface_config.as_ref() {
            self.renderer.resize(config.width, config.height);
        }
        if self.pending_reconfigure {
            if let (Some(surface), Some(config)) =
                (self.surface.as_ref(), self.surface_config.as_ref())
            {
                surface.configure(&self.renderer.device, config);
            }
            self.pending_reconfigure = false;
        }

        if self.renderer.output_width == 0 || self.renderer.output_height == 0 {
            request_frame();
            return false;
        }
        if let Err(error) = self.renderer.begin_frame() {
            log::warn!("begin renderer frame: {error:#}");
            request_frame();
            return false;
        }

        let Some(surface) = self.surface.as_ref() else {
            self.renderer.end_frame();
            request_frame();
            return false;
        };
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) => f,
            wgpu::CurrentSurfaceTexture::Suboptimal(f) => {
                self.pending_reconfigure = true;
                f
            }
            other @ (wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost) => {
                self.surface = None;
                let result = self
                    .window
                    .clone()
                    .ok_or_else(|| anyhow::anyhow!("no window retained for surface recreation"))
                    .and_then(|window| self.recreate_surface(&window));
                if let Err(error) = result {
                    log::warn!("surface {other:?}; recreation deferred: {error:#}");
                }
                self.renderer.end_frame();
                request_frame();
                return false;
            }
            other => {
                match other {
                    wgpu::CurrentSurfaceTexture::Validation => {
                        log::warn!("surface {other:?}; reconfiguring next frame");
                        self.pending_reconfigure = true;
                    }
                    wgpu::CurrentSurfaceTexture::Timeout
                    | wgpu::CurrentSurfaceTexture::Occluded => {
                        log::debug!("surface {other:?}; retrying next frame");
                    }
                    _ => {}
                }
                self.renderer.end_frame();
                request_frame();
                return false;
            }
        };

        // The swapchain extent and the renderer's size are updated from
        // separate events, so they can disagree for a frame mid-resize (most
        // visibly when dragging a window into a portrait shape). With MSAA on,
        // a color attachment whose extent differs from its resolve target
        // fails wgpu validation, which drops the whole pass *including its
        // clear*, so the just-reconfigured swapchain keeps undefined contents
        // and presents as green/black streaks. Adopt the swapchain's size and
        // retry next frame instead of rendering an invalid pass.
        let (swap_w, swap_h) = (frame.texture.width(), frame.texture.height());
        if swap_w != self.renderer.output_width || swap_h != self.renderer.output_height {
            log::debug!(
                "swapchain {swap_w}x{swap_h} != renderer {}x{}; resyncing",
                self.renderer.output_width,
                self.renderer.output_height
            );
            drop(frame);
            if let Some(config) = self.surface_config.as_mut() {
                config.width = swap_w;
                config.height = swap_h;
            }
            self.renderer.resize(swap_w, swap_h);
            self.pending_reconfigure = true;
            self.renderer.end_frame();
            request_frame();
            return false;
        }

        self.present_frame(frame, scene)
    }
}

#[cfg(feature = "winit-surface")]
impl WgpuSurfaceBackend {
    fn present_frame(&mut self, frame: wgpu::SurfaceTexture, scene: &Scene) -> bool {
        let swap_view = if let Some(view_format) = self
            .surface_config
            .as_ref()
            .and_then(|c| c.view_formats.iter().find(|f| f.has_srgb_suffix()).copied())
        {
            frame.texture.create_view(&wgpu::TextureViewDescriptor {
                format: Some(view_format),
                ..Default::default()
            })
        } else {
            frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let mut encoder =
            self.renderer
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("frame encoder"),
                });

        let present_start = web_time::Instant::now();
        self.renderer.render_scene_to_encoder_with_texture(
            scene,
            &mut encoder,
            &swap_view,
            Some(&frame.texture),
            None,
        );

        //NOTE: The WebGL HAL present path (fullscreen triangle / blit) does not
        // restore gl.colorMask. Hence this is needed to prevent frames from going transparent.
        if self.is_gl {
            let _reset = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("webgl color_mask reset before present"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swap_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
        }

        self.renderer
            .queue
            .submit(std::iter::once(encoder.finish()));
        if let Err(e) = catch_unwind(AssertUnwindSafe(|| self.renderer.queue.present(frame))) {
            log::warn!("queue.present panicked: {:?}", e);
            self.renderer.end_frame();
            request_frame();
            return false;
        }
        self.renderer.last_render_stats.present_ms =
            (web_time::Instant::now() - present_start).as_secs_f32() * 1000.0;
        self.renderer.end_frame();
        true
    }
}

impl WgpuSceneRenderer {
    /// Open a translator-owned flatten layer for a perspective `PushTransform`.
    ///
    /// True perspective cannot ride the affine instance fast path, so the
    /// subtree renders flat into an offscreen layer and is composited back
    /// projectively on the matching pop (CSS-style flattening). The layer
    /// rect is the currently visible scissor in this target: content outside
    /// it is invisible in the parent, so clipping it in the layer changes
    /// nothing. Children keep the node's affine part on the stack (so
    /// `combine` stays affine-only) plus a layer-local shift, exactly like
    /// producer-owned blur layers - which is exact under rigid ancestors
    /// (translations commute) and the documented layer contract otherwise.
    #[allow(clippy::too_many_arguments)]
    fn replay_active_clips(
        &mut self,
        clips: &[ActiveClip],
        parent_transform: &Transform,
        origin: (f32, f32),
        target_size: (f32, f32),
        pass: &mut Pass,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Vec<ActiveClip> {
        let mut current = repose_core::Rect {
            x: 0.0,
            y: 0.0,
            w: target_size.0,
            h: target_size.1,
        };
        let mut replayed = Vec::with_capacity(clips.len());
        for (index, clip) in clips.iter().enumerate() {
            let has_inverse = clips[..index].iter().any(ActiveClip::difference);
            let mut blocked = clip.blocked();
            if has_inverse && !blocked {
                log::error!(
                    "unsupported clip nesting: a Difference clip cannot contain another clip"
                );
                blocked = true;
            }
            let difference = clip.difference();
            let mut command = None;
            match clip {
                ActiveClip::Rect {
                    off: _,
                    cnt: _,
                    rect,
                    radii,
                    ..
                } => {
                    let local_rect = parent_rect_to_layer_rect(*rect, parent_transform, origin)
                        .unwrap_or(repose_core::Rect {
                            x: 0.0,
                            y: 0.0,
                            w: 0.0,
                            h: 0.0,
                        });
                    let local_radii =
                        parent_radii_to_layer_radii(*radii, parent_transform).unwrap_or([0.0; 4]);
                    let next = if difference {
                        current
                    } else {
                        intersect(current, local_rect)
                    };
                    let scissor = rect_to_scissor(
                        next,
                        target_size.0.max(1.0) as u32,
                        target_size.1.max(1.0) as u32,
                    );
                    let has_area = local_rect.x.is_finite()
                        && local_rect.y.is_finite()
                        && local_rect.w.is_finite()
                        && local_rect.h.is_finite()
                        && local_rect.w > 0.0
                        && local_rect.h > 0.0;
                    if blocked || !has_area || (!difference && scissor.2 == 0) {
                        blocked = blocked || !difference;
                    } else {
                        let ndc = rect_to_ndc(local_rect, target_size.0, target_size.1);
                        let instance = ClipInstance {
                            xywh: [ndc[0] + ndc[2] * 0.5, ndc[1] + ndc[3] * 0.5, ndc[2], ndc[3]],
                            radii: local_radii,
                            fwd_mat: [1.0, 0.0, 0.0, 1.0],
                        };
                        let bytes = bytemuck::bytes_of(&instance);
                        if self
                            .clip_ring
                            .grow_to_fit(
                                &self.device,
                                encoder,
                                u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                            )
                            .is_ok()
                            && let Ok(new_off) = self.clip_ring.alloc_write(&self.queue, bytes)
                        {
                            command = Some(Cmd::ClipPush {
                                off: new_off,
                                cnt: 1,
                                scissor,
                                difference,
                                applied: true,
                            });
                            replayed.push(ActiveClip::Rect {
                                off: new_off,
                                cnt: 1,
                                rect: local_rect,
                                radii: local_radii,
                                scissor,
                                difference,
                                applied: true,
                                blocked: false,
                            });
                        } else {
                            blocked = blocked || !difference;
                        }
                    }
                    current = next;
                }
                ActiveClip::Vector {
                    mesh,
                    source,
                    affine,
                    ..
                } => {
                    let local_affine =
                        parent_affine_to_layer_affine(*affine, parent_transform, origin)
                            .unwrap_or([0.0; 6]);
                    let aabb = mesh_aabb(source, local_affine);
                    let next = if difference {
                        current
                    } else {
                        intersect(current, aabb)
                    };
                    let scissor = rect_to_scissor(
                        next,
                        target_size.0.max(1.0) as u32,
                        target_size.1.max(1.0) as u32,
                    );
                    let has_area = aabb.x.is_finite()
                        && aabb.y.is_finite()
                        && aabb.w.is_finite()
                        && aabb.h.is_finite()
                        && aabb.w > 0.0
                        && aabb.h > 0.0
                        && mesh
                            .as_ref()
                            .is_some_and(|mesh| mesh.vertex_count > 0 && mesh.index_count > 0);
                    if blocked || !has_area || (!difference && scissor.2 == 0) {
                        blocked = blocked || !difference;
                    } else if let Some(mesh_gpu) = mesh.clone()
                        && let Some(uoff) = self.alloc_mesh_uniform(mesh_uniform_from_paint(
                            &repose_core::PaintDesc::Solid,
                        ))
                        && let Some((ioff, icnt)) = self.alloc_mesh_instances(&[local_affine])
                    {
                        command = Some(Cmd::VectorClipPush {
                            mesh: mesh_gpu.clone(),
                            uoff,
                            ioff,
                            icnt,
                            scissor,
                            difference,
                            applied: true,
                        });
                        replayed.push(ActiveClip::Vector {
                            mesh: Some(mesh_gpu),
                            source: source.clone(),
                            uoff,
                            ioff,
                            icnt,
                            affine: local_affine,
                            scissor,
                            difference,
                            applied: true,
                            blocked: false,
                        });
                    } else {
                        blocked = blocked || !difference;
                    }
                    current = next;
                }
            }
            if blocked {
                current = repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 0.0,
                };
            }
            if command.is_none() {
                replayed.push(match clip {
                    ActiveClip::Rect {
                        rect,
                        radii,
                        scissor,
                        difference,
                        ..
                    } => ActiveClip::Rect {
                        off: 0,
                        cnt: 0,
                        rect: *rect,
                        radii: *radii,
                        scissor: *scissor,
                        difference: *difference,
                        applied: false,
                        blocked,
                    },
                    ActiveClip::Vector {
                        mesh,
                        source,
                        affine,
                        scissor,
                        difference,
                        ..
                    } => ActiveClip::Vector {
                        mesh: mesh.clone(),
                        source: source.clone(),
                        uoff: 0,
                        ioff: 0,
                        icnt: 0,
                        affine: parent_affine_to_layer_affine(*affine, parent_transform, origin)
                            .unwrap_or([0.0; 6]),
                        scissor: *scissor,
                        difference: *difference,
                        applied: false,
                        blocked,
                    },
                });
            }
            if let Some(command) = command {
                pass.cmds.push(command);
            }
            pass.active_scissor = if blocked {
                None
            } else {
                let scissor = rect_to_scissor(
                    current,
                    target_size.0.max(1.0) as u32,
                    target_size.1.max(1.0) as u32,
                );
                (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
            };
        }
        replayed
    }

    #[allow(clippy::too_many_arguments)]
    fn push_perspective_layer(
        &mut self,
        node: Transform,
        top: Transform,
        transform_stack: &mut Vec<Transform>,
        scissor_stack: &mut Vec<repose_core::Rect>,
        root_clip_rect: &mut repose_core::Rect,
        current_target_size: &mut (f32, f32),
        current_pass: &mut Pass,
        active_clips: &mut Vec<ActiveClip>,
        passes: &mut Vec<Pass>,
        target_stack: &mut Vec<PassTarget>,
        flatten_stack: &mut Vec<FlattenRecord>,
        id_head: &mut u32,
        pass_id_head: &mut u64,
        ids_used: &mut Vec<u32>,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        // Full projective map: affine ancestors over the node's map.
        // Ancestors are affine by construction (perspective always flattens
        // at push, and only stripped affines reach the stack).
        let map =
            Transform::compose_projective(&top.projective_matrix(), &node.projective_matrix());
        let scr = scissor_stack.last().copied().unwrap_or(*root_clip_rect);
        let max_dimension = self.device.limits().max_texture_dimension_2d as f32;
        if !scr.w.is_finite()
            || !scr.h.is_finite()
            || scr.w < 1.0
            || scr.h < 1.0
            || scr.w > max_dimension
            || scr.h > max_dimension
        {
            // The scene still emits a matching PopTransform: keep the stack
            // balanced by pushing the map it will pop.
            transform_stack.push(Transform::from_projective_rows(
                [map[0], map[1], map[2]],
                [map[3], map[4], map[5]],
                [map[6], map[7], map[8]],
            ));
            return;
        }
        let w = scr.w.ceil();
        let h = scr.h.ceil();
        let layer_rect = repose_core::Rect {
            x: scr.x,
            y: scr.y,
            w,
            h,
        };
        if ids_used.len() >= MAX_TRANSIENT_GRAPHICS_LAYERS {
            transform_stack.push(Transform::from_projective_rows(
                [map[0], map[1], map[2]],
                [map[3], map[4], map[5]],
                [map[6], map[7], map[8]],
            ));
            return;
        }
        let layer_id = *id_head;
        *id_head = id_head.wrapping_add(1);
        ids_used.push(layer_id);

        let stack_len = transform_stack.len();
        // Children render with the ancestors' map only: the node's own
        // affine part lives in `map` and applies once, at composite time.
        // (Pushing the stripped affine here too would foreshorten twice.)
        transform_stack.push(top);
        transform_stack.push(Transform::translate(-layer_rect.x, -layer_rect.y));

        let saved_scissor_stack = std::mem::replace(
            scissor_stack,
            vec![repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            }],
        );
        let saved_root = std::mem::replace(
            root_clip_rect,
            repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w,
                h,
            },
        );
        let saved_size = std::mem::replace(current_target_size, (w, h));
        let prev_target = current_pass.target;
        let saved_active_scissor = current_pass.active_scissor;
        let saved_clips = std::mem::take(active_clips);
        let layer_pass_id = *pass_id_head;
        *pass_id_head += 1;
        let mut layer_pass = Pass {
            id: layer_pass_id,
            target: PassTarget::Layer(layer_id),
            initial_scissor: (0, 0, w as u32, h as u32),
            active_scissor: Some((0, 0, w as u32, h as u32)),
            clear_color: Some([0.0, 0.0, 0.0, 0.0]),
            cmds: Vec::new(),
        };
        let layer_clips = self.replay_active_clips(
            &saved_clips,
            &top,
            (layer_rect.x, layer_rect.y),
            (w, h),
            &mut layer_pass,
            encoder,
        );
        *active_clips = layer_clips;
        let saved = std::mem::replace(current_pass, layer_pass);
        passes.push(saved);
        target_stack.push(prev_target);
        self.get_or_create_layer(layer_id, w as u32, h as u32, layer_rect, true);
        *current_target_size = (w, h);
        flatten_stack.push(FlattenRecord {
            stack_len,
            layer_id,
            map,
            layer_rect,
            saved_scissor_stack,
            saved_root,
            saved_size,
            saved_active_scissor,
            saved_clips,
        });
    }

    /// Close a flatten layer: restore the parent target and composite the
    /// layer texture through the recorded projective map.
    #[allow(clippy::too_many_arguments)]
    fn pop_perspective_layer(
        &mut self,
        rec: FlattenRecord,
        scissor_stack: &mut Vec<repose_core::Rect>,
        root_clip_rect: &mut repose_core::Rect,
        current_target_size: &mut (f32, f32),
        current_pass: &mut Pass,
        active_clips: &mut Vec<ActiveClip>,
        passes: &mut Vec<Pass>,
        target_stack: &mut Vec<PassTarget>,
        pass_id_head: &mut u64,
        encoder: &mut wgpu::CommandEncoder,
    ) {
        *scissor_stack = rec.saved_scissor_stack;
        *root_clip_rect = rec.saved_root;
        *current_target_size = rec.saved_size;
        *active_clips = rec.saved_clips;
        let resumed_pass_id = *pass_id_head;
        *pass_id_head += 1;
        let saved = std::mem::replace(
            current_pass,
            Pass {
                id: resumed_pass_id,
                target: target_stack.pop().unwrap_or(PassTarget::Surface),
                initial_scissor: rec.saved_active_scissor.unwrap_or((0, 0, 1, 1)),
                active_scissor: rec.saved_active_scissor,
                clear_color: None,
                cmds: Vec::new(),
            },
        );
        passes.push(saved);

        let Some(layer) = self.layer_pool.get(&rec.layer_id) else {
            return;
        };
        let uv_u1 = layer.rect_px.2 / layer.width.max(1) as f32;
        let uv_v1 = layer.rect_px.3 / layer.height.max(1) as f32;
        let (tw, th) = rec.saved_size;
        let Some(inst) = make_projective_instance(
            &rec.map,
            rec.layer_rect,
            tw,
            th,
            [0.0, 0.0, uv_u1, uv_v1],
            1.0,
            [1.0, 1.0, 1.0],
        ) else {
            // Entire subtree behind the viewer: nothing to composite (the
            // layer pass still ran, but its output is correctly discarded).
            return;
        };
        debug_assert_eq!(std::mem::size_of::<ProjectiveInstance>(), 80);
        if self
            .projective_ring
            .grow_to_fit(
                &self.device,
                encoder,
                std::mem::size_of::<ProjectiveInstance>() as u64,
            )
            .is_err()
        {
            return;
        }
        let bytes = bytemuck::bytes_of(&inst);
        let Ok(off) = self.projective_ring.alloc_write(&self.queue, bytes) else {
            return;
        };
        current_pass.cmds.push(Cmd::CompositeProjective {
            off,
            cnt: 1,
            layer_id: rec.layer_id,
            blend: BlendMode::Alpha,
        });
    }

    fn mesh_cache_key(mesh: &Arc<repose_core::VectorMeshData>) -> MeshCacheKey {
        MeshCacheKey {
            source: Arc::as_ptr(mesh) as usize,
            index: 0,
            kind: 1,
            vertex_len: mesh.vertices.len(),
            index_len: mesh.indices.len(),
        }
    }

    fn overlay_mesh_cache_key(
        meshes: &Arc<[repose_core::VectorMeshData]>,
        index: usize,
    ) -> MeshCacheKey {
        let mesh = &meshes[index];
        MeshCacheKey {
            source: meshes.as_ptr() as usize,
            index,
            kind: 2,
            vertex_len: mesh.vertices.len(),
            index_len: mesh.indices.len(),
        }
    }

    fn mesh_owner_matches(owner: &MeshOwner, other: &MeshOwner) -> bool {
        match (owner, other) {
            (MeshOwner::Object(a), MeshOwner::Object(b)) => Arc::ptr_eq(a, b),
            (MeshOwner::Overlay(a), MeshOwner::Overlay(b)) => Arc::ptr_eq(a, b),
            (MeshOwner::Shape(a, ap, aw, ac), MeshOwner::Shape(b, bp, bw, bc)) => {
                ap == bp && aw == bw && ac == bc && Arc::ptr_eq(a, b)
            }
            _ => false,
        }
    }

    fn evict_mesh_cache(&mut self) -> bool {
        let victim = self
            .mesh_cache
            .iter()
            .filter(|(_, entry)| entry.last_used_frame != self.frame_index)
            .min_by_key(|(_, entry)| entry.last_touch_frame)
            .map(|(key, _)| *key);
        let Some(victim) = victim else {
            return false;
        };
        let Some(entry) = self.mesh_cache.remove(&victim) else {
            return false;
        };
        self.mesh_cache_bytes_total = self.mesh_cache_bytes_total.saturating_sub(entry.gpu.bytes);
        true
    }

    fn reserve_mesh_cache(&mut self, bytes: u64) -> bool {
        while self.mesh_cache.len() >= MAX_MESH_CACHE_ENTRIES
            || self.mesh_cache_bytes_total.saturating_add(bytes) > MAX_MESH_CACHE_BYTES
        {
            if !self.evict_mesh_cache() {
                return false;
            }
        }
        true
    }

    fn reserve_mesh_gpu_budget(&mut self, bytes: u64) -> bool {
        while self.gpu_bytes_total().saturating_add(bytes) > self.gpu_budget_bytes {
            if !self.evict_mesh_cache() {
                return false;
            }
        }
        true
    }

    fn upload_mesh_geometry_with_owner(
        &mut self,
        mesh: &repose_core::VectorMeshData,
        key: MeshCacheKey,
        owner: MeshOwner,
    ) -> Option<MeshGpu> {
        let touch = self.next_cache_touch();
        let cached = self
            .mesh_cache
            .get(&key)
            .filter(|entry| Self::mesh_owner_matches(&entry.owner, &owner))
            .map(|entry| entry.gpu.clone());
        if let Some(gpu) = cached {
            if let Some(entry) = self.mesh_cache.get_mut(&key) {
                entry.last_used_frame = self.frame_index;
                entry.last_touch_frame = touch;
            }
            return Some(gpu);
        }
        if let Some(entry) = self.mesh_cache.remove(&key) {
            self.mesh_cache_bytes_total =
                self.mesh_cache_bytes_total.saturating_sub(entry.gpu.bytes);
        }
        if mesh.vertices.is_empty() || mesh.indices.is_empty() {
            log::warn!("vector mesh has no geometry");
            return None;
        }
        if !mesh.indices.len().is_multiple_of(3) {
            log::warn!("vector mesh index count is not a triangle list");
            return None;
        }
        let vertex_count = u32::try_from(mesh.vertices.len()).ok()?;
        let index_count = u32::try_from(mesh.indices.len()).ok()?;
        if mesh.indices.iter().any(|&index| index >= vertex_count) {
            log::warn!("vector mesh index is outside its vertex buffer");
            return None;
        }
        if mesh.vertices.iter().any(|vertex| {
            vertex.pos.iter().any(|value| !value.is_finite())
                || vertex.color.iter().any(|value| !value.is_finite())
                || vertex.uv.iter().any(|value| !value.is_finite())
        }) {
            log::warn!("vector mesh contains non-finite vertex data");
            return None;
        }
        let verts: Vec<MeshVertex> = mesh
            .vertices
            .iter()
            .map(|v| MeshVertex {
                pos: v.pos,
                color: v.color,
                uv: v.uv,
            })
            .collect();
        let vbytes = bytemuck::cast_slice(&verts);
        let ibytes = bytemuck::cast_slice(&mesh.indices[..]);
        let bytes = u64::try_from(vbytes.len())
            .ok()?
            .checked_add(u64::try_from(ibytes.len()).ok()?)?;
        let max_buffer_size = self.device.limits().max_buffer_size;
        if vbytes.len() as u64 > max_buffer_size || ibytes.len() as u64 > max_buffer_size {
            return None;
        }
        let cacheable = bytes <= MAX_MESH_CACHE_BYTES
            && self.reserve_mesh_cache(bytes)
            && self.reserve_mesh_gpu_budget(bytes);
        let vertices = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vector mesh vertices"),
            size: vbytes.len().max(4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let indices = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("vector mesh indices"),
            size: ibytes.len().max(4) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&vertices, 0, vbytes);
        self.queue.write_buffer(&indices, 0, ibytes);
        let gpu = MeshGpu {
            vertices,
            indices,
            vertex_count,
            index_count,
            bytes,
        };
        if cacheable {
            let touch = self.next_cache_touch();
            self.mesh_cache.insert(
                key,
                MeshCacheEntry {
                    owner,
                    gpu: gpu.clone(),
                    last_used_frame: self.frame_index,
                    last_touch_frame: touch,
                },
            );
            self.mesh_cache_bytes_total = self.mesh_cache_bytes_total.saturating_add(bytes);
        }
        Some(gpu)
    }

    fn upload_mesh_geometry(&mut self, mesh: &Arc<repose_core::VectorMeshData>) -> Option<MeshGpu> {
        self.upload_mesh_geometry_with_owner(
            mesh,
            Self::mesh_cache_key(mesh),
            MeshOwner::Object(mesh.clone()),
        )
    }

    /// Tessellated geometry for a `ShapePath` fill or stroke, cached by the
    /// path's identity and stroke width so a static shape is not re-tessellated
    /// every frame.
    fn upload_shape_mesh(
        &mut self,
        path: &Arc<ShapePath>,
        ppp: f32,
        stroke: Option<Px>,
        cap: StrokeCap,
    ) -> Option<MeshGpu> {
        let width_bits = stroke.map(|w| w.0.to_bits());
        let ppp_bits = ppp.to_bits();
        let cap_bits = match cap {
            StrokeCap::Butt => 0u8,
            StrokeCap::Round => 1,
            StrokeCap::Square => 2,
        };
        let source = Arc::as_ptr(path) as usize;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        ppp_bits.hash(&mut hasher);
        width_bits.hash(&mut hasher);
        cap_bits.hash(&mut hasher);
        let index = hasher.finish() as usize;
        let kind = if stroke.is_some() { 4 } else { 3 };
        let owner = MeshOwner::Shape(path.clone(), ppp_bits, width_bits, cap_bits);
        if let Some((key, cached)) = self
            .mesh_cache
            .iter()
            .find(|(key, entry)| {
                key.source == source
                    && key.index == index
                    && key.kind == kind
                    && Self::mesh_owner_matches(&entry.owner, &owner)
            })
            .map(|(key, entry)| (*key, entry.gpu.clone()))
        {
            let touch = self.next_cache_touch();
            if let Some(entry) = self.mesh_cache.get_mut(&key) {
                entry.last_used_frame = self.frame_index;
                entry.last_touch_frame = touch;
            }
            return Some(cached);
        }
        let mesh = Arc::new(tessellate_shape_path(path, ppp, stroke, cap)?);
        let key = MeshCacheKey {
            source,
            index,
            kind,
            vertex_len: mesh.vertices.len(),
            index_len: mesh.indices.len(),
        };
        self.upload_mesh_geometry_with_owner(&mesh, key, owner)
    }

    fn upload_overlay_mesh(
        &mut self,
        meshes: &Arc<[repose_core::VectorMeshData]>,
        index: usize,
    ) -> Option<MeshGpu> {
        self.upload_mesh_geometry_with_owner(
            &meshes[index],
            Self::overlay_mesh_cache_key(meshes, index),
            MeshOwner::Overlay(meshes.clone()),
        )
    }

    fn alloc_mesh_uniform(&mut self, u: MeshUniform) -> Option<u64> {
        let size = std::mem::size_of::<MeshUniform>() as u64;
        let next = self
            .mesh_uniform_head
            .checked_add(self.mesh_uniform_alignment)?;
        if next > self.mesh_uniform_cap || next > u64::from(u32::MAX) {
            log::warn!("mesh uniform buffer exhausted; remaining meshes skipped");
            return None;
        }
        let slot = self.mesh_uniform_head;
        if slot.checked_add(size)? > self.mesh_uniform_cap {
            return None;
        }
        self.queue
            .write_buffer(&self.mesh_uniform_buf, slot, bytemuck::bytes_of(&u));
        self.mesh_uniform_head = next;
        Some(slot)
    }

    /// Write `affines` as one contiguous instance run. Returns the byte offset
    /// and record count for a `Cmd::VectorMesh`. Every placement in the run
    /// shares one paint uniform, which is the whole point: N copies of a rig
    /// frame cost one uniform slot and one draw.
    fn alloc_mesh_instances(&mut self, affines: &[[f32; 6]]) -> Option<(u64, u32)> {
        let count = u32::try_from(affines.len()).ok()?;
        if count == 0 {
            return None;
        }
        let stride = std::mem::size_of::<MeshInstance>() as u64;
        let bytes = u64::from(count) * stride;
        let slot = self.mesh_instance_head;
        let next = slot.checked_add(bytes)?;
        if next > self.mesh_instance_cap {
            log::warn!("mesh instance buffer exhausted; remaining meshes skipped");
            return None;
        }
        let mut staging = Vec::with_capacity(affines.len());
        for affine in affines {
            staging.push(MeshInstance::new(*affine));
        }
        self.queue.write_buffer(
            &self.mesh_instance_buf,
            slot,
            bytemuck::cast_slice(&staging),
        );
        self.mesh_instance_head = next;
        Some((slot, count))
    }

    /// Shared isolation + backdrop composite for a source that needs the
    /// backdrop: snapshot the parent's region, render the source alone into a
    /// translator-owned graphics layer via `emit_source`, then composite that
    /// layer over the snapshot with the backdrop-blend shader. Works for
    /// surface parents and layer parents alike: the snapshot copy, isolation
    /// layer, and composite quad are all expressed in the parent target's
    /// pixel space. Callers must invoke this while the current pass targets
    /// the recorded parent: the translator never splits passes between here
    /// and the appended composite (only `BeginLayer`/perspective push new
    /// passes, and neither can intervene mid-call). The executor re-checks
    /// this (`BlendLayer.parent`) and skips a misplaced composite rather than
    /// drawing over the wrong target.
    ///
    /// `bounds` is the source's AABB in parent-target pixels; `emit_source`
    /// receives the isolation pass, the source-shifted transform, and the
    /// layer size in pixels.
    #[allow(clippy::too_many_arguments)]
    fn emit_isolated_blend_source(
        &mut self,
        bounds: repose_core::Rect,
        blend: repose_core::BlendMode,
        color: [f32; 4],
        color_filter: ColorFilter,
        current_transform: &repose_core::Transform,
        current_pass: &mut Pass,
        active_clips: &[ActiveClip],
        passes: &mut Vec<Pass>,
        id_head: &mut u32,
        pass_id_head: &mut u64,
        ids_used: &mut Vec<u32>,
        scissor: (u32, u32, u32, u32),
        encoder: &mut wgpu::CommandEncoder,
        fb_w: f32,
        fb_h: f32,
        emit_source: impl FnOnce(
            &mut Self,
            &mut Pass,
            &repose_core::Transform,
            f32,
            f32,
            &mut wgpu::CommandEncoder,
        ),
    ) -> Option<Cmd> {
        if scissor.2 == 0 || scissor.3 == 0 || active_clips.iter().any(ActiveClip::blocked) {
            return None;
        }
        let parent_target = current_pass.target;
        let (parent_w, parent_h) = match parent_target {
            PassTarget::Surface => (fb_w, fb_h),
            PassTarget::Layer(id) => match self.layer_pool.get(&id) {
                Some(layer) => (layer.width as f32, layer.height as f32),
                None => return None,
            },
        };
        let local_rect = intersect(
            bounds,
            repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w: parent_w,
                h: parent_h,
            },
        );
        if !local_rect.x.is_finite()
            || !local_rect.y.is_finite()
            || !local_rect.w.is_finite()
            || !local_rect.h.is_finite()
            || local_rect.w <= 0.0
            || local_rect.h <= 0.0
            || local_rect.w > self.device.limits().max_texture_dimension_2d as f32
            || local_rect.h > self.device.limits().max_texture_dimension_2d as f32
        {
            return None;
        }
        let layer_rect = repose_core::Rect {
            x: local_rect.x.floor(),
            y: local_rect.y.floor(),
            w: (local_rect.x + local_rect.w).ceil() - local_rect.x.floor(),
            h: (local_rect.y + local_rect.h).ceil() - local_rect.y.floor(),
        };
        let w = layer_rect.w;
        let h = layer_rect.h;
        let local_rect = layer_rect;
        if ids_used.len() >= MAX_TRANSIENT_GRAPHICS_LAYERS {
            return None;
        }
        let layer_id = *id_head;
        *id_head = id_head.wrapping_add(1);
        ids_used.push(layer_id);

        // Snapshot the parent target region before compositing: the blend
        // shader samples it as the backdrop. The copy runs at execution
        // time, after all earlier passes have rendered.
        let snapshot_format = match parent_target {
            PassTarget::Surface if self.working_space => wgpu::TextureFormat::Rgba16Float,
            PassTarget::Surface => self.output_format,
            PassTarget::Layer(_) => self.layer_target_format(),
        };
        if !self.alloc_blend_snapshot(layer_id, w as u32, h as u32, snapshot_format) {
            log::warn!("blend snapshot budget exhausted; blend skipped");
            return None;
        }
        let source_pass_id = *pass_id_head;
        *pass_id_head += 1;
        let resumed_pass_id = *pass_id_head;
        *pass_id_head += 1;
        self.blend_copies.push(BlendCopy {
            pass_id: resumed_pass_id,
            blend_id: layer_id,
            target: parent_target,
            region: layer_rect,
        });

        // Render the mesh alone into the layer (layer-local shift so the
        // layer owns exactly the mesh bbox), then resume the parent pass.
        // The composite runs in the resumed parent pass.
        let mut layer_pass = Pass {
            id: source_pass_id,
            target: PassTarget::Layer(layer_id),
            initial_scissor: (0, 0, w as u32, h as u32),
            active_scissor: Some((0, 0, w as u32, h as u32)),
            clear_color: Some([0.0, 0.0, 0.0, 0.0]),
            cmds: Vec::new(),
        };
        self.replay_active_clips(
            active_clips,
            current_transform,
            (local_rect.x, local_rect.y),
            (w, h),
            &mut layer_pass,
            encoder,
        );
        self.get_or_create_layer(layer_id, w as u32, h as u32, layer_rect, true);
        let shift = repose_core::Transform::translate(-local_rect.x, -local_rect.y);
        let local = current_transform.combine(&shift);
        emit_source(self, &mut layer_pass, &local, w, h, encoder);
        let saved = std::mem::replace(
            current_pass,
            Pass {
                id: resumed_pass_id,
                target: parent_target,
                initial_scissor: scissor,
                active_scissor: Some(scissor),
                clear_color: None,
                cmds: Vec::new(),
            },
        );
        passes.push(layer_pass);
        passes.push(saved);

        // Composite quad over the mesh bbox in the parent target's pixel
        // space. The executor maps this NDC against `parent`, so layer
        // parents at any origin work.
        let ndc = {
            let cx = local_rect.x + local_rect.w * 0.5;
            let cy = local_rect.y + local_rect.h * 0.5;
            let ndc_cx = (cx / parent_w) * 2.0 - 1.0;
            let ndc_cy = 1.0 - (cy / parent_h) * 2.0;
            let ndc_w = (local_rect.w / parent_w) * 2.0;
            let ndc_h = (local_rect.h / parent_h) * 2.0;
            [ndc_cx, ndc_cy, ndc_w, ndc_h]
        };
        let (filter_color, filter_mode) = color_filter_fields(color_filter);
        let inst = BlendInstance {
            xywh: ndc,
            uv: [0.0, 0.0, 1.0, 1.0],
            color,
            fwd_mat: [1.0, 0.0, 0.0, 1.0],
            filter_color,
            mode: blend.shader_mode(),
            filter_mode,
        };
        if self
            .blend_ring
            .grow_to_fit(
                &self.device,
                encoder,
                std::mem::size_of::<BlendInstance>() as u64,
            )
            .is_err()
        {
            return None;
        }
        let bytes = bytemuck::bytes_of(&inst);
        let Ok(off) = self.blend_ring.alloc_write(&self.queue, bytes) else {
            return None;
        };
        Some(Cmd::BlendLayer {
            off,
            cnt: 1,
            src_layer: layer_id,
            dst_layer: Some(layer_id),
            parent: parent_target,
            scissor,
        })
    }

    /// [`Self::emit_isolated_blend_source`] for a `VectorMesh`: the isolation
    /// layer owns exactly the mesh bbox, shifted so the mesh lands at its
    /// world position inside the layer.
    #[allow(clippy::too_many_arguments)]
    fn emit_isolated_blend(
        &mut self,
        mesh: std::sync::Arc<repose_core::VectorMeshData>,
        transform: [f32; 6],
        paint: repose_core::PaintDesc,
        blend: repose_core::BlendMode,
        color: [f32; 4],
        color_filter: ColorFilter,
        current_transform: &repose_core::Transform,
        current_pass: &mut Pass,
        active_clips: &[ActiveClip],
        passes: &mut Vec<Pass>,
        id_head: &mut u32,
        pass_id_head: &mut u64,
        ids_used: &mut Vec<u32>,
        scissor: (u32, u32, u32, u32),
        encoder: &mut wgpu::CommandEncoder,
        fb_w: f32,
        fb_h: f32,
    ) {
        let affine = combine_mesh_affine(current_transform, transform);
        let bounds = mesh_aabb(&mesh, affine);
        let cmd = self.emit_isolated_blend_source(
            bounds,
            blend,
            color,
            color_filter,
            current_transform,
            current_pass,
            active_clips,
            passes,
            id_head,
            pass_id_head,
            ids_used,
            scissor,
            encoder,
            fb_w,
            fb_h,
            |slf, pass, local, _w, _h, _encoder| {
                slf.emit_vector_mesh(
                    local,
                    &mesh,
                    transform,
                    &paint,
                    repose_core::BlendMode::Alpha,
                    &mut pass.cmds,
                );
            },
        );
        if let Some(cmd) = cmd {
            current_pass.cmds.push(cmd);
        }
    }

    /// [`Self::emit_isolated_blend_source`] for an `ImageBlended` quad. The
    /// isolation layer is sized to the fitted draw rect and the image is
    /// sampled with its own UVs, so `fit`/`filter`/`source_rect` survive the
    /// round trip; the source layer composites with `Alpha` and the blend
    /// itself happens in the backdrop pass.
    #[allow(clippy::too_many_arguments)]
    fn emit_isolated_image(
        &mut self,
        draw_rect: repose_core::Rect,
        handle: u64,
        uv_rect: [f32; 4],
        tint: repose_core::Color,
        tile: bool,
        filter: ImageFilter,
        blend: repose_core::BlendMode,
        color: [f32; 4],
        color_filter: ColorFilter,
        current_transform: &repose_core::Transform,
        current_pass: &mut Pass,
        active_clips: &[ActiveClip],
        passes: &mut Vec<Pass>,
        id_head: &mut u32,
        pass_id_head: &mut u64,
        ids_used: &mut Vec<u32>,
        scissor: (u32, u32, u32, u32),
        encoder: &mut wgpu::CommandEncoder,
        fb_w: f32,
        fb_h: f32,
    ) {
        let bounds = affine_aabb(current_transform, &draw_rect);
        let cmd = self.emit_isolated_blend_source(
            bounds,
            blend,
            color,
            color_filter,
            current_transform,
            current_pass,
            active_clips,
            passes,
            id_head,
            pass_id_head,
            ids_used,
            scissor,
            encoder,
            fb_w,
            fb_h,
            |slf, pass, local, w, h, encoder| {
                let (ndc_center, fwd_mat) = rect_to_instance_ndc(draw_rect, local, w, h);
                let inst = GlyphInstance {
                    xywh: ndc_center,
                    uv: uv_rect,
                    color: tint.to_linear(),
                    fwd_mat,
                };
                if let Some((off, _)) =
                    slf.glyph_color
                        .upload(&slf.device, &slf.queue, encoder, &[inst])
                {
                    pass.cmds.push(Cmd::ImageRgba {
                        off,
                        cnt: 1,
                        handle,
                        filter,
                        tile,
                        blend: repose_core::BlendMode::Alpha,
                    });
                }
            },
        );
        if let Some(cmd) = cmd {
            current_pass.cmds.push(cmd);
        }
    }

    fn recycle_blend_snapshot(&mut self, snapshot: BlendSnapshot) {
        let key = snapshot.key;
        if let Some(old) = self.blend_snapshot_pool.insert(key, snapshot) {
            self.blend_snapshot_bytes_total =
                self.blend_snapshot_bytes_total.saturating_sub(old.bytes);
        }
        while self.blend_snapshot_bytes_total > MAX_BLEND_SNAPSHOT_BYTES
            || self.blend_snapshot_pool.len() > MAX_BLEND_SNAPSHOT_POOL_ENTRIES
        {
            let Some(victim) = self.blend_snapshot_pool.keys().next().copied() else {
                break;
            };
            if let Some(snapshot) = self.blend_snapshot_pool.remove(&victim) {
                self.blend_snapshot_bytes_total = self
                    .blend_snapshot_bytes_total
                    .saturating_sub(snapshot.bytes);
            }
        }
    }

    fn recycle_blend_snapshots(&mut self) {
        for (_, snapshot) in std::mem::take(&mut self.blend_snapshots) {
            self.recycle_blend_snapshot(snapshot);
        }
    }

    fn alloc_blend_snapshot(
        &mut self,
        layer_id: u32,
        w: u32,
        h: u32,
        format: wgpu::TextureFormat,
    ) -> bool {
        let key = BlendSnapshotKey {
            format,
            width: w,
            height: h,
        };
        if self
            .blend_snapshots
            .get(&layer_id)
            .is_some_and(|snapshot| snapshot.key == key)
        {
            return true;
        }
        if w == 0 || h == 0 {
            return false;
        }
        if let Some(old) = self.blend_snapshots.remove(&layer_id) {
            self.recycle_blend_snapshot(old);
        }
        if let Some(snapshot) = self.blend_snapshot_pool.remove(&key) {
            self.blend_snapshots.insert(layer_id, snapshot);
            return true;
        }
        let Ok(bytes) = texture_storage_bytes(format, w, h) else {
            return false;
        };
        if bytes > MAX_BLEND_SNAPSHOT_BYTES {
            return false;
        }
        while self.blend_snapshot_bytes_total.saturating_add(bytes) > MAX_BLEND_SNAPSHOT_BYTES
            || self.gpu_bytes_total().saturating_add(bytes) > self.gpu_budget_bytes
        {
            let Some(victim) = self.blend_snapshot_pool.keys().next().copied() else {
                return false;
            };
            let Some(snapshot) = self.blend_snapshot_pool.remove(&victim) else {
                return false;
            };
            self.blend_snapshot_bytes_total = self
                .blend_snapshot_bytes_total
                .saturating_sub(snapshot.bytes);
        }
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("blend backdrop snapshot"),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blend snapshot bind"),
            layout: &self.image_bind_layout_rgba,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.layer_sampler),
                },
            ],
        });
        self.blend_snapshot_bytes_total = self.blend_snapshot_bytes_total.saturating_add(bytes);
        self.blend_snapshots.insert(
            layer_id,
            BlendSnapshot {
                key,
                texture: tex,
                bind,
                bytes,
            },
        );
        true
    }

    fn remove_blend_snapshot(&mut self, layer_id: u32) {
        if let Some(snapshot) = self.blend_snapshots.remove(&layer_id) {
            self.recycle_blend_snapshot(snapshot);
        }
    }

    fn blend_snapshot_texture(&self, layer_id: u32) -> Option<wgpu::Texture> {
        self.blend_snapshots
            .get(&layer_id)
            .map(|s| s.texture.clone())
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_vector_mesh(
        &mut self,
        current_transform: &Transform,
        mesh: &Arc<repose_core::VectorMeshData>,
        transform: [f32; 6],
        paint: &repose_core::PaintDesc,
        blend: repose_core::BlendMode,
        cmds: &mut Vec<Cmd>,
    ) {
        self.emit_vector_mesh_affines(current_transform, mesh, &[transform], paint, blend, cmds);
    }

    /// One mesh, one paint, N placements, one draw. `transforms` are local
    /// affines, each combined with `current_transform` before upload, so a run
    /// of placements sharing a parent transform and a paint collapses into a
    /// single indexed draw with `icnt` instances.
    #[allow(clippy::too_many_arguments)]
    fn emit_vector_mesh_affines(
        &mut self,
        current_transform: &Transform,
        mesh: &Arc<repose_core::VectorMeshData>,
        transforms: &[[f32; 6]],
        paint: &repose_core::PaintDesc,
        blend: repose_core::BlendMode,
        cmds: &mut Vec<Cmd>,
    ) {
        let Some(mesh_gpu) = self.upload_mesh_geometry(mesh) else {
            return;
        };
        let Some(uoff) = self.alloc_mesh_uniform(mesh_uniform_from_paint(paint)) else {
            return;
        };
        let affines: Vec<[f32; 6]> = transforms
            .iter()
            .map(|transform| combine_mesh_affine(current_transform, *transform))
            .collect();
        let Some((ioff, icnt)) = self.alloc_mesh_instances(&affines) else {
            return;
        };
        cmds.push(Cmd::VectorMesh {
            mesh: mesh_gpu,
            uoff,
            ioff,
            icnt,
            blend,
        });
    }

    /// Draw pre-tessellated shape geometry. The mesh is in shape-local px;
    /// `offset` places its origin at the node's rect origin before the
    /// accumulated scene transform is applied.
    fn emit_shape_mesh(
        &mut self,
        mesh: MeshGpu,
        current_transform: &Transform,
        offset: (f32, f32),
        paint: &repose_core::PaintDesc,
        cmds: &mut Vec<Cmd>,
    ) {
        let Some(uoff) = self.alloc_mesh_uniform(mesh_uniform_from_paint(paint)) else {
            return;
        };
        let affine =
            combine_mesh_affine(current_transform, [1.0, 0.0, 0.0, 1.0, offset.0, offset.1]);
        let Some((ioff, icnt)) = self.alloc_mesh_instances(&[affine]) else {
            return;
        };
        cmds.push(Cmd::VectorMesh {
            mesh,
            uoff,
            ioff,
            icnt,
            blend: repose_core::BlendMode::Alpha,
        });
    }

    fn touch_callback_scope(&mut self, scope: CallbackScopeKey) {
        self.callback_scope_clock = self.callback_scope_clock.wrapping_add(1);
        let tick = self.callback_scope_clock;
        self.callback_scope_uses.insert(
            scope,
            CallbackScopeUse {
                tick,
                frame: self.frame_index,
            },
        );
    }

    fn remove_callback_scope(&mut self, scope: &CallbackScopeKey) {
        self.callback_scoped_resources.remove(scope);
        self.callback_scope_uses.remove(scope);
        self.callback_scope_payloads.remove(scope);
    }

    fn evict_callback_scope(&mut self, protected: &HashSet<CallbackScopeKey>) -> bool {
        let candidate = self
            .callback_scoped_resources
            .keys()
            .filter(|scope| !protected.contains(*scope))
            .min_by_key(|scope| {
                self.callback_scope_uses
                    .get(scope)
                    .map(|usage| usage.tick)
                    .unwrap_or(0)
            })
            .cloned();
        let Some(scope) = candidate else {
            return false;
        };
        self.remove_callback_scope(&scope);
        true
    }

    fn prune_callback_scopes(&mut self) {
        let current_frame = self.frame_index;
        let mut dead: Vec<(CallbackScopeKey, u64)> = self
            .callback_scope_uses
            .iter()
            .filter_map(|(scope, usage)| {
                let payload_dead = self
                    .callback_scope_payloads
                    .get(scope)
                    .is_none_or(|weak| weak.upgrade().is_none());
                (payload_dead && !scope.callback.reusable).then(|| (scope.clone(), usage.tick))
            })
            .collect();
        dead.sort_by_key(|(_, tick)| *tick);
        for (scope, _) in dead {
            self.remove_callback_scope(&scope);
        }

        if self.callback_scoped_resources.len() <= MAX_CALLBACK_SCOPES {
            return;
        }
        let mut inactive: Vec<(CallbackScopeKey, u64)> = self
            .callback_scope_uses
            .iter()
            .filter(|(_, usage)| usage.frame != current_frame)
            .map(|(scope, usage)| (scope.clone(), usage.tick))
            .collect();
        inactive.sort_by_key(|(_, tick)| *tick);
        for (scope, _) in inactive {
            if self.callback_scoped_resources.len() <= MAX_CALLBACK_SCOPES {
                break;
            }
            self.remove_callback_scope(&scope);
        }
    }

    pub fn begin_frame(&mut self) -> anyhow::Result<()> {
        if self.frame_active {
            self.last_render_error = Some("renderer frame is already active".into());
            anyhow::bail!("renderer frame is already active");
        }
        self.last_render_error = None;
        self.frame_active = true;
        self.frame_index = self.frame_index.wrapping_add(1);
        // Reset the upload rings once per frame, not per render call: a host
        // may record several scenes before one submit, and a per-call reset
        // would reuse offsets whose writes land before those command buffers.
        self.rects.reset();
        self.borders.reset();
        self.ellipses.reset();
        self.ellipse_borders.reset();
        self.arcs.reset();
        self.shadows.reset();
        self.glyph_mask.reset();
        self.glyph_color.reset();
        self.clip_ring.reset();
        self.blur_ring.reset();
        self.nv12.reset();
        self.slug_ring.reset();
        self.mesh_uniform_head = 0;
        self.mesh_instance_head = 0;
        self.projective_ring.reset();
        self.blend_ring.reset();
        self.apply_atlas_pending();
        self.slug_cache.next_frame();
        if let Some(composite) = self.callback_resources.get_mut::<DepthComposite>() {
            composite.begin_frame();
        }
        for resources in self.callback_scoped_resources.values_mut() {
            if let Some(composite) = resources.get_mut::<DepthComposite>() {
                composite.begin_frame();
            }
        }
        Ok(())
    }

    pub fn end_frame(&mut self) {
        if !self.frame_active {
            return;
        }
        self.flush_atlas_writes();
        if let Some(composite) = self.callback_resources.get_mut::<DepthComposite>() {
            composite.end_frame();
        }
        for resources in self.callback_scoped_resources.values_mut() {
            if let Some(composite) = resources.get_mut::<DepthComposite>() {
                composite.end_frame();
            }
        }
        self.prune_callback_scopes();
        self.evict_unused_images();
        self.frame_active = false;
    }

    pub fn last_render_error(&self) -> Option<&str> {
        self.last_render_error.as_deref()
    }

    pub fn last_render_stats(&self) -> &RenderStats {
        &self.last_render_stats
    }

    pub fn set_scene_generation(&mut self, generation: u64) {
        self.scene_generation = generation;
        self.scene_generation_set = true;
        if self
            .retained_passes
            .as_ref()
            .is_some_and(|(key, _)| key.generation != generation)
        {
            self.retained_passes = None;
        }
    }

    pub fn frame_index(&self) -> u64 {
        self.frame_index
    }

    fn retained_key_now(&self, clear_color_override: Option<[f64; 4]>) -> RetainedKey {
        RetainedKey {
            generation: self.scene_generation,
            width: self.output_width,
            height: self.output_height,
            output_format: self.output_format,
            surface_format: self.surface_format,
            msaa_samples: self.msaa_samples,
            working_space_msaa_samples: self.working_space_msaa_samples,
            working_space: self.working_space,
            mask_epoch: self.atlas_mask_epoch,
            color_epoch: self.atlas_color_epoch,
            font_generation: self.atlas_generation,
            pixels_per_point: self.pixels_per_point.to_bits(),
            clear_override: clear_color_override.map(|color| color.map(f64::to_bits)),
        }
    }

    fn uploaded_bytes_now(&self) -> u64 {
        self.rects.ring.head
            + self.borders.ring.head
            + self.ellipses.ring.head
            + self.ellipse_borders.ring.head
            + self.arcs.ring.head
            + self.shadows.ring.head
            + self.glyph_mask.ring.head
            + self.glyph_color.ring.head
            + self.nv12.ring.head
            + self.clip_ring.head
            + self.blur_ring.head
            + self.slug_ring.head
            + self.projective_ring.head
            + self.blend_ring.head
            + self.mesh_instance_head
    }

    pub fn render_scene_to_encoder(
        &mut self,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        clear_color_override: Option<[f64; 4]>,
    ) {
        self.render_scene_to_encoder_with_texture(
            scene,
            encoder,
            target_view,
            None,
            clear_color_override,
        )
    }

    /// Same as [`render_scene_to_encoder`](Self::render_scene_to_encoder),
    /// plus the render target texture for isolated-blend backdrop snapshots.
    /// Pass `None` when the texture is unavailable (swapchain views); then
    /// surface-targeted isolated blends are skipped (the isolated source
    /// layer composites nowhere, so the mesh disappears).
    pub fn render_scene_to_encoder_with_texture(
        &mut self,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        target_texture: Option<&wgpu::Texture>,
        clear_color_override: Option<[f64; 4]>,
    ) {
        if self.output_width == 0 || self.output_height == 0 {
            return;
        }
        let stats_start = web_time::Instant::now();
        // Sync before keying: the atlas epochs are part of the retained key.
        self.sync_text_caches();
        let retained_key = self.retained_key_now(clear_color_override);
        let retained_clone = if self.scene_generation_set {
            self.retained_passes
                .as_ref()
                .filter(|(key, _)| *key == retained_key)
                .map(|(_, passes)| passes.clone())
        } else {
            None
        };
        let fb_w = self.output_width as f32;
        let fb_h = self.output_height as f32;
        let mut flatten_ids_used: Vec<u32> = Vec::new();
        let mut passes: Vec<Pass>;
        let retained_hit = if let Some(cached) = retained_clone {
            passes = cached;
            true
        } else {
            fn visible(aabb: repose_core::Rect, clip: repose_core::Rect) -> bool {
                if !aabb.x.is_finite()
                    || !aabb.y.is_finite()
                    || !aabb.w.is_finite()
                    || !aabb.h.is_finite()
                    || aabb.w <= 0.0
                    || aabb.h <= 0.0
                {
                    return false;
                }
                let aabb = repose_core::Rect {
                    x: aabb.x - 1.0,
                    y: aabb.y - 1.0,
                    w: aabb.w + 2.0,
                    h: aabb.h + 2.0,
                };
                let clipped = intersect(aabb, clip);
                clipped.x.is_finite()
                    && clipped.y.is_finite()
                    && clipped.w.is_finite()
                    && clipped.h.is_finite()
                    && clipped.w > 0.0
                    && clipped.h > 0.0
            }

            fn to_ndc(x: f32, y: f32, w: f32, h: f32, fb_w: f32, fb_h: f32) -> [f32; 4] {
                let x0 = (x / fb_w) * 2.0 - 1.0;
                let y0 = 1.0 - (y / fb_h) * 2.0;
                let x1 = ((x + w) / fb_w) * 2.0 - 1.0;
                let y1 = 1.0 - ((y + h) / fb_h) * 2.0;
                let min_x = x0.min(x1);
                let min_y = y0.min(y1);
                let w_ndc = (x1 - x0).abs();
                let h_ndc = (y1 - y0).abs();
                [min_x, min_y, w_ndc, h_ndc]
            }

            fn to_scissor(r: &repose_core::Rect, fb_w: u32, fb_h: u32) -> (u32, u32, u32, u32) {
                if fb_w == 0
                    || fb_h == 0
                    || !r.x.is_finite()
                    || !r.y.is_finite()
                    || !r.w.is_finite()
                    || !r.h.is_finite()
                    || r.w <= 0.0
                    || r.h <= 0.0
                {
                    return (0, 0, 0, 0);
                }
                // Inward: a clip must not admit any pixel outside the rect it
                // came from. Rounding out let clipped content bleed a pixel past
                // every clip edge, which shows up as a 1px line hugging the edge
                // of a letterboxed or clipped view.
                let x0 = r.x.ceil().max(0.0).min(fb_w as f32);
                let y0 = r.y.ceil().max(0.0).min(fb_h as f32);
                let x1 = (r.x + r.w).floor().max(x0).min(fb_w as f32);
                let y1 = (r.y + r.h).floor().max(y0).min(fb_h as f32);
                if x1 <= x0 || y1 <= y0 {
                    return (0, 0, 0, 0);
                }
                (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
            }

            passes = Vec::with_capacity(1);
            let clear_color = clear_color_override
                .map(|color| {
                    let alpha = color[3];
                    [color[0] * alpha, color[1] * alpha, color[2] * alpha, alpha]
                })
                .unwrap_or_else(|| {
                    let color = scene.clear_color.to_linear();
                    let alpha = color[3] as f64;
                    [
                        color[0] as f64 * alpha,
                        color[1] as f64 * alpha,
                        color[2] as f64 * alpha,
                        alpha,
                    ]
                });
            let mut next_pass_id = 0u64;
            let mut current_pass: Pass = Pass {
                id: next_pass_id,
                target: PassTarget::Surface,
                initial_scissor: (0, 0, self.output_width, self.output_height),
                active_scissor: Some((0, 0, self.output_width, self.output_height)),
                clear_color: Some([
                    clear_color[0] as f32,
                    clear_color[1] as f32,
                    clear_color[2] as f32,
                    clear_color[3] as f32,
                ]),
                cmds: Vec::with_capacity(scene.nodes.len()),
            };
            next_pass_id += 1;
            let mut target_stack: Vec<PassTarget> = Vec::new();
            let mut layer_stack: Vec<LayerState> = Vec::new();
            let mut current_target_size: (f32, f32) = (fb_w, fb_h);

            struct Batch {
                rects: Vec<RectInstance>,
                borders: Vec<BorderInstance>,
                ellipses: Vec<EllipseInstance>,
                e_borders: Vec<EllipseBorderInstance>,
                arcs: Vec<ArcInstance>,
                shadows: Vec<ShadowInstance>,
                masks: Vec<GlyphInstance>,
                colors: Vec<GlyphInstance>,
                linear_text: bool,
                lcd_text: bool,
            }

            impl Batch {
                fn new() -> Self {
                    Self {
                        rects: vec![],
                        borders: vec![],
                        ellipses: vec![],
                        e_borders: vec![],
                        arcs: vec![],
                        shadows: vec![],
                        masks: vec![],
                        colors: vec![],
                        linear_text: false,
                        lcd_text: false,
                    }
                }

                fn is_empty(&self) -> bool {
                    self.rects.is_empty()
                        && self.borders.is_empty()
                        && self.ellipses.is_empty()
                        && self.e_borders.is_empty()
                        && self.arcs.is_empty()
                        && self.shadows.is_empty()
                        && self.masks.is_empty()
                        && self.colors.is_empty()
                }

                /// Whether another text run can join the pending glyph masks.
                /// Color glyphs draw after masks, so a run must not follow them.
                fn accepts_text(&self, linear: bool, lcd: bool) -> bool {
                    !self.masks.is_empty()
                        && self.linear_text == linear
                        && self.lcd_text == lcd
                        && self.rects.is_empty()
                        && self.borders.is_empty()
                        && self.ellipses.is_empty()
                        && self.e_borders.is_empty()
                        && self.arcs.is_empty()
                        && self.shadows.is_empty()
                        && self.colors.is_empty()
                }

                fn flush(
                    &mut self,
                    pipes: (
                        &mut InstancedPipe<RectInstance>,
                        &mut InstancedPipe<BorderInstance>,
                        &mut InstancedPipe<EllipseInstance>,
                        &mut InstancedPipe<EllipseBorderInstance>,
                        &mut InstancedPipe<ArcInstance>,
                        &mut InstancedPipe<ShadowInstance>,
                    ),
                    glyph_pipes: (
                        &mut InstancedPipe<GlyphInstance>,
                        &mut InstancedPipe<GlyphInstance>,
                    ),
                    device: &wgpu::Device,
                    queue: &wgpu::Queue,
                    encoder: &mut wgpu::CommandEncoder,
                    cmds: &mut Vec<Cmd>,
                ) {
                    let (rects, borders, ellipses, e_borders, arcs, shadows) = pipes;
                    let (masks, colors) = glyph_pipes;

                    macro_rules! flush_one {
                    ($buf:ident, $pipe:expr, $variant:ident $(, $field:ident : $value:expr)*) => {
                        if !self.$buf.is_empty() {
                            if let Some((off, cnt)) =
                                $pipe.upload(device, queue, encoder, &self.$buf)
                            {
                                cmds.push(Cmd::$variant { off, cnt $(, $field: $value)* });
                            }
                            self.$buf.clear();
                        }
                    };
                }

                    flush_one!(rects, rects, Rect);
                    flush_one!(borders, borders, Border);
                    flush_one!(ellipses, ellipses, Ellipse);
                    flush_one!(e_borders, e_borders, EllipseBorder);
                    flush_one!(arcs, arcs, Arc);
                    flush_one!(shadows, shadows, Shadow);
                    flush_one!(masks, masks, GlyphsMask, linear: self.linear_text, lcd: self.lcd_text);
                    flush_one!(colors, colors, GlyphsColor, linear: self.linear_text);
                }
            }

            for id in self.flatten_layer_ids.drain(..) {
                if let Some(layer) = self.layer_pool.remove(&id) {
                    self.layer_bytes_total = self.layer_bytes_total.saturating_sub(layer.bytes);
                    if layer.transient {
                        self.transient_layer_bytes_total =
                            self.transient_layer_bytes_total.saturating_sub(layer.bytes);
                    }
                }
            }
            self.producer_layer_ids.clear();
            self.recycle_blend_snapshots();
            self.blend_copies.clear();
            let mut batch = Batch::new();
            // The blend mode is part of the run key: instances only batch together when
            // they resolve to the same pipeline.
            let mut image_run: Option<(
                u64,
                ImageFilter,
                bool,
                repose_core::BlendMode,
                Vec<GlyphInstance>,
            )> = None;
            let mut nv12_run: Option<(
                u64,
                ImageFilter,
                repose_core::BlendMode,
                Vec<Nv12Instance>,
            )> = None;
            let mut slug_verts_local: Vec<slug::TessVertex> = Vec::new();
            let mut transform_stack: Vec<Transform> = vec![Transform::identity()];
            let mut flatten_stack: Vec<FlattenRecord> = Vec::new();
            let mut flatten_id_head: u32 = FLATTEN_ID_BASE;
            let mut scissor_stack: Vec<repose_core::Rect> = Vec::with_capacity(8);
            let mut active_clips: Vec<ActiveClip> = Vec::with_capacity(8);
            let mut root_clip_rect = repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w: fb_w,
                h: fb_h,
            };

            let mut current_prim: Option<&'static str> = None;
            let mut shape_stops: Vec<ShapeGradientStopsGpu> = Vec::new();

            macro_rules! flush_if_prim_changed {
                ($prim:literal, $pipe:expr) => {
                    if current_prim != Some($prim) {
                        flush_batch!();
                        current_prim = Some($prim);
                    }
                };
            }

            macro_rules! flush_image_runs {
                () => {{
                    if let Some((handle, filter, tile, blend, instances)) = image_run.take()
                        && let Some((off, cnt)) =
                            self.glyph_color
                                .upload(&self.device, &self.queue, encoder, &instances)
                    {
                        current_pass.cmds.push(Cmd::ImageRgba {
                            off,
                            cnt,
                            handle,
                            filter,
                            tile,
                            blend,
                        });
                    }
                    if let Some((handle, filter, blend, instances)) = nv12_run.take()
                        && let Some((off, cnt)) =
                            self.nv12
                                .upload(&self.device, &self.queue, encoder, &instances)
                    {
                        current_pass.cmds.push(Cmd::ImageNv12 {
                            off,
                            cnt,
                            handle,
                            filter,
                            blend,
                        });
                    }
                }};
            }

            macro_rules! flush_primitives {
                () => {{
                    if !batch.is_empty() {
                        batch.flush(
                            (
                                &mut self.rects,
                                &mut self.borders,
                                &mut self.ellipses,
                                &mut self.ellipse_borders,
                                &mut self.arcs,
                                &mut self.shadows,
                            ),
                            (&mut self.glyph_mask, &mut self.glyph_color),
                            &self.device,
                            &self.queue,
                            encoder,
                            &mut current_pass.cmds,
                        )
                    }
                }};
            }

            macro_rules! flush_batch {
                () => {{
                    flush_image_runs!();
                    flush_primitives!();
                    current_prim = None;
                }};
            }
            let mut pending_layer_composite: Option<Cmd> = None;
            let shadow_layer_ids: Vec<u32> = scene
                .nodes
                .iter()
                .filter_map(|node| match node {
                    SceneNode::CompositeShadow { layer_id, .. } => Some(*layer_id),
                    _ => None,
                })
                .collect();
            macro_rules! flush_pending_layer {
                () => {
                    if let Some(command) = pending_layer_composite.take() {
                        current_pass.cmds.push(command);
                    }
                };
            }
            for node in &scene.nodes {
                let t_identity = Transform::identity();
                let current_transform = transform_stack.last().unwrap_or(&t_identity);

                // `Image` and `ImageBlended` differ only in the blend mode, and
                // or-patterns cannot bind a field one variant lacks, so lift both
                // out of the match and share the whole image path below.
                let image_spec = match node {
                    SceneNode::Image {
                        rect,
                        handle,
                        tint,
                        style,
                    } => Some((*rect, *handle, *tint, *style, repose_core::BlendMode::Alpha)),
                    SceneNode::ImageBlended {
                        rect,
                        handle,
                        tint,
                        style,
                        blend,
                    } => Some((*rect, *handle, *tint, *style, *blend)),
                    _ => None,
                };
                if let Some((rect, handle, tint, style, blend)) = image_spec {
                    let ImagePaintStyle {
                        fit,
                        filter,
                        source_rect,
                        alignment,
                    } = style;
                    let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                    if !visible(affine_aabb(current_transform, &rect), clip) {
                        continue;
                    }
                    flush_batch!();
                    let (img_w, img_h, is_nv12) = match self.resolve_image_for_draw(handle) {
                        Some(wh) => wh,
                        None => {
                            log::warn!("Image handle {} not found", handle);
                            continue;
                        }
                    };
                    let Some(source) = resolve_image_source(source_rect, img_w, img_h) else {
                        log::warn!(
                            "Image handle {} has invalid source rect {:?}",
                            handle,
                            source_rect
                        );
                        continue;
                    };
                    let Some((draw_rect, uv_rect)) =
                        image_fit_geometry(rect, fit, alignment, &source)
                    else {
                        continue;
                    };
                    let tile = matches!(fit, ImageFit::Tile);
                    // Mirror the mesh path: backdrop-dependent modes isolate,
                    // and so do the fixed-function ones when the source is
                    // translucent (their blend states assume opaque source).
                    let translucent_fixed_blend = matches!(
                        blend,
                        repose_core::BlendMode::Add
                            | repose_core::BlendMode::Multiply
                            | repose_core::BlendMode::Screen
                            | repose_core::BlendMode::Darken
                            | repose_core::BlendMode::Lighten
                    ) && tint.3 < 255;
                    if blend.needs_isolation() || translucent_fixed_blend {
                        if is_nv12 {
                            // NV12 sampling is only wired into the image
                            // pipeline; isolating would need an RGBA layer.
                            log::warn!("blend on an NV12 image is not supported");
                        } else {
                            let blend_scissor = to_scissor(
                                &scissor_stack.last().copied().unwrap_or(root_clip_rect),
                                current_target_size.0 as u32,
                                current_target_size.1 as u32,
                            );
                            self.emit_isolated_image(
                                draw_rect,
                                handle,
                                uv_rect,
                                tint,
                                tile,
                                filter,
                                blend,
                                [1.0, 1.0, 1.0, 1.0],
                                ColorFilter::None,
                                current_transform,
                                &mut current_pass,
                                &active_clips,
                                &mut passes,
                                &mut flatten_id_head,
                                &mut next_pass_id,
                                &mut flatten_ids_used,
                                blend_scissor,
                                encoder,
                                fb_w,
                                fb_h,
                            );
                        }
                        continue;
                    }
                    let (ndc_center, fwd_mat) = rect_to_instance_ndc(
                        draw_rect,
                        current_transform,
                        current_target_size.0,
                        current_target_size.1,
                    );
                    if is_nv12 {
                        if image_run.is_some() {
                            flush_image_runs!();
                        }
                        let (uv_x_offset, uv_y_offset) =
                            if let Some(ImageTex::Nv12 {
                                w, h, color_info, ..
                            }) = self.images.get(&handle)
                            {
                                let chroma_w = w.div_ceil(2).max(1) as f32;
                                let chroma_h = h.div_ceil(2).max(1) as f32;
                                match color_info.chroma_siting {
                                    ChromaSiting::Center => (0.0, 0.0),
                                    ChromaSiting::Left => (-0.5 / chroma_w, 0.0),
                                    ChromaSiting::TopLeft => (-0.5 / chroma_w, -0.5 / chroma_h),
                                }
                            } else {
                                (0.0, 0.0)
                            };
                        let inst = Nv12Instance {
                            xywh: ndc_center,
                            uv: uv_rect,
                            color: tint.to_linear(),
                            uv_x_offset,
                            uv_y_offset,
                            fwd_mat,
                        };
                        if nv12_run.as_ref().is_some_and(
                            |(run_handle, run_filter, run_blend, _)| {
                                *run_handle != handle
                                    || *run_filter != filter
                                    || *run_blend != blend
                            },
                        ) {
                            flush_image_runs!();
                        }
                        match &mut nv12_run {
                            Some((run_handle, run_filter, run_blend, instances))
                                if *run_handle == handle
                                    && *run_filter == filter
                                    && *run_blend == blend =>
                            {
                                instances.push(inst)
                            }
                            _ => nv12_run = Some((handle, filter, blend, vec![inst])),
                        }
                    } else {
                        if nv12_run.is_some() {
                            flush_image_runs!();
                        }
                        let inst = GlyphInstance {
                            xywh: ndc_center,
                            uv: uv_rect,
                            color: tint.to_linear(),
                            fwd_mat,
                        };
                        if image_run.as_ref().is_some_and(
                            |(run_handle, run_filter, run_tile, run_blend, _)| {
                                *run_handle != handle
                                    || *run_filter != filter
                                    || *run_tile != tile
                                    || *run_blend != blend
                            },
                        ) {
                            flush_image_runs!();
                        }
                        match &mut image_run {
                            Some((run_handle, run_filter, run_tile, run_blend, instances))
                                if *run_handle == handle
                                    && *run_filter == filter
                                    && *run_tile == tile
                                    && *run_blend == blend =>
                            {
                                instances.push(inst)
                            }
                            _ => image_run = Some((handle, filter, tile, blend, vec![inst])),
                        }
                    }
                    continue;
                }

                match node {
                    SceneNode::Rect {
                        rect,
                        brush,
                        radius,
                    } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, rect), clip) {
                            continue;
                        }
                        flush_if_prim_changed!("rect", &self.rects);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            *rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let (
                            brush_type,
                            grad_kind,
                            color0,
                            color1,
                            grad_p0,
                            grad_p1,
                            tile_mode,
                            stop_table,
                        ) = brush_to_shape_fields(brush, rect, current_transform, &mut shape_stops);
                        batch.rects.push(RectInstance {
                            xywh: ndc,
                            radii: radius.map(|r| r.0),
                            color0,
                            color1,
                            fwd_mat,
                            grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                            bits: pack_shape_bits_with_stops(
                                brush_type, grad_kind, tile_mode, 0, stop_table,
                            ),
                            _pad: [0.0; 3],
                        });
                    }
                    SceneNode::Border {
                        rect,
                        brush,
                        width,
                        radius,
                        dash,
                    } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, rect), clip) {
                            continue;
                        }
                        flush_if_prim_changed!("border", &self.borders);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            *rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let (
                            brush_type,
                            grad_kind,
                            color0,
                            color1,
                            grad_p0,
                            grad_p1,
                            tile_mode,
                            stop_table,
                        ) = brush_to_shape_fields(brush, rect, current_transform, &mut shape_stops);
                        batch.borders.push(BorderInstance {
                            xywh: ndc,
                            radii: radius.map(|r| r.0),
                            color0,
                            color1,
                            fwd_mat,
                            grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                            bits: pack_shape_bits_with_stops(
                                brush_type, grad_kind, tile_mode, 0, stop_table,
                            ),
                            stroke: width.0,
                            dash: dash.map_or([0.0, 0.0], |d| [d[0].0, d[1].0]),
                        });
                    }
                    SceneNode::ShapeRect {
                        rect,
                        resolved,
                        brush,
                    } => match resolved {
                        ResolvedShape::Rect(radii) => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            if !visible(affine_aabb(current_transform, rect), clip) {
                                continue;
                            }
                            flush_if_prim_changed!("rect", &self.rects);
                            let (ndc, fwd_mat) = rect_to_instance_ndc(
                                *rect,
                                current_transform,
                                current_target_size.0,
                                current_target_size.1,
                            );
                            let (
                                brush_type,
                                grad_kind,
                                color0,
                                color1,
                                grad_p0,
                                grad_p1,
                                tile_mode,
                                stop_table,
                            ) = brush_to_shape_fields(
                                brush,
                                rect,
                                current_transform,
                                &mut shape_stops,
                            );
                            batch.rects.push(RectInstance {
                                xywh: ndc,
                                radii: radii.map(|r| r.0),
                                color0,
                                color1,
                                fwd_mat,
                                grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                                bits: pack_shape_bits_with_stops(
                                    brush_type, grad_kind, tile_mode, 0, stop_table,
                                ),
                                _pad: [0.0; 3],
                            });
                        }
                        ResolvedShape::Ellipse => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            if !visible(affine_aabb(current_transform, rect), clip) {
                                continue;
                            }
                            flush_if_prim_changed!("ellipse", &self.ellipses);
                            let (ndc, fwd_mat) = rect_to_instance_ndc(
                                *rect,
                                current_transform,
                                current_target_size.0,
                                current_target_size.1,
                            );
                            let (
                                brush_type,
                                grad_kind,
                                color0,
                                color1,
                                grad_p0,
                                grad_p1,
                                tile_mode,
                                stop_table,
                            ) = brush_to_shape_fields(
                                brush,
                                rect,
                                current_transform,
                                &mut shape_stops,
                            );
                            batch.ellipses.push(EllipseInstance {
                                xywh: ndc,
                                color0,
                                color1,
                                fwd_mat,
                                grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                                bits: pack_shape_bits_with_stops(
                                    brush_type, grad_kind, tile_mode, 0, stop_table,
                                ),
                                _pad: [0.0; 1],
                            });
                        }
                        ResolvedShape::Path { path, offset } => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            let offset_px = (offset.0.0, offset.1.0);
                            let aabb =
                                shape_path_aabb(path, self.pixels_per_point, offset_px, None);
                            if !visible(affine_aabb(current_transform, &aabb), clip) {
                                continue;
                            }
                            let Some(mesh) = self.upload_shape_mesh(
                                path,
                                self.pixels_per_point,
                                None,
                                StrokeCap::Butt,
                            ) else {
                                continue;
                            };
                            flush_batch!();
                            let paint = brush_to_paint_desc(brush, *rect);
                            self.emit_shape_mesh(
                                mesh,
                                current_transform,
                                offset_px,
                                &paint,
                                &mut current_pass.cmds,
                            );
                        }
                    },
                    SceneNode::ShapeBorder {
                        rect,
                        resolved,
                        brush,
                        width,
                        cap,
                    } => match resolved {
                        ResolvedShape::Rect(radii) => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            if !visible(affine_aabb(current_transform, rect), clip) {
                                continue;
                            }
                            flush_if_prim_changed!("border", &self.borders);
                            let (ndc, fwd_mat) = rect_to_instance_ndc(
                                *rect,
                                current_transform,
                                current_target_size.0,
                                current_target_size.1,
                            );
                            let (
                                brush_type,
                                grad_kind,
                                color0,
                                color1,
                                grad_p0,
                                grad_p1,
                                tile_mode,
                                stop_table,
                            ) = brush_to_shape_fields(
                                brush,
                                rect,
                                current_transform,
                                &mut shape_stops,
                            );
                            batch.borders.push(BorderInstance {
                                xywh: ndc,
                                radii: radii.map(|r| r.0),
                                color0,
                                color1,
                                fwd_mat,
                                grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                                bits: pack_shape_bits_with_stops(
                                    brush_type, grad_kind, tile_mode, 0, stop_table,
                                ),
                                stroke: width.0,
                                dash: [0.0; 2],
                            });
                        }
                        ResolvedShape::Ellipse => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            let cull_pad = width.0.abs() * 0.5 + 2.0;
                            let cull_rect = repose_core::Rect {
                                x: rect.x - cull_pad,
                                y: rect.y - cull_pad,
                                w: rect.w + cull_pad * 2.0,
                                h: rect.h + cull_pad * 2.0,
                            };
                            if !visible(affine_aabb(current_transform, &cull_rect), clip) {
                                continue;
                            }
                            flush_if_prim_changed!("ellipse_border", &self.ellipse_borders);
                            let (ndc, fwd_mat) = rect_to_instance_ndc(
                                *rect,
                                current_transform,
                                current_target_size.0,
                                current_target_size.1,
                            );
                            let pad_px = width.0 * 0.5 + 2.0;
                            let pad = (pad_px / current_target_size.0.max(1.0)) * 2.0;
                            let (
                                brush_type,
                                grad_kind,
                                color0,
                                color1,
                                grad_p0,
                                grad_p1,
                                tile_mode,
                                stop_table,
                            ) = brush_to_shape_fields(
                                brush,
                                rect,
                                current_transform,
                                &mut shape_stops,
                            );
                            batch.e_borders.push(EllipseBorderInstance {
                                xywh: ndc,
                                color0,
                                color1,
                                fwd_mat,
                                grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                                bits: pack_shape_bits_with_stops(
                                    brush_type, grad_kind, tile_mode, 0, stop_table,
                                ),
                                stroke: width.0,
                                pad,
                                _pad: 0.0,
                            });
                        }
                        ResolvedShape::Path { path, offset } => {
                            let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            let offset_px = (offset.0.0, offset.1.0);
                            let aabb = shape_path_aabb(
                                path,
                                self.pixels_per_point,
                                offset_px,
                                Some(*width),
                            );
                            if !visible(affine_aabb(current_transform, &aabb), clip) {
                                continue;
                            }
                            let Some(mesh) = self.upload_shape_mesh(
                                path,
                                self.pixels_per_point,
                                Some(*width),
                                *cap,
                            ) else {
                                continue;
                            };
                            flush_batch!();
                            let paint = brush_to_paint_desc(brush, *rect);
                            self.emit_shape_mesh(
                                mesh,
                                current_transform,
                                offset_px,
                                &paint,
                                &mut current_pass.cmds,
                            );
                        }
                    },
                    SceneNode::Ellipse { rect, brush } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, rect), clip) {
                            continue;
                        }
                        flush_if_prim_changed!("ellipse", &self.ellipses);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            *rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let (
                            brush_type,
                            grad_kind,
                            color0,
                            color1,
                            grad_p0,
                            grad_p1,
                            tile_mode,
                            stop_table,
                        ) = brush_to_shape_fields(brush, rect, current_transform, &mut shape_stops);
                        batch.ellipses.push(EllipseInstance {
                            xywh: ndc,
                            color0,
                            color1,
                            fwd_mat,
                            grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                            bits: pack_shape_bits_with_stops(
                                brush_type, grad_kind, tile_mode, 0, stop_table,
                            ),
                            _pad: [0.0; 1],
                        });
                    }
                    SceneNode::EllipseBorder { rect, brush, width } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let cull_pad = width.0.abs() * 0.5 + 2.0;
                        let cull_rect = repose_core::Rect {
                            x: rect.x - cull_pad,
                            y: rect.y - cull_pad,
                            w: rect.w + cull_pad * 2.0,
                            h: rect.h + cull_pad * 2.0,
                        };
                        if !visible(affine_aabb(current_transform, &cull_rect), clip) {
                            continue;
                        }
                        flush_if_prim_changed!("ellipse_border", &self.ellipse_borders);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            *rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let pad_px = width.0 * 0.5 + 2.0;
                        let pad = (pad_px / current_target_size.0.max(1.0)) * 2.0;
                        let (
                            brush_type,
                            grad_kind,
                            color0,
                            color1,
                            grad_p0,
                            grad_p1,
                            tile_mode,
                            stop_table,
                        ) = brush_to_shape_fields(brush, rect, current_transform, &mut shape_stops);
                        batch.e_borders.push(EllipseBorderInstance {
                            xywh: ndc,
                            color0,
                            color1,
                            fwd_mat,
                            grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                            bits: pack_shape_bits_with_stops(
                                brush_type, grad_kind, tile_mode, 0, stop_table,
                            ),
                            stroke: width.0,
                            pad,
                            _pad: 0.0,
                        });
                    }
                    SceneNode::Arc {
                        rect,
                        start_angle,
                        sweep_angle,
                        stroke_width,
                        brush,
                        cap,
                    } => {
                        if !start_angle.is_finite()
                            || !sweep_angle.is_finite()
                            || !stroke_width.0.is_finite()
                            || !rect.x.is_finite()
                            || !rect.y.is_finite()
                            || !rect.w.is_finite()
                            || !rect.h.is_finite()
                            || rect.w <= 0.0
                            || rect.h <= 0.0
                            || stroke_width.0 <= 0.0
                            || sweep_angle.abs() <= 1e-6
                        {
                            continue;
                        }
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let cull_pad = stroke_width.0.abs() * 0.5 + 2.0;
                        let cull_rect = repose_core::Rect {
                            x: rect.x - cull_pad,
                            y: rect.y - cull_pad,
                            w: rect.w + cull_pad * 2.0,
                            h: rect.h + cull_pad * 2.0,
                        };
                        if !visible(affine_aabb(current_transform, &cull_rect), clip) {
                            continue;
                        }
                        flush_if_prim_changed!("arc", &self.arcs);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            *rect,
                            current_transform,
                            current_target_size.0.max(1.0),
                            current_target_size.1.max(1.0),
                        );
                        let pad_px = stroke_width.0 * 0.5 + 2.0;
                        let pad = (pad_px / current_target_size.0.max(1.0)) * 2.0;
                        let cap_val = match cap {
                            StrokeCap::Butt => 0.0,
                            StrokeCap::Round => 1.0,
                            StrokeCap::Square => 2.0,
                        };
                        let (
                            brush_type,
                            grad_kind,
                            color0,
                            color1,
                            grad_p0,
                            grad_p1,
                            tile_mode,
                            stop_table,
                        ) = brush_to_shape_fields(brush, rect, current_transform, &mut shape_stops);
                        let (start, sweep) = if *sweep_angle < 0.0 {
                            (*start_angle + *sweep_angle, -*sweep_angle)
                        } else {
                            (*start_angle, *sweep_angle)
                        };
                        batch.arcs.push(ArcInstance {
                            xywh: ndc,
                            color0,
                            color1,
                            fwd_mat,
                            grad: [grad_p0[0], grad_p0[1], grad_p1[0], grad_p1[1]],
                            bits: pack_shape_bits_with_stops(
                                brush_type,
                                grad_kind,
                                tile_mode,
                                cap_val as u32,
                                stop_table,
                            ),
                            start_angle: start,
                            sweep_angle: sweep,
                            stroke: stroke_width.0,
                            pad,
                            _pad: 0.0,
                        });
                    }
                    SceneNode::Text {
                        rect,
                        text,
                        color,
                        size,
                        style,
                    } => {
                        let TextPaintStyle {
                            font_family,
                            font_weight,
                            font_style,
                            text_decoration,
                            letter_spacing,
                            font_variation_settings,
                            baseline_shift,
                            draw_style,
                            ..
                        } = style;
                        let px = size.0;
                        if !px.is_finite()
                            || px <= 0.0
                            || !rect.x.is_finite()
                            || !rect.y.is_finite()
                            || !rect.w.is_finite()
                            || !rect.h.is_finite()
                        {
                            continue;
                        }
                        let margin = px * 4.0 + letter_spacing.0.abs() * 2.0;
                        let text_bounds = repose_core::Rect {
                            x: rect.x - margin,
                            y: rect.y - margin,
                            w: rect.w + margin * 2.0,
                            h: rect.h + margin * 2.0,
                        };
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, &text_bounds), clip) {
                            continue;
                        }
                        let lh_ratio = rect.h / px;
                        let fw = font_weight.0;
                        let fs = if *font_style == FontStyle::Italic {
                            1
                        } else {
                            0
                        };
                        let shaped = self.shape_text_cached(
                            text,
                            px,
                            lh_ratio,
                            *font_family,
                            fw,
                            fs,
                            letter_spacing.0,
                            font_variation_settings.as_ref(),
                        );
                        let baseline_y = shaped.glyphs.first().map(|g| rect.y + g.y);

                        let fwd = forward_rs_mat(current_transform);
                        let has_linear = fwd != [1.0, 0.0, 0.0, 1.0];

                        let lin = current_transform.linear();
                        let tr_x = current_transform.translate_x;
                        let tr_y = current_transform.translate_y;
                        let unit_scale =
                            current_transform.scale_x == 1.0 && current_transform.scale_y == 1.0;
                        let pixel_aligned = !has_linear && unit_scale;
                        let hinted = self.pixels_per_point < 1.75;
                        let lcd = hinted
                            && pixel_aligned
                            && clear_color[3] == 1.0
                            && current_pass.target == PassTarget::Surface
                            && !self.working_space
                            && self.surface_pipes.text_lcd.is_some();
                        let linear = has_linear
                            || current_transform.scale_x.fract() != 0.0
                            || current_transform.scale_y.fract() != 0.0;
                        // Vector glyphs are emitted as their own command right
                        // away, so masks queued before them must go out first.
                        let vector_glyphs = self.slug_enabled
                            && (px >= MAX_GLYPH_ATLAS_SIZE as f32
                                || matches!(
                                    draw_style,
                                    repose_core::DrawStyle::Stroke { .. }
                                        | repose_core::DrawStyle::FillAndStroke { .. }
                                ));
                        // Consecutive runs drawn with the same glyph pipeline
                        // share one draw; instances keep painter's order.
                        if vector_glyphs || !batch.accepts_text(linear, lcd) {
                            flush_batch!();
                        }
                        batch.linear_text = linear;
                        batch.lcd_text = lcd;

                        let make_glyph_instance =
                            |gx: f32, gy: f32, gw: f32, gh: f32| -> ([f32; 4], [f32; 4]) {
                                if has_linear {
                                    let gc_x = gx + gw * 0.5;
                                    let gc_y = gy + gh * 0.5;
                                    let wc_x = lin[0] * gc_x + lin[1] * gc_y + tr_x;
                                    let wc_y = lin[2] * gc_x + lin[3] * gc_y + tr_y;
                                    let xx = lin[0] * gw;
                                    let xy = lin[1] * gh;
                                    let yx = lin[2] * gw;
                                    let yy = lin[3] * gh;
                                    let width = xx.abs() + xy.abs();
                                    let height = yx.abs() + yy.abs();
                                    let ndc_tl = to_ndc(
                                        wc_x - width * 0.5,
                                        wc_y - height * 0.5,
                                        width,
                                        height,
                                        current_target_size.0,
                                        current_target_size.1,
                                    );
                                    let ndc = [
                                        ndc_tl[0] + ndc_tl[2] * 0.5,
                                        ndc_tl[1] + ndc_tl[3] * 0.5,
                                        ndc_tl[2],
                                        ndc_tl[3],
                                    ];
                                    (ndc, [xx / width, -xy / width, -yx / height, yy / height])
                                } else {
                                    rect_to_instance_ndc(
                                        repose_core::Rect {
                                            x: gx,
                                            y: gy,
                                            w: gw,
                                            h: gh,
                                        },
                                        current_transform,
                                        current_target_size.0,
                                        current_target_size.1,
                                    )
                                }
                            };

                        let baseline_shift_y: f32 = px * baseline_shift.0;

                        let (
                            draws_fill,
                            is_stroke,
                            stroke_width,
                            stroke_cap,
                            stroke_join,
                            stroke_miter,
                            stroke_path_effect,
                            stroke_color,
                        ) = match draw_style {
                            repose_core::DrawStyle::Stroke {
                                width,
                                cap,
                                join,
                                miter,
                                path_effect,
                            } => (
                                false,
                                true,
                                *width,
                                *cap,
                                *join,
                                *miter,
                                path_effect.clone(),
                                None,
                            ),
                            repose_core::DrawStyle::FillAndStroke {
                                width,
                                cap,
                                join,
                                miter,
                                path_effect,
                                outline_color,
                            } => (
                                true,
                                true,
                                *width,
                                *cap,
                                *join,
                                *miter,
                                path_effect.clone(),
                                // The outline is part of this text's appearance,
                                // so it fades with the text alpha like the fill.
                                // Without this a faded label keeps a solid halo.
                                outline_color.map(|c| {
                                    c.with_alpha_f32(
                                        f32::from(c.3) * f32::from(color.3) / (255.0 * 255.0),
                                    )
                                }),
                            ),
                            _ => (
                                true,
                                false,
                                0.0,
                                repose_core::StrokeCap::Butt,
                                repose_core::StrokeJoin::Miter,
                                4.0,
                                None,
                                None,
                            ),
                        };
                        // A contrasting outline reads as a halo, so it goes under
                        // the fill; a same-colour stroke is faux-bold and stays on
                        // top.
                        let outline_under = stroke_color.is_some();
                        let stroke_tess_key = if is_stroke {
                            Some(slug::StrokeTessKey::new(
                                stroke_width,
                                stroke_cap,
                                stroke_join,
                                stroke_miter,
                                &stroke_path_effect,
                            ))
                        } else {
                            None
                        };

                        for sg in shaped.glyphs.iter() {
                            if self.slug_enabled && (is_stroke || px >= MAX_GLYPH_ATLAS_SIZE as f32)
                            {
                                let ck = &sg.cache_key;
                                let color_linear = color.to_linear();
                                let stroke_color_linear =
                                    stroke_color.unwrap_or(*color).to_linear();
                                let glyph_pos = (rect.x + sg.x, rect.y + sg.y + baseline_shift_y);
                                let fill_key = draws_fill.then(|| {
                                    Self::slug_draw_key(
                                        ck,
                                        true,
                                        None,
                                        current_transform,
                                        glyph_pos,
                                        px,
                                        current_target_size,
                                        color_linear,
                                    )
                                });
                                let stroke_key = is_stroke.then(|| {
                                    Self::slug_draw_key(
                                        ck,
                                        false,
                                        stroke_tess_key.as_ref(),
                                        current_transform,
                                        glyph_pos,
                                        px,
                                        current_target_size,
                                        stroke_color_linear,
                                    )
                                });

                                // The draw cache outlives the frame, so probing both keys up
                                // front lets a steady-state glyph clone neither buffer.
                                let fill_cache = fill_key
                                    .as_ref()
                                    .and_then(|k| self.get_cached_slug_vertices(k));
                                let stroke_cache = stroke_key
                                    .as_ref()
                                    .and_then(|k| self.get_cached_slug_vertices(k));
                                let fill_miss = fill_key.is_some() && fill_cache.is_none();
                                let stroke_miss = stroke_key.is_some() && stroke_cache.is_none();
                                if (fill_key.is_some() || stroke_key.is_some())
                                    && !fill_miss
                                    && !stroke_miss
                                {
                                    let mut push = |cached: &Option<Arc<[slug::TessVertex]>>| {
                                        if let Some(vertices) = cached {
                                            slug_verts_local.extend_from_slice(vertices);
                                        }
                                    };
                                    if outline_under {
                                        push(&stroke_cache);
                                        push(&fill_cache);
                                    } else {
                                        push(&fill_cache);
                                        push(&stroke_cache);
                                    }
                                    continue;
                                }

                                let outline = self.cached_glyph_outline(ck);
                                if let Some(commands) = outline.as_ref() {
                                    let font_size_px = f32::from_bits(ck.font_size_bits);
                                    if draws_fill {
                                        self.slug_cache.get_or_insert(
                                            ck.clone(),
                                            font_size_px,
                                            commands.as_ref(),
                                        );
                                    }
                                    if is_stroke {
                                        self.slug_cache.get_or_insert_stroke(
                                            ck.clone(),
                                            font_size_px,
                                            commands.as_ref(),
                                            stroke_width,
                                            stroke_cap,
                                            stroke_join,
                                            stroke_miter,
                                            &stroke_path_effect,
                                        );
                                    }
                                }

                                if let Some(entry) = self.slug_cache.get(ck) {
                                    let ox = rect.x + sg.x;
                                    let oy = rect.y + sg.y + baseline_shift_y;
                                    let tf = |x: f32, y: f32| -> (f32, f32) {
                                        if has_linear {
                                            (
                                                lin[0] * x
                                                    + lin[1] * y
                                                    + current_transform.translate_x,
                                                lin[2] * x
                                                    + lin[3] * y
                                                    + current_transform.translate_y,
                                            )
                                        } else {
                                            (
                                                x * current_transform.scale_x
                                                    + current_transform.translate_x,
                                                y * current_transform.scale_y
                                                    + current_transform.translate_y,
                                            )
                                        }
                                    };
                                    let tw = current_target_size.0;
                                    let th = current_target_size.1;
                                    let fill_vertices = if draws_fill && fill_cache.is_none() {
                                        entry.fill_vertices.clone().unwrap_or_default()
                                    } else {
                                        Vec::new()
                                    };
                                    let stroke_vertices = if stroke_cache.is_none() {
                                        stroke_tess_key
                                            .as_ref()
                                            .and_then(|key| entry.stroke_variants.get(key))
                                            .map(|variant| variant.vertices.clone())
                                            .unwrap_or_default()
                                    } else {
                                        Vec::new()
                                    };
                                    let mut emit =
                                    |verts: &Vec<[f32; 2]>,
                                     key: &Option<SlugDrawKey>,
                                     cached: &Option<Arc<[slug::TessVertex]>>,
                                     vertex_color: [f32; 4]| {
                                        if let Some(vertices) = cached {
                                            slug_verts_local.extend_from_slice(vertices);
                                            return;
                                        }
                                        let Some(key) = key.clone() else {
                                            return;
                                        };
                                        let transformed: Vec<slug::TessVertex> = verts
                                            .iter()
                                            .map(|v| {
                                                let (sx, sy) = tf(ox + v[0] * px, oy - v[1] * px);
                                                slug::TessVertex {
                                                    ndc_pos: [
                                                        sx / tw * 2.0 - 1.0,
                                                        -(sy / th) * 2.0 + 1.0,
                                                    ],
                                                    color: vertex_color,
                                                }
                                            })
                                            .collect();
                                        let vertices = self.cached_slug_vertices(key, transformed);
                                        slug_verts_local.extend_from_slice(&vertices);
                                    };
                                    // A contrasting outline reads as a halo and
                                    // goes under the fill; a same-colour stroke is
                                    // faux-bold and stays on top.
                                    if outline_under {
                                        emit(
                                            &stroke_vertices,
                                            &stroke_key,
                                            &stroke_cache,
                                            stroke_color_linear,
                                        );
                                        emit(&fill_vertices, &fill_key, &fill_cache, color_linear);
                                    } else {
                                        emit(&fill_vertices, &fill_key, &fill_cache, color_linear);
                                        emit(
                                            &stroke_vertices,
                                            &stroke_key,
                                            &stroke_cache,
                                            stroke_color_linear,
                                        );
                                    }
                                    continue;
                                }
                            }

                            if !draws_fill {
                                continue;
                            }
                            let x = rect.x + sg.x;
                            let y = rect.y + sg.y + baseline_shift_y;
                            let (mask_x, mask_y, bin_x) = if pixel_aligned {
                                let (anchor, bin) = quantize_subpixel_x(x + tr_x);
                                (anchor as f32 - tr_x, (y + tr_y).round() - tr_y, bin)
                            } else {
                                (x, y, 0)
                            };
                            let instance = |x: f32, y: f32, info: GlyphInfo, tint: [f32; 4]| {
                                let (ndc, fwd_mat) = make_glyph_instance(
                                    x + info.left as f32,
                                    y - info.top as f32,
                                    info.w,
                                    info.h,
                                );
                                GlyphInstance {
                                    xywh: ndc,
                                    uv: [info.u0, info.v1, info.u1, info.v0],
                                    color: tint,
                                    fwd_mat,
                                }
                            };
                            if let Some(info) = self.upload_glyph_color(sg.cache_key.clone()) {
                                let color_x = if pixel_aligned {
                                    (x + tr_x).round() - tr_x
                                } else {
                                    x
                                };
                                let tint =
                                    repose_core::Color::WHITE.with_alpha(color.3).to_linear();
                                batch.colors.push(instance(color_x, mask_y, info, tint));
                            } else if let Some(info) = self.upload_glyph_mask(MaskKey {
                                glyph: sg.cache_key.clone(),
                                bin_x,
                                hinted,
                                lcd,
                            }) {
                                batch
                                    .masks
                                    .push(instance(mask_x, mask_y, info, color.to_linear()));
                            }
                        }

                        // Upload slug vertices if any
                        if !slug_verts_local.is_empty() {
                            let bytes = bytemuck::cast_slice(&slug_verts_local);
                            let byte_len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                            let Ok(count) = u32::try_from(slug_verts_local.len()) else {
                                slug_verts_local.clear();
                                continue;
                            };
                            if self
                                .slug_ring
                                .grow_to_fit(&self.device, encoder, byte_len)
                                .is_ok()
                                && let Ok(off) = self.slug_ring.alloc_write(&self.queue, bytes)
                            {
                                current_pass
                                    .cmds
                                    .push(Cmd::GlyphsVector { off, cnt: count });
                            }
                            slug_verts_local.clear();
                        }

                        // Text decoration: underline / strikethrough
                        if (text_decoration.underline || text_decoration.strikethrough)
                            && let Some(baseline_y) = baseline_y
                        {
                            flush_batch!();
                            current_prim = Some("rect");
                            let deco_color = text_decoration.color.unwrap_or(*color);
                            let thickness = (px * 0.07).max(1.0);

                            if text_decoration.underline {
                                let dy = baseline_y + px * 0.1;
                                let (ndc, fwd_mat) = rect_to_instance_ndc(
                                    repose_core::Rect {
                                        x: rect.x,
                                        y: dy,
                                        w: rect.w,
                                        h: thickness,
                                    },
                                    current_transform,
                                    current_target_size.0,
                                    current_target_size.1,
                                );
                                batch.rects.push(RectInstance {
                                    xywh: ndc,
                                    radii: [0.0; 4],
                                    color0: deco_color.to_linear(),
                                    color1: [0.0; 4],
                                    fwd_mat,
                                    grad: [0.0; 4],
                                    bits: 0,
                                    _pad: [0.0; 3],
                                });
                            }
                            if text_decoration.strikethrough {
                                let sy = baseline_y - px * 0.3;
                                let (ndc, fwd_mat) = rect_to_instance_ndc(
                                    repose_core::Rect {
                                        x: rect.x,
                                        y: sy,
                                        w: rect.w,
                                        h: thickness,
                                    },
                                    current_transform,
                                    current_target_size.0,
                                    current_target_size.1,
                                );
                                batch.rects.push(RectInstance {
                                    xywh: ndc,
                                    radii: [0.0; 4],
                                    color0: deco_color.to_linear(),
                                    color1: [0.0; 4],
                                    fwd_mat,
                                    grad: [0.0; 4],
                                    bits: 0,
                                    _pad: [0.0; 3],
                                });
                            }
                        }
                    }
                    SceneNode::Coverage {
                        rect,
                        handle,
                        color,
                    } => {
                        flush_batch!();
                        // Unknown handles are skipped (same policy as images);
                        // the lookup also marks the tile used for eviction.
                        let Some((tile_w, tile_h)) = self.coverage_dimensions(*handle) else {
                            log::warn!("Coverage handle {handle} not found");
                            continue;
                        };
                        // The tile composites at its registered size; `rect`
                        // positions its top-left.
                        let draw_rect = repose_core::Rect {
                            x: rect.x,
                            y: rect.y,
                            w: tile_w as f32,
                            h: tile_h as f32,
                        };
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, &draw_rect), clip) {
                            continue;
                        }
                        let (ndc_center, fwd_mat) = rect_to_instance_ndc(
                            draw_rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let inst = GlyphInstance {
                            xywh: ndc_center,
                            uv: [0.0, 1.0, 1.0, 0.0],
                            color: color.to_linear(),
                            fwd_mat,
                        };
                        if let Some((off, _)) =
                            self.glyph_color
                                .upload(&self.device, &self.queue, encoder, &[inst])
                        {
                            current_pass.cmds.push(Cmd::Coverage {
                                off,
                                cnt: 1,
                                handle: *handle,
                            });
                        }
                    }
                    SceneNode::PushClip { rect, radius, op } => {
                        flush_batch!();

                        let is_diff = matches!(op, repose_core::ClipOp::Difference);
                        let t_identity = Transform::identity();
                        let current_transform = transform_stack.last().unwrap_or(&t_identity);
                        let transformed = affine_aabb(current_transform, rect);
                        let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let next_scissor = if is_diff {
                            top
                        } else {
                            intersect(top, transformed)
                        };
                        scissor_stack.push(next_scissor);
                        let scissor = to_scissor(
                            &next_scissor,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        let has_inverse = active_clips.iter().any(ActiveClip::difference);
                        let mut blocked =
                            current_pass.active_scissor.is_none() || (has_inverse && !is_diff);
                        if has_inverse && is_diff {
                            log::error!(
                                "unsupported clip nesting: Difference cannot contain a Difference clip"
                            );
                            blocked = true;
                        }
                        let has_area = transformed.x.is_finite()
                            && transformed.y.is_finite()
                            && transformed.w.is_finite()
                            && transformed.h.is_finite()
                            && transformed.w > 0.0
                            && transformed.h > 0.0;
                        let mut applied = false;
                        let mut off = 0;
                        if !blocked && has_area && (is_diff || scissor.2 > 0 && scissor.3 > 0) {
                            let clip_ndc_tl = to_ndc(
                                transformed.x,
                                transformed.y,
                                transformed.w,
                                transformed.h,
                                current_target_size.0,
                                current_target_size.1,
                            );
                            let inst = ClipInstance {
                                xywh: [
                                    clip_ndc_tl[0] + clip_ndc_tl[2] * 0.5,
                                    clip_ndc_tl[1] + clip_ndc_tl[3] * 0.5,
                                    clip_ndc_tl[2],
                                    clip_ndc_tl[3],
                                ],
                                radii: radius.map(|r| r.0),
                                fwd_mat: [1.0, 0.0, 0.0, 1.0],
                            };
                            let bytes = bytemuck::bytes_of(&inst);
                            if self
                                .clip_ring
                                .grow_to_fit(
                                    &self.device,
                                    encoder,
                                    u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                                )
                                .is_ok()
                                && let Ok(new_off) = self.clip_ring.alloc_write(&self.queue, bytes)
                            {
                                off = new_off;
                                applied = true;
                                current_pass.cmds.push(Cmd::ClipPush {
                                    off,
                                    cnt: 1,
                                    scissor,
                                    difference: is_diff,
                                    applied,
                                });
                            } else {
                                blocked = !is_diff;
                            }
                        } else if !is_diff {
                            blocked = true;
                        }
                        current_pass.active_scissor = if blocked {
                            None
                        } else {
                            (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
                        };
                        active_clips.push(ActiveClip::Rect {
                            off,
                            cnt: u32::from(applied),
                            rect: transformed,
                            radii: radius.map(|r| r.0),
                            scissor,
                            difference: is_diff,
                            applied,
                            blocked,
                        });
                    }
                    SceneNode::PushShapeClip { rect, resolved, op } => {
                        flush_batch!();

                        let is_diff = matches!(op, repose_core::ClipOp::Difference);
                        let t_identity = Transform::identity();
                        let current_transform = transform_stack.last().unwrap_or(&t_identity);
                        let has_inverse = active_clips.iter().any(ActiveClip::difference);
                        let mut blocked =
                            current_pass.active_scissor.is_none() || (has_inverse && !is_diff);
                        if has_inverse && is_diff {
                            log::error!(
                                "unsupported clip nesting: Difference cannot contain a Difference clip"
                            );
                            blocked = true;
                        }

                        if let ResolvedShape::Rect(radii) = resolved {
                            let transformed = affine_aabb(current_transform, rect);
                            let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            let next_scissor = if is_diff {
                                top
                            } else {
                                intersect(top, transformed)
                            };
                            scissor_stack.push(next_scissor);
                            let scissor = to_scissor(
                                &next_scissor,
                                current_target_size.0 as u32,
                                current_target_size.1 as u32,
                            );
                            let has_area = transformed.x.is_finite()
                                && transformed.y.is_finite()
                                && transformed.w.is_finite()
                                && transformed.h.is_finite()
                                && transformed.w > 0.0
                                && transformed.h > 0.0;
                            let mut applied = false;
                            let mut off = 0;
                            if !blocked && has_area && (is_diff || scissor.2 > 0 && scissor.3 > 0) {
                                let clip_ndc_tl = to_ndc(
                                    transformed.x,
                                    transformed.y,
                                    transformed.w,
                                    transformed.h,
                                    current_target_size.0,
                                    current_target_size.1,
                                );
                                let inst = ClipInstance {
                                    xywh: [
                                        clip_ndc_tl[0] + clip_ndc_tl[2] * 0.5,
                                        clip_ndc_tl[1] + clip_ndc_tl[3] * 0.5,
                                        clip_ndc_tl[2],
                                        clip_ndc_tl[3],
                                    ],
                                    radii: radii.map(|r| r.0),
                                    fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                };
                                let bytes = bytemuck::bytes_of(&inst);
                                if self
                                    .clip_ring
                                    .grow_to_fit(
                                        &self.device,
                                        encoder,
                                        u64::try_from(bytes.len()).unwrap_or(u64::MAX),
                                    )
                                    .is_ok()
                                    && let Ok(new_off) =
                                        self.clip_ring.alloc_write(&self.queue, bytes)
                                {
                                    off = new_off;
                                    applied = true;
                                    current_pass.cmds.push(Cmd::ClipPush {
                                        off,
                                        cnt: 1,
                                        scissor,
                                        difference: is_diff,
                                        applied,
                                    });
                                } else {
                                    blocked = !is_diff;
                                }
                            } else if !is_diff {
                                blocked = true;
                            }
                            current_pass.active_scissor = if blocked {
                                None
                            } else {
                                (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
                            };
                            active_clips.push(ActiveClip::Rect {
                                off,
                                cnt: u32::from(applied),
                                rect: transformed,
                                radii: radii.map(|r| r.0),
                                scissor,
                                difference: is_diff,
                                applied,
                                blocked,
                            });
                        } else {
                            let (mesh, affine, aabb) = match resolved {
                                ResolvedShape::Ellipse => {
                                    let mesh = tessellate_shape_ellipse(*rect).map(Arc::new);
                                    let affine = combine_mesh_affine(
                                        current_transform,
                                        [1.0, 0.0, 0.0, 1.0, rect.x, rect.y],
                                    );
                                    (mesh, affine, *rect)
                                }
                                ResolvedShape::Path { path, offset } => {
                                    let mesh = tessellate_shape_path(
                                        path,
                                        self.pixels_per_point,
                                        None,
                                        StrokeCap::Butt,
                                    )
                                    .map(Arc::new);
                                    let offset_px = (offset.0.0, offset.1.0);
                                    let affine = combine_mesh_affine(
                                        current_transform,
                                        [1.0, 0.0, 0.0, 1.0, offset_px.0, offset_px.1],
                                    );
                                    let aabb = shape_path_aabb(
                                        path,
                                        self.pixels_per_point,
                                        offset_px,
                                        None,
                                    );
                                    (mesh, affine, aabb)
                                }
                                ResolvedShape::Rect(_) => unreachable!(),
                            };
                            let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            let next = if is_diff { top } else { intersect(top, aabb) };
                            scissor_stack.push(next);
                            let scissor = to_scissor(
                                &next,
                                current_target_size.0 as u32,
                                current_target_size.1 as u32,
                            );
                            let has_area = aabb.x.is_finite()
                                && aabb.y.is_finite()
                                && aabb.w.is_finite()
                                && aabb.h.is_finite()
                                && aabb.w > 0.0
                                && aabb.h > 0.0
                                && mesh.as_ref().is_some_and(|mesh| {
                                    !mesh.vertices.is_empty() && !mesh.indices.is_empty()
                                });
                            let mut uoff = 0;
                            let mut ioff = 0;
                            let mut icnt = 0;
                            let mut pushed = false;
                            if !blocked
                                && has_area
                                && (if is_diff {
                                    visible(aabb, top)
                                } else {
                                    scissor.2 > 0 && scissor.3 > 0
                                })
                            {
                                if let Some(mesh_arc) = mesh.as_ref()
                                    && let Some(mesh_gpu) = self.upload_mesh_geometry(mesh_arc)
                                    && let Some(slot) = self.alloc_mesh_uniform(
                                        mesh_uniform_from_paint(&repose_core::PaintDesc::Solid),
                                    )
                                    && let Some((run_off, run_cnt)) =
                                        self.alloc_mesh_instances(&[affine])
                                {
                                    uoff = slot;
                                    ioff = run_off;
                                    icnt = run_cnt;
                                    pushed = true;
                                    current_pass.cmds.push(Cmd::VectorClipPush {
                                        mesh: mesh_gpu.clone(),
                                        uoff,
                                        ioff,
                                        icnt,
                                        scissor,
                                        difference: is_diff,
                                        applied: true,
                                    });
                                    active_clips.push(ActiveClip::Vector {
                                        mesh: Some(mesh_gpu),
                                        source: mesh_arc.clone(),
                                        uoff,
                                        ioff,
                                        icnt,
                                        affine,
                                        scissor,
                                        difference: is_diff,
                                        applied: true,
                                        blocked,
                                    });
                                } else {
                                    blocked = !is_diff;
                                }
                            } else if !is_diff {
                                blocked = true;
                            }
                            if !pushed {
                                match mesh {
                                    Some(source) => active_clips.push(ActiveClip::Vector {
                                        mesh: None,
                                        source,
                                        uoff,
                                        ioff,
                                        icnt,
                                        affine,
                                        scissor,
                                        difference: is_diff,
                                        applied: false,
                                        blocked,
                                    }),
                                    None => active_clips.push(ActiveClip::Rect {
                                        off: 0,
                                        cnt: 0,
                                        rect: aabb,
                                        radii: [0.0; 4],
                                        scissor,
                                        difference: is_diff,
                                        applied: false,
                                        blocked: true,
                                    }),
                                }
                            }
                            current_pass.active_scissor = if blocked {
                                None
                            } else {
                                (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
                            };
                        }
                    }
                    SceneNode::PopClip => {
                        flush_batch!();

                        if scissor_stack.is_empty() || active_clips.is_empty() {
                            log::error!("PopClip does not match an active clip");
                            continue;
                        }
                        scissor_stack.pop();
                        let clip = active_clips.pop();
                        let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let scissor = to_scissor(
                            &top,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        current_pass.active_scissor =
                            (scissor.2 > 0 && scissor.3 > 0).then_some(scissor);
                        match clip {
                            Some(ActiveClip::Rect {
                                off,
                                cnt,
                                scissor: stencil_scissor,
                                difference,
                                applied,
                                ..
                            }) if applied && cnt > 0 => {
                                current_pass.cmds.push(Cmd::ClipPop {
                                    off,
                                    cnt,
                                    scissor,
                                    stencil_scissor,
                                    difference,
                                    applied: true,
                                });
                            }
                            Some(ActiveClip::Vector {
                                mesh: Some(mesh),
                                uoff,
                                ioff,
                                icnt,
                                scissor: stencil_scissor,
                                difference,
                                applied,
                                ..
                            }) if applied && mesh.vertex_count > 0 && mesh.index_count > 0 => {
                                current_pass.cmds.push(Cmd::VectorClipPop {
                                    mesh,
                                    uoff,
                                    ioff,
                                    icnt,
                                    scissor,
                                    stencil_scissor,
                                    difference,
                                    applied: true,
                                });
                            }
                            None => {}
                            _ => {}
                        }
                    }
                    SceneNode::PushTransform { transform } => {
                        flush_batch!(); // flush before transform change
                        if transform_is_projective(transform) {
                            // True perspective cannot ride the affine fast path:
                            // flatten the subtree into an offscreen layer and
                            // composite it back projectively (CSS-style). See
                            // `push_perspective_layer`.
                            let top = *transform_stack.last().unwrap_or(&t_identity);
                            self.push_perspective_layer(
                                *transform,
                                top,
                                &mut transform_stack,
                                &mut scissor_stack,
                                &mut root_clip_rect,
                                &mut current_target_size,
                                &mut current_pass,
                                &mut active_clips,
                                &mut passes,
                                &mut target_stack,
                                &mut flatten_stack,
                                &mut flatten_id_head,
                                &mut next_pass_id,
                                &mut flatten_ids_used,
                                encoder,
                            );
                        } else {
                            let combined = current_transform.combine(transform);
                            transform_stack.push(combined);
                        }
                    }
                    SceneNode::PopTransform => {
                        flush_batch!(); // flush before transform change
                        if let Some(rec) = flatten_stack.last() {
                            // A flatten level closes when the stack is back to the
                            // two entries this flatten pushed (stripped transform +
                            // layer-local shift); deeper plain pushes close first.
                            if transform_stack.len() == rec.stack_len + 2 {
                                let rec = flatten_stack.pop().expect("checked above");
                                transform_stack.pop();
                                transform_stack.pop();
                                self.pop_perspective_layer(
                                    rec,
                                    &mut scissor_stack,
                                    &mut root_clip_rect,
                                    &mut current_target_size,
                                    &mut current_pass,
                                    &mut active_clips,
                                    &mut passes,
                                    &mut target_stack,
                                    &mut next_pass_id,
                                    encoder,
                                );
                                continue;
                            }
                        }
                        transform_stack.pop();
                    }
                    SceneNode::BeginLayer {
                        rect,
                        layer_id,
                        alpha,
                        blur_radius_x,
                        blur_radius_y,
                        rectangle_edge,
                        blend_mode,
                        color_filter,
                        compositing_strategy,
                    } => {
                        flush_batch!();
                        let width_f = rect.w.round();
                        let height_f = rect.h.round();
                        let max_dimension = self.device.limits().max_texture_dimension_2d as f32;
                        if !width_f.is_finite()
                            || !height_f.is_finite()
                            || width_f < 1.0
                            || height_f < 1.0
                            || width_f > max_dimension
                            || height_f > max_dimension
                        {
                            log::warn!("BeginLayer dimensions are invalid");
                            continue;
                        }
                        let width = width_f as u32;
                        let height = height_f as u32;
                        let parent_scissors =
                            std::mem::replace(&mut scissor_stack, Vec::with_capacity(8));
                        let parent_root_clip = std::mem::replace(
                            &mut root_clip_rect,
                            repose_core::Rect {
                                x: 0.0,
                                y: 0.0,
                                w: width as f32,
                                h: height as f32,
                            },
                        );
                        scissor_stack.push(root_clip_rect);
                        let layer_pass_id = next_pass_id;
                        next_pass_id += 1;
                        let parent_clips = std::mem::take(&mut active_clips);
                        let mut layer_pass = Pass {
                            id: layer_pass_id,
                            target: PassTarget::Layer(*layer_id),
                            initial_scissor: (0, 0, width, height),
                            active_scissor: Some((0, 0, width, height)),
                            clear_color: Some([0.0, 0.0, 0.0, 0.0]),
                            cmds: Vec::new(),
                        };
                        let parent_transform = *current_transform;
                        active_clips = self.replay_active_clips(
                            &parent_clips,
                            &parent_transform,
                            (rect.x, rect.y),
                            (width as f32, height as f32),
                            &mut layer_pass,
                            encoder,
                        );
                        let saved = std::mem::replace(&mut current_pass, layer_pass);
                        let layer_projective = transform_is_projective(current_transform);
                        if let Some(top) = transform_stack.last_mut() {
                            *top = Transform::identity();
                        }
                        layer_stack.push(LayerState {
                            layer_id: *layer_id,
                            parent_target: saved.target,
                            parent_scissors,
                            parent_root_clip,
                            parent_size: current_target_size,
                            parent_transform,
                            parent_scissor: saved.active_scissor,
                            parent_clips,
                            alpha: *alpha,
                            blur: (blur_radius_x.0, blur_radius_y.0),
                            rectangle_edge: *rectangle_edge,
                            blend_mode: *blend_mode,
                            color_filter: *color_filter,
                            compositing_strategy: *compositing_strategy,
                            projective: layer_projective,
                        });
                        passes.push(saved);
                        // BeginLayer always allocates the offscreen target, so
                        // CompositingStrategy::Offscreen is satisfied here; Auto
                        // and ModulateAlpha reuse the same allocation. Isolation
                        // for Offscreen is decided at composite time in EndLayer.
                        if self.get_or_create_layer(*layer_id, width, height, *rect, false) {
                            self.producer_layer_ids.insert(*layer_id);
                        }
                        current_target_size = (width as f32, height as f32);
                    }
                    SceneNode::EndLayer { layer_id } => {
                        flush_batch!();
                        if layer_stack.last().map(|state| state.layer_id) != Some(*layer_id) {
                            log::warn!("EndLayer {} does not match active layer", layer_id);
                            continue;
                        }
                        let state = layer_stack.pop().expect("checked above");
                        scissor_stack = state.parent_scissors;
                        root_clip_rect = state.parent_root_clip;
                        active_clips = state.parent_clips;
                        if let Some(top) = transform_stack.last_mut() {
                            *top = state.parent_transform;
                        }
                        current_target_size = state.parent_size;
                        let resumed_pass_id = next_pass_id;
                        next_pass_id += 1;
                        let saved = std::mem::replace(
                            &mut current_pass,
                            Pass {
                                id: resumed_pass_id,
                                target: state.parent_target,
                                initial_scissor: state.parent_scissor.unwrap_or((0, 0, 1, 1)),
                                active_scissor: state.parent_scissor,
                                clear_color: None,
                                cmds: Vec::new(),
                            },
                        );
                        passes.push(saved);
                        let Some(layer) = self.layer_pool.get(layer_id).cloned() else {
                            continue;
                        };
                        let layer_rect = repose_core::Rect {
                            x: layer.rect_px.0,
                            y: layer.rect_px.1,
                            w: layer.rect_px.2,
                            h: layer.rect_px.3,
                        };
                        let local_layer_rect = affine_aabb(&state.parent_transform, &layer_rect);
                        let (parent_width, parent_height) = state.parent_size;
                        let parent_clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let composite_rect = if state.blur.0 > 0.0 || state.blur.1 > 0.0 {
                            let pad_x = blur_pad(state.blur.0);
                            let pad_y = blur_pad(state.blur.1);
                            repose_core::Rect {
                                x: local_layer_rect.x - pad_x,
                                y: local_layer_rect.y - pad_y,
                                w: local_layer_rect.w + pad_x * 2.0,
                                h: local_layer_rect.h + pad_y * 2.0,
                            }
                        } else {
                            local_layer_rect
                        };
                        let shadow_follows = shadow_layer_ids.contains(layer_id);
                        if !visible(composite_rect, parent_clip) {
                            continue;
                        }
                        let group_color = layer_group_color(state.alpha, state.color_filter);
                        let needs_isolation = state.blend_mode.needs_isolation()
                            || color_filter_fields(state.color_filter).1 != 0
                            || matches!(state.compositing_strategy, CompositingStrategy::Offscreen);
                        let scissor = to_scissor(
                            &parent_clip,
                            parent_width.max(1.0) as u32,
                            parent_height.max(1.0) as u32,
                        );
                        let mut composite = None;

                        if needs_isolation && state.blur.0 <= 0.0 && state.blur.1 <= 0.0 {
                            if state.projective {
                                // Flatten the projective quad into the isolation
                                // layer first; the backdrop shader then samples it
                                // as an ordinary axis-aligned source.
                                let map = state.parent_transform.projective_matrix();
                                let parent_bounds = repose_core::Rect {
                                    x: 0.0,
                                    y: 0.0,
                                    w: parent_width,
                                    h: parent_height,
                                };
                                let projected = projected_rect(&map, layer_rect);
                                let intersected = intersect(projected, parent_bounds);
                                let ox = intersected.x.floor();
                                let oy = intersected.y.floor();
                                let mut shifted = map;
                                shifted[0] -= ox * map[6];
                                shifted[1] -= ox * map[7];
                                shifted[2] -= ox * map[8];
                                shifted[3] -= oy * map[6];
                                shifted[4] -= oy * map[7];
                                shifted[5] -= oy * map[8];
                                let uv_bounds = uv_for_layer(&layer);
                                let uv = [0.0, 0.0, uv_bounds.0, uv_bounds.1];
                                composite = self.emit_isolated_blend_source(
                                    projected,
                                    state.blend_mode,
                                    group_color,
                                    state.color_filter,
                                    &state.parent_transform,
                                    &mut current_pass,
                                    &active_clips,
                                    &mut passes,
                                    &mut flatten_id_head,
                                    &mut next_pass_id,
                                    &mut flatten_ids_used,
                                    scissor,
                                    encoder,
                                    parent_width,
                                    parent_height,
                                    |slf, pass, _local, w, h, encoder| {
                                        let Some(inst) = make_projective_instance(
                                            &shifted,
                                            layer_rect,
                                            w,
                                            h,
                                            uv,
                                            1.0,
                                            [1.0, 1.0, 1.0],
                                        ) else {
                                            return;
                                        };
                                        if slf
                                            .projective_ring
                                            .grow_to_fit(
                                                &slf.device,
                                                encoder,
                                                std::mem::size_of::<ProjectiveInstance>() as u64,
                                            )
                                            .is_err()
                                        {
                                            return;
                                        }
                                        let Ok(off) = slf
                                            .projective_ring
                                            .alloc_write(&slf.queue, bytemuck::bytes_of(&inst))
                                        else {
                                            return;
                                        };
                                        pass.cmds.push(Cmd::CompositeProjective {
                                            off,
                                            cnt: 1,
                                            layer_id: *layer_id,
                                            blend: BlendMode::Alpha,
                                        });
                                    },
                                );
                            } else {
                                let parent_bounds = repose_core::Rect {
                                    x: 0.0,
                                    y: 0.0,
                                    w: parent_width,
                                    h: parent_height,
                                };
                                let origin = intersect(local_layer_rect, parent_bounds);
                                let ox = origin.x.floor();
                                let oy = origin.y.floor();
                                composite = self.emit_isolated_blend_source(
                                    local_layer_rect,
                                    state.blend_mode,
                                    group_color,
                                    state.color_filter,
                                    &state.parent_transform,
                                    &mut current_pass,
                                    &active_clips,
                                    &mut passes,
                                    &mut flatten_id_head,
                                    &mut next_pass_id,
                                    &mut flatten_ids_used,
                                    scissor,
                                    encoder,
                                    parent_width,
                                    parent_height,
                                    |slf, pass, _local, w, h, encoder| {
                                        let ndc = to_ndc(
                                            local_layer_rect.x - ox,
                                            local_layer_rect.y - oy,
                                            local_layer_rect.w,
                                            local_layer_rect.h,
                                            w,
                                            h,
                                        );
                                        let inst = GlyphInstance {
                                            xywh: [
                                                ndc[0] + ndc[2] * 0.5,
                                                ndc[1] + ndc[3] * 0.5,
                                                ndc[2],
                                                ndc[3],
                                            ],
                                            uv: [0.0, 1.0, 1.0, 0.0],
                                            color: [1.0, 1.0, 1.0, 1.0],
                                            fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                        };
                                        if let Some((off, cnt)) = slf.glyph_color.upload(
                                            &slf.device,
                                            &slf.queue,
                                            encoder,
                                            &[inst],
                                        ) {
                                            pass.cmds.push(Cmd::CompositeLayer {
                                                off,
                                                cnt,
                                                layer_id: *layer_id,
                                                blend: BlendMode::Alpha,
                                                color: [1.0, 1.0, 1.0, 1.0],
                                            });
                                        }
                                    },
                                );
                            }
                        } else {
                            if needs_isolation {
                                log::warn!(
                                    "advanced layer blend/color-filter with content blur is not supported"
                                );
                            }
                            if state.blur.0 > 0.0 || state.blur.1 > 0.0 {
                                flush_batch!();
                                let pad_x = blur_pad(state.blur.0);
                                let pad_y = blur_pad(state.blur.1);
                                let rect = repose_core::Rect {
                                    x: local_layer_rect.x - pad_x,
                                    y: local_layer_rect.y - pad_y,
                                    w: local_layer_rect.w + pad_x * 2.0,
                                    h: local_layer_rect.h + pad_y * 2.0,
                                };
                                let ndc = to_ndc(
                                    rect.x,
                                    rect.y,
                                    rect.w,
                                    rect.h,
                                    parent_width,
                                    parent_height,
                                );
                                let edge_mode = if state.rectangle_edge { 0 } else { 1 };
                                let sigma = [blur_sigma(state.blur.0), blur_sigma(state.blur.1)];
                                if let Some(scratch_id) = self.emit_separable_blur(
                                    *layer_id,
                                    BLUR_SLOT_CONTENT,
                                    sigma,
                                    (pad_x, pad_y),
                                    (0.0, 0.0),
                                    edge_mode,
                                    false,
                                    [0.0; 4],
                                    &mut passes,
                                    &mut current_pass,
                                    &mut next_pass_id,
                                    encoder,
                                ) {
                                    let inst = BlurInstance {
                                        xywh: [
                                            ndc[0] + ndc[2] * 0.5,
                                            ndc[1] + ndc[3] * 0.5,
                                            ndc[2],
                                            ndc[3],
                                        ],
                                        uv: [0.0, 0.0, 1.0, 1.0],
                                        color: group_color,
                                        sigma_px: sigma,
                                        fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                        axis: 1,
                                        edge_mode,
                                        shape: [0.0; 4],
                                    };
                                    if let Some(off) = self.upload_blur_instance(&inst, encoder) {
                                        composite = Some(Cmd::CompositeBlur {
                                            off,
                                            cnt: 1,
                                            layer_id: scratch_id,
                                            blend: state.blend_mode,
                                        });
                                    }
                                }
                            }
                            // No scratch (transient budget exhausted) leaves the layer
                            // sharp rather than dropped.
                            if composite.is_none() {
                                let ndc = to_ndc(
                                    local_layer_rect.x,
                                    local_layer_rect.y,
                                    local_layer_rect.w,
                                    local_layer_rect.h,
                                    parent_width,
                                    parent_height,
                                );
                                if state.projective {
                                    let map = state.parent_transform.projective_matrix();
                                    let uv = uv_for_layer(&layer);
                                    if let Some(inst) = make_projective_instance(
                                        &map,
                                        layer_rect,
                                        parent_width,
                                        parent_height,
                                        [0.0, 0.0, uv.0, uv.1],
                                        group_color[3],
                                        [group_color[0], group_color[1], group_color[2]],
                                    ) && self
                                        .projective_ring
                                        .grow_to_fit(
                                            &self.device,
                                            encoder,
                                            std::mem::size_of::<ProjectiveInstance>() as u64,
                                        )
                                        .is_ok()
                                    {
                                        if let Ok(off) = self
                                            .projective_ring
                                            .alloc_write(&self.queue, bytemuck::bytes_of(&inst))
                                        {
                                            composite = Some(Cmd::CompositeProjective {
                                                off,
                                                cnt: 1,
                                                layer_id: *layer_id,
                                                blend: state.blend_mode,
                                            });
                                        }
                                    }
                                } else {
                                    let inst = GlyphInstance {
                                        xywh: [
                                            ndc[0] + ndc[2] * 0.5,
                                            ndc[1] + ndc[3] * 0.5,
                                            ndc[2],
                                            ndc[3],
                                        ],
                                        uv: [0.0, 1.0, 1.0, 0.0],
                                        color: group_color,
                                        fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                    };
                                    composite = self
                                        .glyph_color
                                        .upload(&self.device, &self.queue, encoder, &[inst])
                                        .map(|(off, cnt)| Cmd::CompositeLayer {
                                            off,
                                            cnt,
                                            layer_id: *layer_id,
                                            blend: state.blend_mode,
                                            color: group_color,
                                        });
                                }
                            }
                        }
                        if let Some(command) = composite {
                            if shadow_follows {
                                pending_layer_composite = Some(command);
                            } else {
                                current_pass.cmds.push(command);
                            }
                        }
                    }
                    SceneNode::Shadow {
                        rect,
                        radius,
                        elevation,
                        color,
                    } => {
                        let elev = elevation.0.max(0.0);
                        if elev <= 0.01 || color.3 == 0 {
                            continue;
                        }
                        if !rect.x.is_finite()
                            || !rect.y.is_finite()
                            || !rect.w.is_finite()
                            || !rect.h.is_finite()
                            || rect.w <= 0.0
                            || rect.h <= 0.0
                        {
                            continue;
                        }
                        let softness = 2.0 + 0.7 * elev;
                        let sigma_x = blur_sigma(softness * 1.25);
                        let sigma_y = blur_sigma(softness);
                        let pad_x = blur_pad(softness * 1.25);
                        let pad_y = blur_pad(softness);
                        let offset_y = blur_sigma(0.6 * elev);
                        let shadow_rect = repose_core::Rect {
                            x: rect.x,
                            y: rect.y + offset_y,
                            w: rect.w,
                            h: rect.h,
                        };
                        let quad_rect = repose_core::Rect {
                            x: shadow_rect.x - pad_x,
                            y: shadow_rect.y - pad_y,
                            w: shadow_rect.w + 2.0 * pad_x,
                            h: shadow_rect.h + 2.0 * pad_y,
                        };
                        let top_clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(affine_aabb(current_transform, &quad_rect), top_clip) {
                            continue;
                        }
                        flush_if_prim_changed!("shadow", &self.shadows);
                        let (ndc, fwd_mat) = rect_to_instance_ndc(
                            quad_rect,
                            current_transform,
                            current_target_size.0,
                            current_target_size.1,
                        );
                        let sx = current_transform.scale_x.abs();
                        let sy = current_transform.scale_y.abs();
                        let s_min = sx.min(sy);
                        let max_r = 0.5 * shadow_rect.w.min(shadow_rect.h);
                        let clamped_radii = radius.map(|r| r.0.clamp(0.0, max_r) * s_min);
                        batch.shadows.push(ShadowInstance {
                            xywh: ndc,
                            radii: clamped_radii,
                            color: color.to_linear(),
                            fwd_mat,
                            half_px: [shadow_rect.w * 0.5 * sx, shadow_rect.h * 0.5 * sy],
                            sigma_px: [(sigma_x * sx).max(1e-4), (sigma_y * sy).max(1e-4)],
                        });
                    }
                    SceneNode::CompositeShadow {
                        layer_id,
                        blur_px,
                        offset_px,
                        color,
                        shape_px,
                        spread_px,
                        inset,
                    } => {
                        let sigma = blur_sigma(blur_px.0);
                        let pad = blur_pad(blur_px.0);
                        let spread = spread_px.0;
                        let layer = self.layer_pool.get(layer_id).cloned();
                        if let Some(layer) = layer {
                            let layer_rect = repose_core::Rect {
                                x: layer.rect_px.0,
                                y: layer.rect_px.1,
                                w: layer.rect_px.2,
                                h: layer.rect_px.3,
                            };
                            let local_layer_rect = affine_aabb(
                                transform_stack.last().unwrap_or(&t_identity),
                                &layer_rect,
                            );
                            let spread_x = spread.max(-pad).max((1.0 - local_layer_rect.w) * 0.5);
                            let spread_y = spread.max(-pad).max((1.0 - local_layer_rect.h) * 0.5);
                            let sx = local_layer_rect.x + offset_px.0.0 - spread_x - pad;
                            let sy = local_layer_rect.y + offset_px.1.0 - spread_y - pad;
                            let sw = local_layer_rect.w + 2.0 * (spread_x + pad);
                            let sh = local_layer_rect.h + 2.0 * (spread_y + pad);
                            let top_clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                            if !visible(
                                repose_core::Rect {
                                    x: sx,
                                    y: sy,
                                    w: sw,
                                    h: sh,
                                },
                                top_clip,
                            ) || (*inset && !visible(local_layer_rect, top_clip))
                            {
                                flush_pending_layer!();
                                continue;
                            }
                            flush_batch!();
                            let shadow_color = color.to_linear();
                            let max_r = 0.5 * layer.rect_px.2.min(layer.rect_px.3).max(0.0);
                            let shape = shape_px.map(|r| r.0.clamp(0.0, max_r));
                            // Decal edges: a drop shadow's falloff lives outside the
                            // source's own bounds, so out-of-range taps must
                            // contribute nothing rather than clamp to the edge texel.
                            let scratch_id = self.emit_separable_blur(
                                *layer_id,
                                BLUR_SLOT_SHADOW,
                                [sigma, sigma],
                                (pad, pad),
                                (spread_x, spread_y),
                                1,
                                true,
                                shape,
                                &mut passes,
                                &mut current_pass,
                                &mut next_pass_id,
                                encoder,
                            );
                            if let Some(scratch_id) = scratch_id {
                                let ndc_tl = to_ndc(
                                    sx,
                                    sy,
                                    sw,
                                    sh,
                                    current_target_size.0,
                                    current_target_size.1,
                                );
                                let inst = BlurInstance {
                                    xywh: [
                                        ndc_tl[0] + ndc_tl[2] * 0.5,
                                        ndc_tl[1] + ndc_tl[3] * 0.5,
                                        ndc_tl[2],
                                        ndc_tl[3],
                                    ],
                                    uv: [0.0, 0.0, 1.0, 1.0],
                                    color: shadow_color,
                                    sigma_px: [sigma, sigma],
                                    fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                    axis: 1,
                                    edge_mode: 1,
                                    shape: [0.0; 4],
                                };
                                if let Some(off) = self.upload_blur_instance(&inst, encoder) {
                                    if *inset {
                                        // Inverted alpha is only meaningful inside
                                        // the silhouette, so clip to the unexpanded
                                        // layer shape for the duration of this draw.
                                        let inner = intersect(top_clip, local_layer_rect);
                                        let inner_scissor = to_scissor(
                                            &inner,
                                            current_target_size.0 as u32,
                                            current_target_size.1 as u32,
                                        );
                                        let outer_scissor = to_scissor(
                                            &top_clip,
                                            current_target_size.0 as u32,
                                            current_target_size.1 as u32,
                                        );
                                        if inner_scissor.2 > 0
                                            && inner_scissor.3 > 0
                                            && current_pass.active_scissor.is_some()
                                        {
                                            let clip_ndc = to_ndc(
                                                local_layer_rect.x,
                                                local_layer_rect.y,
                                                local_layer_rect.w,
                                                local_layer_rect.h,
                                                current_target_size.0,
                                                current_target_size.1,
                                            );
                                            let clip_inst = ClipInstance {
                                                xywh: [
                                                    clip_ndc[0] + clip_ndc[2] * 0.5,
                                                    clip_ndc[1] + clip_ndc[3] * 0.5,
                                                    clip_ndc[2],
                                                    clip_ndc[3],
                                                ],
                                                radii: shape,
                                                fwd_mat: [1.0, 0.0, 0.0, 1.0],
                                            };
                                            let bytes = bytemuck::bytes_of(&clip_inst);
                                            if self
                                                .clip_ring
                                                .grow_to_fit(
                                                    &self.device,
                                                    encoder,
                                                    bytes.len() as u64,
                                                )
                                                .is_ok()
                                                && let Ok(co) =
                                                    self.clip_ring.alloc_write(&self.queue, bytes)
                                            {
                                                let saved_scissor = current_pass.active_scissor;
                                                current_pass.cmds.push(Cmd::ClipPush {
                                                    off: co,
                                                    cnt: 1,
                                                    scissor: inner_scissor,
                                                    difference: false,
                                                    applied: true,
                                                });
                                                current_pass.active_scissor = Some(inner_scissor);
                                                current_pass.cmds.push(Cmd::CompositeShadow {
                                                    off,
                                                    cnt: 1,
                                                    layer_id: scratch_id,
                                                    spread_px: spread,
                                                    inset: true,
                                                });
                                                current_pass.cmds.push(Cmd::ClipPop {
                                                    off: co,
                                                    cnt: 1,
                                                    scissor: outer_scissor,
                                                    stencil_scissor: inner_scissor,
                                                    difference: false,
                                                    applied: true,
                                                });
                                                current_pass.active_scissor = saved_scissor;
                                            }
                                        }
                                    } else {
                                        current_pass.cmds.push(Cmd::CompositeShadow {
                                            off,
                                            cnt: 1,
                                            layer_id: scratch_id,
                                            spread_px: spread,
                                            inset: false,
                                        });
                                    }
                                }
                            }
                        }
                        flush_pending_layer!();
                    }
                    SceneNode::VectorMesh {
                        mesh,
                        transform,
                        paint,
                        clip: _,
                        blend,
                    } => {
                        let affine = combine_mesh_affine(current_transform, *transform);
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        if !visible(mesh_aabb(mesh, affine), clip) {
                            continue;
                        }
                        flush_batch!();
                        let needs_isolated = mesh_blend_needs_isolation(*blend, mesh, paint);
                        if needs_isolated {
                            let blend_scissor = to_scissor(
                                &scissor_stack.last().copied().unwrap_or(root_clip_rect),
                                current_target_size.0 as u32,
                                current_target_size.1 as u32,
                            );
                            self.emit_isolated_blend(
                                mesh.clone(),
                                *transform,
                                *paint,
                                *blend,
                                [1.0, 1.0, 1.0, 1.0],
                                ColorFilter::None,
                                current_transform,
                                &mut current_pass,
                                &active_clips,
                                &mut passes,
                                &mut flatten_id_head,
                                &mut next_pass_id,
                                &mut flatten_ids_used,
                                blend_scissor,
                                encoder,
                                fb_w,
                                fb_h,
                            );
                        } else {
                            let t_identity = Transform::identity();
                            let current_transform = transform_stack.last().unwrap_or(&t_identity);
                            self.emit_vector_mesh(
                                current_transform,
                                mesh,
                                *transform,
                                paint,
                                *blend,
                                &mut current_pass.cmds,
                            );
                        }
                    }
                    SceneNode::VectorMeshInstanced {
                        mesh,
                        transforms,
                        paint,
                        blend,
                    } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let t_identity = Transform::identity();
                        let current_transform = transform_stack.last().unwrap_or(&t_identity);
                        // Cull per placement: an off-screen instance contributes
                        // nothing and never reaches the instance buffer.
                        let live: Vec<[f32; 6]> = transforms
                            .iter()
                            .copied()
                            .filter(|transform| {
                                let affine = combine_mesh_affine(current_transform, *transform);
                                visible(mesh_aabb(mesh, affine), clip)
                            })
                            .collect();
                        if live.is_empty() {
                            continue;
                        }
                        flush_batch!();
                        if mesh_blend_needs_isolation(*blend, mesh, paint) {
                            // Each of these needs its own isolated source layer, so
                            // batching them would not save anything.
                            for transform in &live {
                                self.emit_vector_mesh(
                                    current_transform,
                                    mesh,
                                    *transform,
                                    paint,
                                    *blend,
                                    &mut current_pass.cmds,
                                );
                            }
                        } else {
                            self.emit_vector_mesh_affines(
                                current_transform,
                                mesh,
                                &live,
                                paint,
                                *blend,
                                &mut current_pass.cmds,
                            );
                        }
                    }
                    SceneNode::VectorOverlay { meshes } => {
                        let clip = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let has_visible = meshes.iter().any(|mesh| {
                            visible(mesh_aabb(mesh, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]), clip)
                        });
                        if !has_visible {
                            continue;
                        }
                        flush_batch!();
                        for (index, m) in meshes.iter().enumerate() {
                            if !visible(mesh_aabb(m, [1.0, 0.0, 0.0, 0.0, 1.0, 0.0]), clip) {
                                continue;
                            }
                            let Some(mesh_gpu) = self.upload_overlay_mesh(meshes, index) else {
                                continue;
                            };
                            let Some(uoff) = self.alloc_mesh_uniform(MeshUniform::identity())
                            else {
                                continue;
                            };
                            let Some((ioff, icnt)) = self.alloc_mesh_instances(&[IDENTITY_AFFINE])
                            else {
                                continue;
                            };
                            current_pass.cmds.push(Cmd::VectorOverlay {
                                mesh: mesh_gpu,
                                uoff,
                                ioff,
                                icnt,
                            });
                        }
                    }
                    SceneNode::PushVectorClip { mesh, op } => {
                        flush_batch!();
                        let difference = matches!(op, repose_core::ClipOp::Difference);
                        let t_identity = Transform::identity();
                        let current_transform = transform_stack.last().unwrap_or(&t_identity);
                        let affine =
                            combine_mesh_affine(current_transform, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                        let aabb = mesh_aabb(mesh, affine);
                        let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let next = if difference {
                            top
                        } else {
                            intersect(top, aabb)
                        };
                        scissor_stack.push(next);
                        let scissor = to_scissor(
                            &next,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        let has_inverse = active_clips.iter().any(ActiveClip::difference);
                        let mut blocked = current_pass.active_scissor.is_none() || has_inverse;
                        if has_inverse {
                            log::error!(
                                "unsupported clip nesting: a Difference clip cannot contain another vector clip"
                            );
                        }
                        let has_area = aabb.x.is_finite()
                            && aabb.y.is_finite()
                            && aabb.w.is_finite()
                            && aabb.h.is_finite()
                            && aabb.w > 0.0
                            && aabb.h > 0.0;
                        let mut applied = false;
                        let mut geometry = None;
                        let mut uoff = 0;
                        let mut ioff = 0;
                        let mut icnt = 0;
                        if !blocked
                            && has_area
                            && (if difference {
                                visible(aabb, top)
                            } else {
                                scissor.2 > 0 && scissor.3 > 0
                            })
                        {
                            if let Some(mesh_gpu) = self.upload_mesh_geometry(mesh)
                                && let Some(slot) = self.alloc_mesh_uniform(
                                    mesh_uniform_from_paint(&repose_core::PaintDesc::Solid),
                                )
                                && let Some((run_off, run_cnt)) =
                                    self.alloc_mesh_instances(&[affine])
                            {
                                geometry = Some(mesh_gpu.clone());
                                uoff = slot;
                                ioff = run_off;
                                icnt = run_cnt;
                                applied = true;
                                current_pass.cmds.push(Cmd::VectorClipPush {
                                    mesh: mesh_gpu,
                                    uoff,
                                    ioff,
                                    icnt,
                                    scissor,
                                    difference,
                                    applied,
                                });
                            } else {
                                blocked = !difference;
                            }
                        } else if !difference {
                            blocked = true;
                        }
                        current_pass.active_scissor = if blocked {
                            None
                        } else {
                            (scissor.2 > 0 && scissor.3 > 0).then_some(scissor)
                        };
                        active_clips.push(ActiveClip::Vector {
                            mesh: geometry,
                            source: mesh.clone(),
                            uoff,
                            ioff,
                            icnt,
                            affine,
                            scissor,
                            difference,
                            applied,
                            blocked,
                        });
                    }
                    SceneNode::PopVectorClip => {
                        flush_batch!();
                        if scissor_stack.is_empty() || active_clips.is_empty() {
                            log::error!("PopVectorClip does not match an active clip");
                        } else {
                            scissor_stack.pop();
                        }
                        let clip = active_clips.pop();
                        let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let scissor = to_scissor(
                            &top,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        current_pass.active_scissor =
                            (scissor.2 > 0 && scissor.3 > 0).then_some(scissor);
                        match clip {
                            Some(ActiveClip::Vector {
                                mesh: Some(mesh),
                                uoff,
                                ioff,
                                icnt,
                                scissor: stencil_scissor,
                                difference,
                                applied,
                                ..
                            }) if applied && mesh.vertex_count > 0 && mesh.index_count > 0 => {
                                current_pass.cmds.push(Cmd::VectorClipPop {
                                    mesh,
                                    uoff,
                                    ioff,
                                    icnt,
                                    scissor,
                                    stencil_scissor,
                                    difference,
                                    applied: true,
                                });
                            }
                            Some(ActiveClip::Rect { .. }) => {
                                log::error!("PopVectorClip matched a rounded-rect clip");
                            }
                            None => {}
                            _ => {}
                        }
                    }
                    SceneNode::Callback { rect, payload } => {
                        let t = transform_stack
                            .last()
                            .copied()
                            .unwrap_or(Transform::identity());
                        let transformed = affine_aabb(&t, rect);
                        let top = scissor_stack.last().copied().unwrap_or(root_clip_rect);
                        let clip_rect = intersect(transformed, top);
                        let scissor = to_scissor(
                            &clip_rect,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        let restore_scissor = to_scissor(
                            &top,
                            current_target_size.0 as u32,
                            current_target_size.1 as u32,
                        );
                        if current_pass.active_scissor.is_none()
                            || !visible(transformed, top)
                            || scissor.2 == 0
                            || scissor.3 == 0
                        {
                            continue;
                        }
                        flush_batch!();
                        current_pass.cmds.push(Cmd::Callback {
                            rect: transformed,
                            clip_rect,
                            scissor,
                            restore_scissor,
                            callback_id: Arc::as_ptr(payload) as *const () as usize,
                            payload: payload.clone(),
                        });
                    }
                    _ => {}
                }
            }

            flush_pending_layer!();
            flush_batch!();
            passes.push(current_pass);

            if !shape_stops.is_empty() {
                let rows = shape_stops.len().min(MAX_SHAPE_GRADIENT_TABLES as usize) as u32;
                let mut pixels =
                    Vec::with_capacity((rows as usize) * (SHAPE_STOPS_TEXELS as usize) * 4);
                for table in shape_stops.iter().take(rows as usize) {
                    for texel in table.texels {
                        pixels.extend_from_slice(&texel);
                    }
                }
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.shape_stops_tex,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytemuck::cast_slice(&pixels),
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(SHAPE_STOPS_TEXELS * 4 * 4),
                        rows_per_image: Some(MAX_SHAPE_GRADIENT_TABLES),
                    },
                    wgpu::Extent3d {
                        width: SHAPE_STOPS_TEXELS,
                        height: rows,
                        depth_or_array_layers: 1,
                    },
                );
            }

            let retainable = passes.iter().all(|pass| {
                pass.target == PassTarget::Surface
                    && pass
                        .cmds
                        .iter()
                        .all(|cmd| !matches!(cmd, Cmd::Callback { .. } | Cmd::ImageNv12 { .. }))
            });
            self.retained_passes =
                (retainable && self.scene_generation_set).then_some((retained_key, passes.clone()));
            false
        };

        self.flush_atlas_writes();

        self.last_render_stats = RenderStats {
            scene_nodes: scene.nodes.len(),
            passes: passes.len(),
            cmds: passes.iter().map(|pass| pass.cmds.len()).sum(),
            uploaded_bytes: if retained_hit {
                0
            } else {
                self.uploaded_bytes_now()
            },
            build_ms: (web_time::Instant::now() - stats_start).as_secs_f32() * 1000.0,
            present_ms: self.last_render_stats.present_ms,
            retained: retained_hit,
        };

        {
            let mut seen: Vec<usize> = Vec::new();
            let mut prepare_list: Vec<(usize, Arc<Callback>)> = Vec::new();
            for pass in &passes {
                for command in &pass.cmds {
                    if let Cmd::Callback { payload, .. } = command
                        && payload.downcast_ref::<Callback>().is_some()
                    {
                        let ptr = Arc::as_ptr(payload) as *const () as usize;
                        if !seen.contains(&ptr) {
                            seen.push(ptr);
                            if let Ok(cb_arc) = payload.clone().downcast::<Callback>() {
                                prepare_list.push((ptr, cb_arc));
                            }
                        }
                    }
                }
            }
            if !prepare_list.is_empty() {
                let mut callback_targets: HashMap<usize, Vec<(PassTarget, ScreenDescriptor)>> =
                    HashMap::new();
                for pass in &passes {
                    let (size, target_format, sample_count) = match pass.target {
                        PassTarget::Surface => (
                            [self.output_width, self.output_height],
                            if self.working_space {
                                wgpu::TextureFormat::Rgba16Float
                            } else {
                                self.output_format
                            },
                            self.active_surface_msaa_samples(),
                        ),
                        PassTarget::Layer(layer_id) => {
                            let layer = self.layer_pool.get(&layer_id);
                            (
                                layer.map_or([self.output_width, self.output_height], |layer| {
                                    [layer.width, layer.height]
                                }),
                                self.layer_target_format(),
                                1,
                            )
                        }
                    };
                    for command in &pass.cmds {
                        if let Cmd::Callback { payload, .. } = command {
                            let descriptor = ScreenDescriptor {
                                size_in_pixels: size,
                                pixels_per_point: self.pixels_per_point,
                                target_format,
                                sample_count,
                            };
                            let targets = callback_targets
                                .entry(Arc::as_ptr(payload) as *const () as usize)
                                .or_default();
                            if !targets.iter().any(|(target, target_desc)| {
                                *target == pass.target
                                    && target_desc.target_format == descriptor.target_format
                                    && target_desc.sample_count == descriptor.sample_count
                            }) {
                                targets.push((pass.target, descriptor));
                            }
                        }
                    }
                }

                let default_descriptor = ScreenDescriptor {
                    size_in_pixels: [self.output_width, self.output_height],
                    pixels_per_point: self.pixels_per_point,
                    target_format: if self.working_space {
                        wgpu::TextureFormat::Rgba16Float
                    } else {
                        self.output_format
                    },
                    sample_count: self.active_surface_msaa_samples(),
                };
                let default_descriptors = [(PassTarget::Surface, default_descriptor)];
                let mut prepare_encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("callback prepare"),
                        });
                let mut finish_encoder =
                    self.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("callback finish prepare"),
                        });
                let mut active_callback_scopes = HashSet::new();
                for (key, cb) in &prepare_list {
                    let descriptors = callback_targets
                        .get(key)
                        .map(Vec::as_slice)
                        .unwrap_or(&default_descriptors);
                    for &(target, screen_desc) in descriptors {
                        let scope = callback_scope_key(cb, *key, target, &screen_desc);
                        active_callback_scopes.insert(scope.clone());
                        if !scope.callback.reusable
                            && self
                                .callback_scope_payloads
                                .get(&scope)
                                .is_some_and(|payload| payload.upgrade().is_none())
                        {
                            self.remove_callback_scope(&scope);
                        }
                        let payload: Weak<Callback> = Arc::downgrade(cb);
                        self.callback_scope_payloads.insert(scope, payload);
                    }
                }
                let mut prepare_buffers = Vec::new();
                let mut finish_buffers = Vec::new();
                for (key, cb) in &prepare_list {
                    let descriptors = callback_targets
                        .get(key)
                        .map(Vec::as_slice)
                        .unwrap_or(&default_descriptors);
                    for &(target, screen_desc) in descriptors {
                        let scope = callback_scope_key(cb, *key, target, &screen_desc);
                        self.touch_callback_scope(scope.clone());
                        if !self.callback_scoped_resources.contains_key(&scope)
                            && self.callback_scoped_resources.len() >= MAX_CALLBACK_SCOPES
                        {
                            self.evict_callback_scope(&active_callback_scopes);
                        }
                        let resources = self.callback_scoped_resources.entry(scope).or_default();
                        // The renderer publishes the device's downlevel
                        // capabilities on its base resources; seed every
                        // callback bucket with a clone so `prepare` sees
                        // them.
                        if !resources.contains::<wgpu::DownlevelCapabilities>()
                            && let Some(capabilities) =
                                self.callback_resources.get::<wgpu::DownlevelCapabilities>()
                        {
                            resources.insert(capabilities.clone());
                        }
                        prepare_buffers.extend(cb.0.prepare(
                            &self.device,
                            &self.queue,
                            &mut prepare_encoder,
                            &screen_desc,
                            resources,
                        ));
                    }
                }
                for (key, cb) in &prepare_list {
                    let descriptors = callback_targets
                        .get(key)
                        .map(Vec::as_slice)
                        .unwrap_or(&default_descriptors);
                    for &(target, screen_desc) in descriptors {
                        let scope = callback_scope_key(cb, *key, target, &screen_desc);
                        self.touch_callback_scope(scope.clone());
                        if let Some(resources) = self.callback_scoped_resources.get_mut(&scope) {
                            finish_buffers.extend(cb.0.finish_prepare(
                                &self.device,
                                &self.queue,
                                &mut finish_encoder,
                                &screen_desc,
                                resources,
                            ));
                        }
                    }
                }
                let mut callback_buffers =
                    Vec::with_capacity(2 + prepare_buffers.len() + finish_buffers.len());
                callback_buffers.push(prepare_encoder.finish());
                callback_buffers.extend(prepare_buffers);
                callback_buffers.push(finish_encoder.finish());
                callback_buffers.extend(finish_buffers);
                self.queue.submit(callback_buffers);
            }
        }

        let globals_bytes = std::mem::size_of::<Globals>() as u64;
        if !self.ensure_globals_staging(passes.len()) {
            return;
        }
        for (i, pass) in passes.iter().enumerate() {
            let (target_w, target_h) = match pass.target {
                PassTarget::Surface => (fb_w, fb_h),
                PassTarget::Layer(layer_id) => {
                    let lt = self.layer_pool.get(&layer_id);
                    (
                        lt.map_or(fb_w, |l| l.width as f32),
                        lt.map_or(fb_h, |l| l.height as f32),
                    )
                }
            };
            self.queue.write_buffer(
                &self.globals_staging,
                (i as u64) * globals_bytes,
                bytemuck::bytes_of(&make_globals(target_w, target_h)),
            );
        }

        let bind_mask = self.atlas_mask_bind.clone();
        let bind_color = self.atlas_color_bind.clone();
        let bind_lcd = self.atlas_lcd.as_ref().map(|(_, bind)| bind.clone());
        let mut clip_depth: u32 = 0;
        let mut clip_depth_stack: Vec<u32> = Vec::new();

        let snapshot_source = target_texture.cloned();
        let last_surface_pass = passes
            .iter()
            .rposition(|pass| matches!(pass.target, PassTarget::Surface));
        for (pass_index, pass) in std::mem::take(&mut passes).into_iter().enumerate() {
            // Populate backdrop snapshots for blends composited in this
            // pass: copy the parent target region into the snapshot
            // texture. Passes execute in order, so the parent holds the
            // true backdrop. Surface parents need the target texture (no
            // swapchain sampling mid-frame); layer parents copy from the
            // pool. Either way the region is parent-target pixels. Copies
            // for other passes stay queued (`remaining`).
            let needs_snapshot = pass
                .cmds
                .iter()
                .any(|c| matches!(c, Cmd::BlendLayer { .. }));
            if needs_snapshot {
                let copies = std::mem::take(&mut self.blend_copies);
                let has_surface_copy = copies.iter().any(|copy| copy.target == PassTarget::Surface);
                let mut resolved_surface = None;
                if has_surface_copy
                    && !self.working_space
                    && let (Some(msaa_view), Some(resolve_view)) =
                        (self.msaa_view.as_ref(), self.surface_resolve_view.as_ref())
                {
                    let resolve_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("surface blend resolve"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: msaa_view,
                            resolve_target: Some(resolve_view),
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                            depth_slice: None,
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    });
                    drop(resolve_pass);
                    resolved_surface = self.surface_resolve_tex.clone();
                }
                let mut remaining = Vec::with_capacity(copies.len());
                for copy in copies {
                    if copy.pass_id != pass.id {
                        remaining.push(copy);
                        continue;
                    }
                    let BlendCopy {
                        blend_id,
                        target,
                        region,
                        ..
                    } = copy;
                    let (src_tex, tw, th) = match target {
                        PassTarget::Layer(parent_id) => match self.layer_pool.get(&parent_id) {
                            Some(lt) => (lt.texture.clone(), lt.width, lt.height),
                            None => continue,
                        },
                        PassTarget::Surface => {
                            let texture = if self.working_space {
                                self.ws_tex.clone()
                            } else if self.msaa_view.is_some() {
                                resolved_surface.clone()
                            } else {
                                snapshot_source.clone()
                            };
                            match texture {
                                Some(texture) => (texture, self.output_width, self.output_height),
                                None => {
                                    self.remove_blend_snapshot(blend_id);
                                    continue;
                                }
                            }
                        }
                    };
                    let Some(dst_tex) = self.blend_snapshot_texture(blend_id) else {
                        continue;
                    };
                    if !src_tex.usage().contains(wgpu::TextureUsages::COPY_SRC)
                        || !dst_tex.usage().contains(wgpu::TextureUsages::COPY_DST)
                    {
                        self.remove_blend_snapshot(blend_id);
                        continue;
                    }
                    let Some((sx, sy, cw, ch)) = checked_copy_region(region, tw, th) else {
                        self.remove_blend_snapshot(blend_id);
                        continue;
                    };
                    encoder.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &src_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x: sx, y: sy, z: 0 },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: &dst_tex,
                            mip_level: 0,
                            origin: wgpu::Origin3d::ZERO,
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: cw,
                            height: ch,
                            depth_or_array_layers: 1,
                        },
                    );
                }
                self.blend_copies = remaining;
            }
            let (color_view, resolve_target, depth_stencil_view, is_layer, working_target) =
                match pass.target {
                    PassTarget::Surface => {
                        let swap_view = target_view.clone();
                        let use_ws = self.working_space && self.ws_view.is_some();
                        let (color, resolve) = if use_ws {
                            let ws_view = self.ws_view.as_ref().unwrap();
                            if let Some(msaa_view) = &self.ws_msaa_view {
                                (msaa_view.clone(), Some(ws_view.clone()))
                            } else {
                                (ws_view.clone(), None)
                            }
                        } else if let Some(msaa_view) = &self.msaa_view {
                            // Resolve once per frame. Graphics layers split the
                            // surface into several passes that all accumulate into
                            // the same multisampled attachment, so only the last
                            // one can contribute to the presented image.
                            let resolve =
                                (Some(pass_index) == last_surface_pass).then(|| swap_view.clone());
                            (msaa_view.clone(), resolve)
                        } else {
                            (swap_view, None)
                        };
                        (
                            color,
                            resolve,
                            self.depth_stencil_view.clone(),
                            false,
                            use_ws,
                        )
                    }
                    PassTarget::Layer(layer_id) => {
                        if let Some(lt) = self.layer_pool.get(&layer_id) {
                            (
                                lt.view.clone(),
                                None,
                                lt.depth_stencil_view.clone(),
                                true,
                                false,
                            )
                        } else {
                            log::warn!("missing layer target {layer_id}");
                            continue;
                        }
                    }
                };

            encoder.copy_buffer_to_buffer(
                &self.globals_staging,
                (pass_index as u64) * globals_bytes,
                &self.globals_buf,
                0,
                globals_bytes,
            );

            if is_layer {
                clip_depth_stack.push(clip_depth);
                clip_depth = 0;
            }

            let (tw, th) = match pass.target {
                PassTarget::Surface => (self.output_width, self.output_height),
                PassTarget::Layer(layer_id) => self
                    .layer_pool
                    .get(&layer_id)
                    .map(|l| (l.width, l.height))
                    .unwrap_or((self.output_width, self.output_height)),
            };
            let initial_scissor = clamp_scissor(
                pass.initial_scissor.0,
                pass.initial_scissor.1,
                pass.initial_scissor.2,
                pass.initial_scissor.3,
                tw,
                th,
            );
            let mut active_scissor = pass
                .active_scissor
                .map(|scissor| clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th));
            if active_scissor.is_some_and(|scissor| scissor.2 == 0 || scissor.3 == 0) {
                active_scissor = None;
            }

            let pipes: &Pipelines = if is_layer {
                if self.working_space {
                    &self.working_space_layer_pipes
                } else {
                    &self.layer_pipes
                }
            } else if working_target {
                &self.working_space_pipes
            } else {
                &self.surface_pipes
            };

            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &color_view,
                    resolve_target: resolve_target.as_ref(),
                    ops: wgpu::Operations {
                        load: match pass.clear_color {
                            Some(c) => wgpu::LoadOp::Clear(wgpu::Color {
                                r: c[0] as f64,
                                g: c[1] as f64,
                                b: c[2] as f64,
                                a: c[3] as f64,
                            }),
                            None => wgpu::LoadOp::Load,
                        },
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_stencil_view,
                    depth_ops: None,
                    stencil_ops: Some(wgpu::Operations {
                        load: if pass.clear_color.is_some() {
                            wgpu::LoadOp::Clear(STENCIL_BASE)
                        } else {
                            wgpu::LoadOp::Load
                        },
                        store: wgpu::StoreOp::Store,
                    }),
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            rpass.set_bind_group(0, &self.globals_bind, &[]);
            rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
            let initial_draw_scissor = if initial_scissor.2 == 0 || initial_scissor.3 == 0 {
                (0, 0, 1, 1)
            } else {
                initial_scissor
            };
            rpass.set_scissor_rect(
                initial_draw_scissor.0,
                initial_draw_scissor.1,
                initial_draw_scissor.2,
                initial_draw_scissor.3,
            );

            macro_rules! draw_simple {
                ($pipeline:expr, $ring:expr, $inst:ty, $off:ident, $n:ident) => {{
                    rpass.set_pipeline($pipeline);
                    rpass.set_bind_group(1, &self.shape_stops_bind, &[]);
                    let bytes = ($n as u64) * std::mem::size_of::<$inst>() as u64;
                    rpass.set_vertex_buffer(0, $ring.buf.slice($off..$off + bytes));
                    rpass.draw(0..6, 0..$n);
                }};
            }

            macro_rules! draw_with_bind {
                ($pipeline:expr, $ring:expr, $inst:ty, $bind:expr, $off:ident, $n:ident) => {{
                    rpass.set_pipeline($pipeline);
                    rpass.set_bind_group(1, $bind, &[]);
                    let bytes = ($n as u64) * std::mem::size_of::<$inst>() as u64;
                    rpass.set_vertex_buffer(0, $ring.buf.slice($off..$off + bytes));
                    rpass.draw(0..6, 0..$n);
                }};
            }

            macro_rules! draw_indexed_mesh {
                ($pipeline:expr, $uoff:ident, $mesh:ident, $ioff:ident, $icnt:ident) => {{
                    rpass.set_pipeline($pipeline);
                    rpass.set_bind_group(1, &self.mesh_bind, &[$uoff as u32]);
                    let vbytes =
                        ($mesh.vertex_count as u64) * std::mem::size_of::<MeshVertex>() as u64;
                    rpass.set_vertex_buffer(0, $mesh.vertices.slice(0..vbytes));
                    let ibytes = ($mesh.index_count as u64) * std::mem::size_of::<u32>() as u64;
                    rpass.set_index_buffer(
                        $mesh.indices.slice(0..ibytes),
                        wgpu::IndexFormat::Uint32,
                    );
                    let ibytes = ($icnt as u64) * std::mem::size_of::<MeshInstance>() as u64;
                    rpass.set_vertex_buffer(1, self.mesh_instance_buf.slice($ioff..$ioff + ibytes));
                    rpass.draw_indexed(0..$mesh.index_count, 0, 0..$icnt);
                }};
            }

            for cmd in pass.cmds {
                if active_scissor.is_none()
                    && !matches!(
                        &cmd,
                        Cmd::ClipPush { .. }
                            | Cmd::ClipPop { .. }
                            | Cmd::VectorClipPush { .. }
                            | Cmd::VectorClipPop { .. }
                    )
                {
                    continue;
                }
                match cmd {
                    Cmd::ClipPush {
                        off,
                        cnt: n,
                        scissor,
                        difference,
                        applied,
                    } => {
                        let scissor =
                            clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th);
                        let usable = applied && scissor.2 > 0 && scissor.3 > 0;
                        if usable {
                            rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            active_scissor = Some(scissor);
                            rpass.set_pipeline(if difference {
                                &pipes.clip_dec
                            } else {
                                &pipes.clip_bin
                            });

                            let bytes = (n as u64) * std::mem::size_of::<ClipInstance>() as u64;
                            rpass.set_vertex_buffer(0, self.clip_ring.buf.slice(off..off + bytes));
                            rpass.draw(0..6, 0..n);
                            if !difference {
                                clip_depth = (clip_depth + 1).min(STENCIL_MAX_DEPTH);
                            }
                        } else {
                            active_scissor = None;
                        }
                        rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                    }

                    Cmd::ClipPop {
                        off,
                        cnt: n,
                        scissor,
                        stencil_scissor,
                        difference,
                        applied,
                    } => {
                        let scissor =
                            clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th);
                        let dec = clamp_scissor(
                            stencil_scissor.0,
                            stencil_scissor.1,
                            stencil_scissor.2,
                            stencil_scissor.3,
                            tw,
                            th,
                        );
                        if scissor.2 > 0 && scissor.3 > 0 {
                            rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            active_scissor = Some(scissor);
                        } else {
                            active_scissor = None;
                        }
                        if applied && n > 0 && dec.2 > 0 && dec.3 > 0 {
                            rpass.set_scissor_rect(dec.0, dec.1, dec.2, dec.3);
                            rpass.set_pipeline(if difference {
                                &pipes.clip_bin
                            } else {
                                &pipes.clip_dec
                            });
                            let bytes = (n as u64) * std::mem::size_of::<ClipInstance>() as u64;
                            rpass.set_vertex_buffer(0, self.clip_ring.buf.slice(off..off + bytes));
                            rpass.draw(0..6, 0..n);
                            if scissor.2 > 0 && scissor.3 > 0 {
                                rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            }
                            if !difference {
                                clip_depth = clip_depth.saturating_sub(1);
                            }
                        }
                        rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                    }

                    Cmd::Rect { off, cnt: n } => {
                        draw_simple!(&pipes.rects, self.rects.ring, RectInstance, off, n);
                    }

                    Cmd::Border { off, cnt: n } => {
                        draw_simple!(&pipes.borders, self.borders.ring, BorderInstance, off, n);
                    }

                    Cmd::GlyphsMask {
                        off,
                        cnt: n,
                        linear,
                        lcd,
                    } => {
                        let (pipeline, bind) = if lcd {
                            let (Some(pipeline), Some(bind)) = (&pipes.text_lcd, &bind_lcd) else {
                                continue;
                            };
                            (pipeline, bind)
                        } else {
                            (&pipes.text_mask, bind_mask.select(linear))
                        };
                        draw_with_bind!(
                            pipeline,
                            self.glyph_mask.ring,
                            GlyphInstance,
                            bind,
                            off,
                            n
                        );
                    }

                    Cmd::GlyphsColor {
                        off,
                        cnt: n,
                        linear,
                    } => {
                        draw_with_bind!(
                            &pipes.text_color,
                            self.glyph_color.ring,
                            GlyphInstance,
                            bind_color.select(linear),
                            off,
                            n
                        );
                    }

                    Cmd::GlyphsVector { off, cnt: n } => {
                        if let Some(slug_pipe) = pipes.slug.as_ref() {
                            rpass.set_pipeline(slug_pipe);
                            let bytes = (n as u64) * std::mem::size_of::<slug::TessVertex>() as u64;
                            rpass.set_vertex_buffer(0, self.slug_ring.buf.slice(off..off + bytes));
                            rpass.draw(0..n, 0..1);
                        }
                    }

                    Cmd::ImageRgba {
                        off,
                        cnt: n,
                        handle,
                        filter,
                        tile,
                        blend,
                    } => {
                        if let Some(image) = self.images.get_mut(&handle) {
                            let last_used_frame = match image {
                                ImageTex::Rgba {
                                    last_used_frame, ..
                                }
                                | ImageTex::User {
                                    last_used_frame, ..
                                }
                                | ImageTex::External {
                                    last_used_frame, ..
                                }
                                | ImageTex::Nv12 {
                                    last_used_frame, ..
                                } => last_used_frame,
                            };
                            *last_used_frame = self.frame_index;
                        }
                        let bind_opt = match self.images.get(&handle) {
                            Some(ImageTex::Rgba { binds, .. }) => Some(binds.get(filter, tile)),
                            Some(ImageTex::User { binds, .. }) => Some(binds.get(filter, tile)),
                            Some(ImageTex::External { binds, .. }) => Some(binds.get(filter, tile)),
                            _ => None,
                        };
                        if let Some(bind) = bind_opt {
                            let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend)
                            {
                                Some(index) => &pipes.image_blends[index],
                                None => &pipes.image_rgba,
                            };
                            draw_with_bind!(
                                pipe,
                                self.glyph_color.ring,
                                GlyphInstance,
                                bind,
                                off,
                                n
                            );
                        }
                    }
                    Cmd::Coverage {
                        off,
                        cnt: n,
                        handle,
                    } => {
                        if let Some(tile) = self.coverages.get_mut(&handle) {
                            tile.last_used_frame = self.frame_index;
                        }
                        if let Some(tile) = self.coverages.get(&handle) {
                            draw_with_bind!(
                                &pipes.coverage,
                                self.glyph_color.ring,
                                GlyphInstance,
                                &tile.bind,
                                off,
                                n
                            );
                        }
                    }

                    Cmd::ImageNv12 {
                        off,
                        cnt: n,
                        handle,
                        filter,
                        blend,
                    } => {
                        if let Some(image) = self.images.get_mut(&handle) {
                            let last_used_frame = match image {
                                ImageTex::Rgba {
                                    last_used_frame, ..
                                }
                                | ImageTex::User {
                                    last_used_frame, ..
                                }
                                | ImageTex::External {
                                    last_used_frame, ..
                                }
                                | ImageTex::Nv12 {
                                    last_used_frame, ..
                                } => last_used_frame,
                            };
                            *last_used_frame = self.frame_index;
                        }
                        if let Some(ImageTex::Nv12 { binds, .. }) = self.images.get(&handle) {
                            let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend)
                            {
                                Some(index) => &pipes.image_nv12_blends[index],
                                None => &pipes.image_nv12,
                            };
                            draw_with_bind!(
                                pipe,
                                self.nv12.ring,
                                Nv12Instance,
                                binds.get(filter, false),
                                off,
                                n
                            );
                        }
                    }

                    Cmd::Ellipse { off, cnt: n } => {
                        draw_simple!(&pipes.ellipses, self.ellipses.ring, EllipseInstance, off, n);
                    }

                    Cmd::EllipseBorder { off, cnt: n } => {
                        draw_simple!(
                            &pipes.ellipse_borders,
                            self.ellipse_borders.ring,
                            EllipseBorderInstance,
                            off,
                            n
                        );
                    }

                    Cmd::Arc { off, cnt: n } => {
                        draw_simple!(&pipes.arcs, self.arcs.ring, ArcInstance, off, n);
                    }

                    Cmd::Shadow { off, cnt: n } => {
                        draw_simple!(&pipes.shadows, self.shadows.ring, ShadowInstance, off, n);
                    }

                    Cmd::CompositeLayer {
                        off,
                        cnt: n,
                        layer_id,
                        blend,
                        color: _,
                    } => {
                        if let Some(lt) = self.layer_pool.get(&layer_id).cloned() {
                            let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend)
                            {
                                Some(index) => &pipes.image_blends[index],
                                None => &pipes.image_rgba,
                            };
                            draw_with_bind!(
                                pipe,
                                self.glyph_color.ring,
                                GlyphInstance,
                                &lt.bind,
                                off,
                                n
                            );
                        }
                    }
                    Cmd::CompositeShadow {
                        off,
                        cnt: n,
                        layer_id,
                        spread_px: _,
                        inset,
                    } => {
                        if let Some(lt) = self.layer_pool.get(&layer_id).cloned() {
                            draw_with_bind!(
                                if inset {
                                    &pipes.inset_shadow
                                } else {
                                    &pipes.blur
                                },
                                self.blur_ring,
                                BlurInstance,
                                &lt.bind_linear,
                                off,
                                n
                            );
                        }
                    }
                    Cmd::CompositeBlur {
                        off,
                        cnt: n,
                        layer_id,
                        blend,
                    } => {
                        if let Some(lt) = self.layer_pool.get(&layer_id).cloned() {
                            let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend)
                            {
                                Some(index) => &pipes.blur_content_blends[index],
                                None => &pipes.blur_content,
                            };
                            draw_with_bind!(
                                pipe,
                                self.blur_ring,
                                BlurInstance,
                                &lt.bind_linear,
                                off,
                                n
                            );
                        }
                    }
                    Cmd::CompositeProjective {
                        off,
                        cnt: n,
                        layer_id,
                        blend,
                    } => {
                        if let Some(lt) = self.layer_pool.get(&layer_id).cloned() {
                            // The layer texture is sampled with the rgba
                            // (non-linear-filter) binding, like the sharp
                            // composite path.
                            let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend)
                            {
                                Some(index) => &pipes.projective_blends[index],
                                None => &pipes.projective_layer,
                            };
                            draw_with_bind!(
                                pipe,
                                self.projective_ring,
                                ProjectiveInstance,
                                &lt.bind,
                                off,
                                n
                            );
                        }
                    }

                    Cmd::BlendLayer {
                        off,
                        cnt: n,
                        src_layer,
                        dst_layer,
                        parent,
                        scissor,
                    } => {
                        let src = self.layer_pool.get(&src_layer).cloned();
                        // Backdrop is the snapshot copied from the parent
                        // target before this pass opened (a texture cannot be
                        // sampled mid-pass while bound as a render target).
                        // A missing snapshot (surface parent without texture,
                        // evicted layer) skips the draw: the mesh vanishes
                        // rather than misrendering.
                        let dst = dst_layer.and_then(|id| self.blend_snapshots.get(&id).cloned());
                        let in_parent = match parent {
                            PassTarget::Surface => !is_layer,
                            PassTarget::Layer(id) => {
                                matches!(pass.target, PassTarget::Layer(pid) if pid == id)
                            }
                        };
                        if let (Some(src_lt), Some(dst_snap)) = (src, dst)
                            && in_parent
                        {
                            let bytes = (n as u64) * std::mem::size_of::<BlendInstance>() as u64;
                            rpass.set_pipeline(&pipes.blend_layer);
                            let scissor =
                                clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th);
                            if scissor.2 > 0 && scissor.3 > 0 {
                                rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                                rpass.set_bind_group(0, &self.globals_bind, &[]);
                                rpass.set_bind_group(1, &src_lt.bind, &[]);
                                rpass.set_bind_group(2, &dst_snap.bind, &[]);
                                rpass.set_vertex_buffer(
                                    0,
                                    self.blend_ring.buf.slice(off..off + bytes),
                                );
                                rpass.draw(0..6, 0..n);
                                let restore = active_scissor.unwrap_or((0, 0, tw, th));
                                rpass.set_scissor_rect(restore.0, restore.1, restore.2, restore.3);
                            }
                        }
                    }

                    Cmd::VectorMesh {
                        mesh,
                        uoff,
                        ioff,
                        icnt,
                        blend,
                    } => {
                        let pipe = match FIXED_FUNCTION_BLENDS.iter().position(|m| *m == blend) {
                            Some(index) => &pipes.mesh_blends[index],
                            None => &pipes.mesh,
                        };
                        draw_indexed_mesh!(pipe, uoff, mesh, ioff, icnt);
                    }

                    Cmd::VectorOverlay {
                        mesh,
                        uoff,
                        ioff,
                        icnt,
                    } => {
                        rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                        draw_indexed_mesh!(&pipes.mesh_overlay, uoff, mesh, ioff, icnt);
                    }

                    Cmd::VectorClipPush {
                        mesh,
                        uoff,
                        ioff,
                        icnt,
                        scissor,
                        difference,
                        applied,
                    } => {
                        let scissor =
                            clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th);
                        let usable = applied && scissor.2 > 0 && scissor.3 > 0;
                        if usable {
                            rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            active_scissor = Some(scissor);
                            let pipe = if difference {
                                &pipes.mesh_clip_dec
                            } else {
                                &pipes.mesh_clip_inc
                            };
                            draw_indexed_mesh!(pipe, uoff, mesh, ioff, icnt);
                            if !difference {
                                clip_depth = (clip_depth + 1).min(STENCIL_MAX_DEPTH);
                            }
                        } else {
                            active_scissor = None;
                        }
                        rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                    }

                    Cmd::VectorClipPop {
                        mesh,
                        uoff,
                        ioff,
                        icnt,
                        scissor,
                        stencil_scissor,
                        difference,
                        applied,
                    } => {
                        let scissor =
                            clamp_scissor(scissor.0, scissor.1, scissor.2, scissor.3, tw, th);
                        let dec = clamp_scissor(
                            stencil_scissor.0,
                            stencil_scissor.1,
                            stencil_scissor.2,
                            stencil_scissor.3,
                            tw,
                            th,
                        );
                        if scissor.2 > 0 && scissor.3 > 0 {
                            rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            active_scissor = Some(scissor);
                        } else {
                            active_scissor = None;
                        }
                        if applied && dec.2 > 0 && dec.3 > 0 {
                            rpass.set_scissor_rect(dec.0, dec.1, dec.2, dec.3);
                            let pipe = if difference {
                                &pipes.mesh_clip_inc
                            } else {
                                &pipes.mesh_clip_dec
                            };
                            draw_indexed_mesh!(pipe, uoff, mesh, ioff, icnt);
                            if scissor.2 > 0 && scissor.3 > 0 {
                                rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                            }
                            if !difference {
                                clip_depth = clip_depth.saturating_sub(1);
                            }
                        }
                        rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                    }

                    Cmd::Callback {
                        rect,
                        clip_rect,
                        scissor,
                        restore_scissor,
                        callback_id,
                        payload,
                    } => {
                        if let Some(cb) = payload.downcast_ref::<Callback>() {
                            // Round INWARD. A callback may only paint inside its
                            // own rect, and a fullscreen pass draws a single
                            // clip-space quad spanning twice the viewport, so an
                            // outward-rounded viewport overshot the rect and the
                            // outward-rounded scissor let that overshoot through.
                            let vp_x = rect.x.ceil().max(0.0);
                            let vp_y = rect.y.ceil().max(0.0);
                            let vp_w = ((rect.x + rect.w).floor() - vp_x).max(1.0);
                            let vp_h = ((rect.y + rect.h).floor() - vp_y).max(1.0);
                            if vp_w > 0.0 && vp_h > 0.0 && clip_rect.w > 0.0 && clip_rect.h > 0.0 {
                                rpass.set_scissor_rect(scissor.0, scissor.1, scissor.2, scissor.3);
                                rpass.set_viewport(vp_x, vp_y, vp_w, vp_h, 0.0, 1.0);
                                let info = repose_core::PaintCallbackInfo {
                                    viewport: rect,
                                    clip_rect,
                                    pixels_per_point: self.pixels_per_point,
                                    screen_size_px: [tw, th],
                                };
                                let descriptor = ScreenDescriptor {
                                    size_in_pixels: [tw, th],
                                    pixels_per_point: self.pixels_per_point,
                                    target_format: if is_layer {
                                        self.layer_target_format()
                                    } else if working_target {
                                        wgpu::TextureFormat::Rgba16Float
                                    } else {
                                        self.output_format
                                    },
                                    sample_count: if is_layer {
                                        1
                                    } else {
                                        self.active_surface_msaa_samples()
                                    },
                                };
                                let scope =
                                    callback_scope_key(cb, callback_id, pass.target, &descriptor);
                                let resources = self
                                    .callback_scoped_resources
                                    .get(&scope)
                                    .unwrap_or(&self.callback_resources);
                                // A panicking callback must not skip the restore below:
                                // the viewport/scissor would stay clamped to
                                // the callback rect and every later draw in the
                                // frame would be clipped away. Requires
                                // unwinding panics; under `panic = "abort"`
                                // nothing runs the restore.
                                let outcome = {
                                    let mut callback_pass = CallbackRenderPass::new(
                                        &mut rpass,
                                        descriptor.target_format,
                                        descriptor.sample_count,
                                    );
                                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                        cb.0.paint(info, &mut callback_pass, resources)
                                    }))
                                };
                                if outcome.is_err() {
                                    log::warn!("paint callback panicked; state restored");
                                }
                                rpass.set_viewport(0.0, 0.0, tw as f32, th as f32, 0.0, 1.0);
                                let restore = if restore_scissor.2 > 0 && restore_scissor.3 > 0 {
                                    restore_scissor
                                } else {
                                    (0, 0, 1, 1)
                                };
                                rpass.set_scissor_rect(restore.0, restore.1, restore.2, restore.3);
                                active_scissor = Some(restore);
                                rpass.set_bind_group(0, &self.globals_bind, &[]);
                                rpass.set_stencil_reference(STENCIL_BASE + clip_depth);
                            }
                        } else {
                            log::warn!("Unknown paint callback payload");
                        }
                    }
                }
            }
            if is_layer {
                clip_depth = clip_depth_stack.pop().unwrap_or(0);
            }
        }

        let transient_ids: HashSet<u32> = flatten_ids_used.iter().copied().collect();
        let producer_ids = std::mem::take(&mut self.producer_layer_ids);
        // A blur scratch stays bound while its source layer is live, so a stable
        // layer reuses its allocation instead of reallocating each frame. Once
        // the source is swept the scratch id is forgotten and goes with it.
        self.blur_scratch_ids
            .retain(|&(source, _), _| producer_ids.contains(&source));
        let live_scratch: HashSet<u32> = self.blur_scratch_ids.values().copied().collect();
        let stale_layers: Vec<u32> = self
            .layer_pool
            .keys()
            .filter_map(|id| {
                (!producer_ids.contains(id)
                    && !transient_ids.contains(id)
                    && !live_scratch.contains(id))
                .then_some(*id)
            })
            .collect();
        for id in stale_layers {
            if let Some(layer) = self.layer_pool.remove(&id) {
                self.layer_bytes_total = self.layer_bytes_total.saturating_sub(layer.bytes);
                if layer.transient {
                    self.transient_layer_bytes_total =
                        self.transient_layer_bytes_total.saturating_sub(layer.bytes);
                }
            }
        }
        self.flatten_layer_ids = flatten_ids_used;

        // Display pass: linear working space -> sRGB OETF -> swapchain
        if self.working_space
            && let (Some(_ws_view), Some(ws_bind), Some(display_pipeline)) =
                (&self.ws_view, &self.ws_bind, &self.display_pipeline)
        {
            let swap_view = target_view.clone();
            let mut display_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("display transform"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &swap_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            display_pass.set_pipeline(display_pipeline);
            display_pass.set_bind_group(1, ws_bind, &[]);
            display_pass.draw(0..3, 0..1);
        }
        self.recycle_blend_snapshots();
    }

    /// Render a scene into an externally-provided texture view.
    /// Use this when embedding Repose in a host that owns the GPU.
    /// The host is responsible for submitting the encoder and handling present.
    pub fn render_to_view(
        &mut self,
        scene: &Scene,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        clear_color: Option<[f64; 4]>,
    ) {
        self.resize(width, height);

        if let Err(error) = self.begin_frame() {
            log::error!("render_to_view: {error:#}");
            return;
        }

        if self.output_width == 0 || self.output_height == 0 {
            self.end_frame();
            return;
        }

        self.render_scene_to_encoder(scene, encoder, target_view, clear_color);
        self.end_frame();
    }
}

#[cfg(target_os = "linux")]
fn validate_dmabuf_plane(
    fd: &std::os::unix::io::OwnedFd,
    offset: u64,
    stride: u32,
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) -> anyhow::Result<u64> {
    if width == 0 || height == 0 || bytes_per_pixel == 0 {
        anyhow::bail!("DMA-BUF plane dimensions and bytes per pixel must be non-zero");
    }
    if !offset.is_multiple_of(4) || !stride.is_multiple_of(4) {
        anyhow::bail!("DMA-BUF offset and stride must be 4-byte aligned");
    }
    let row_bytes = (width as u64)
        .checked_mul(bytes_per_pixel as u64)
        .ok_or_else(|| anyhow::anyhow!("DMA-BUF row size overflow"))?;
    if (stride as u64) < row_bytes {
        anyhow::bail!(
            "DMA-BUF stride {} is smaller than row size {row_bytes}",
            stride
        );
    }
    let span = (height as u64 - 1)
        .checked_mul(stride as u64)
        .and_then(|value| value.checked_add(row_bytes))
        .ok_or_else(|| anyhow::anyhow!("DMA-BUF plane size overflow"))?;
    let file = std::fs::File::from(
        fd.try_clone()
            .map_err(|error| anyhow::anyhow!("duplicate DMA-BUF fd: {error}"))?,
    );
    let file_size = file
        .metadata()
        .map_err(|error| anyhow::anyhow!("stat DMA-BUF fd: {error}"))?
        .len();
    if offset > file_size || span > file_size - offset {
        anyhow::bail!("DMA-BUF plane offset/size {offset}+{span} exceeds file size {file_size}");
    }
    Ok(file_size)
}

fn is_filterable_color_format(format: wgpu::TextureFormat) -> bool {
    matches!(
        format,
        wgpu::TextureFormat::Rgba8Unorm
            | wgpu::TextureFormat::Rgba8UnormSrgb
            | wgpu::TextureFormat::Bgra8Unorm
            | wgpu::TextureFormat::Bgra8UnormSrgb
            | wgpu::TextureFormat::Rgba16Unorm
            | wgpu::TextureFormat::Rgba16Float
            | wgpu::TextureFormat::Rgba32Float
            | wgpu::TextureFormat::Rgb10a2Unorm
    )
}

fn native_format_supported(format: wgpu::TextureFormat, features: wgpu::Features) -> bool {
    if !is_filterable_color_format(format) {
        return false;
    }
    match format {
        wgpu::TextureFormat::Rgba16Unorm => {
            features.contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM)
        }
        wgpu::TextureFormat::Rgba32Float => features.contains(wgpu::Features::FLOAT32_FILTERABLE),
        _ => true,
    }
}

fn validate_sampler_descriptor(
    device: &wgpu::Device,
    sampler: &wgpu::SamplerDescriptor<'_>,
) -> anyhow::Result<()> {
    if sampler.compare.is_some()
        || !matches!(
            sampler.mag_filter,
            wgpu::FilterMode::Nearest | wgpu::FilterMode::Linear
        )
        || !matches!(
            sampler.min_filter,
            wgpu::FilterMode::Nearest | wgpu::FilterMode::Linear
        )
        || sampler.anisotropy_clamp == 0
        || !sampler.lod_min_clamp.is_finite()
        || !sampler.lod_max_clamp.is_finite()
        || sampler.lod_min_clamp < 0.0
        || sampler.lod_max_clamp < sampler.lod_min_clamp
    {
        anyhow::bail!("native sampler must be non-comparison linear filtering with finite LODs");
    }
    if (matches!(sampler.address_mode_u, wgpu::AddressMode::ClampToBorder)
        || matches!(sampler.address_mode_v, wgpu::AddressMode::ClampToBorder)
        || matches!(sampler.address_mode_w, wgpu::AddressMode::ClampToBorder))
        && !device
            .features()
            .contains(wgpu::Features::ADDRESS_MODE_CLAMP_TO_BORDER)
    {
        anyhow::bail!("native sampler uses unsupported clamp-to-border addressing");
    }
    Ok(())
}

fn validate_texture_dimensions(
    device: &wgpu::Device,
    width: u32,
    height: u32,
) -> anyhow::Result<()> {
    if width == 0
        || height == 0
        || width > device.limits().max_texture_dimension_2d
        || height > device.limits().max_texture_dimension_2d
    {
        anyhow::bail!("texture dimensions are outside the device limit");
    }
    Ok(())
}

fn validate_image_handle(handle: u64) -> anyhow::Result<()> {
    if handle == 0 {
        anyhow::bail!("image handle 0 is reserved");
    }
    Ok(())
}

/// Decoder limits for encoded uploads. `image::Limits::default()` only caps
/// allocations at 512 MiB, which a few hundred KB of hostile PNG can reach;
/// the dimension cap plus a decode-sized allocation cap keep the transient
/// inside the same envelope as the retained image budget.
fn decode_limits(max_dimension: u32) -> image::Limits {
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_dimension);
    limits.max_image_height = Some(max_dimension);
    limits.max_alloc = Some(MAX_IMAGE_DECODE_BYTES);
    limits
}

/// Decode an encoded image to RGBA8, rejecting oversized input *before* the
/// decoder allocates. The dimension probe runs against a separate reader
/// because `into_dimensions` consumes it.
fn decode_image_rgba8(data: &[u8], max_dimension: u32) -> anyhow::Result<(u32, u32, Vec<u8>)> {
    let format = image::guess_format(data)?;
    let (w, h) = {
        let mut probe = image::ImageReader::with_format(std::io::Cursor::new(data), format);
        probe.limits(decode_limits(max_dimension));
        probe.into_dimensions()?
    };
    validate_image_decode_budget(w, h, max_dimension)?;
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(data), format);
    reader.limits(decode_limits(max_dimension));
    let rgba = reader.decode()?.into_rgba8();
    Ok((w, h, rgba.into_raw()))
}

fn validate_image_decode_budget(w: u32, h: u32, max_dimension: u32) -> anyhow::Result<()> {
    if w == 0 || h == 0 {
        anyhow::bail!("encoded image has zero dimensions");
    }
    if w > max_dimension || h > max_dimension {
        anyhow::bail!("encoded image {w}x{h} exceeds the device texture limit {max_dimension}");
    }
    let bytes = checked_image_bytes(w, h, 4)?;
    if bytes > MAX_IMAGE_DECODE_BYTES {
        anyhow::bail!(
            "encoded image {w}x{h} needs {bytes} bytes to decode, over the {MAX_IMAGE_DECODE_BYTES} byte limit"
        );
    }
    Ok(())
}

fn checked_image_bytes(w: u32, h: u32, bytes_per_pixel: u32) -> anyhow::Result<u64> {
    if w == 0 || h == 0 || bytes_per_pixel == 0 {
        anyhow::bail!("image dimensions and bytes per pixel must be non-zero");
    }
    (w as u64)
        .checked_mul(h as u64)
        .and_then(|size| size.checked_mul(bytes_per_pixel as u64))
        .ok_or_else(|| anyhow::anyhow!("image byte size overflow"))
}

fn texture_storage_bytes(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
) -> anyhow::Result<u64> {
    if width == 0 || height == 0 {
        anyhow::bail!("texture dimensions must be non-zero");
    }
    let bytes = format.theoretical_memory_footprint(wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    });
    if bytes == 0 {
        anyhow::bail!("texture format has no storage size");
    }
    Ok(bytes)
}

fn texture_storage_bytes_with_samples(
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    sample_count: u32,
) -> anyhow::Result<u64> {
    texture_storage_bytes(format, width, height)?
        .checked_mul(u64::from(sample_count.max(1)))
        .ok_or_else(|| anyhow::anyhow!("multisample texture size overflow"))
}

fn checked_image_bytes_usize(w: u32, h: u32, bytes_per_pixel: u32) -> anyhow::Result<usize> {
    usize::try_from(checked_image_bytes(w, h, bytes_per_pixel)?)
        .map_err(|_| anyhow::anyhow!("image byte size exceeds addressable memory"))
}

fn clamp_scissor(x: u32, y: u32, w: u32, h: u32, tw: u32, th: u32) -> (u32, u32, u32, u32) {
    if w == 0 || h == 0 || tw == 0 || th == 0 {
        return (0, 0, 0, 0);
    }
    let x = x.min(tw - 1);
    let y = y.min(th - 1);
    let w = w.min(tw - x);
    let h = h.min(th - y);
    (x, y, w, h)
}

fn rect_to_scissor(r: repose_core::Rect, width: u32, height: u32) -> (u32, u32, u32, u32) {
    if width == 0
        || height == 0
        || !r.x.is_finite()
        || !r.y.is_finite()
        || !r.w.is_finite()
        || !r.h.is_finite()
        || r.w <= 0.0
        || r.h <= 0.0
    {
        return (0, 0, 0, 0);
    }
    // Inward, for the same reason as `to_scissor`: a clip covers only whole
    // pixels inside its rect.
    let x0 = r.x.ceil().max(0.0).min(width as f32);
    let y0 = r.y.ceil().max(0.0).min(height as f32);
    let x1 = (r.x + r.w).floor().max(x0).min(width as f32);
    let y1 = (r.y + r.h).floor().max(y0).min(height as f32);
    if x1 <= x0 || y1 <= y0 {
        return (0, 0, 0, 0);
    }
    (x0 as u32, y0 as u32, (x1 - x0) as u32, (y1 - y0) as u32)
}

fn rect_to_ndc(r: repose_core::Rect, width: f32, height: f32) -> [f32; 4] {
    if width <= 0.0 || height <= 0.0 || !r.x.is_finite() || !r.y.is_finite() {
        return [0.0, 0.0, 0.0, 0.0];
    }
    let x0 = r.x / width * 2.0 - 1.0;
    let y0 = 1.0 - r.y / height * 2.0;
    let x1 = (r.x + r.w) / width * 2.0 - 1.0;
    let y1 = 1.0 - (r.y + r.h) / height * 2.0;
    [x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()]
}

fn parent_rect_to_layer_rect(
    rect: repose_core::Rect,
    parent_transform: &Transform,
    origin: (f32, f32),
) -> Option<repose_core::Rect> {
    let inverse = parent_transform.inverse_linear()?;
    let tx = parent_transform.translate_x;
    let ty = parent_transform.translate_y;
    let corners = [
        (rect.x, rect.y),
        (rect.x + rect.w, rect.y),
        (rect.x, rect.y + rect.h),
        (rect.x + rect.w, rect.y + rect.h),
    ];
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (x, y) in corners {
        let local_x = x - tx;
        let local_y = y - ty;
        let transformed_x = inverse[0] * local_x + inverse[1] * local_y;
        let transformed_y = inverse[2] * local_x + inverse[3] * local_y;
        min_x = min_x.min(transformed_x);
        min_y = min_y.min(transformed_y);
        max_x = max_x.max(transformed_x);
        max_y = max_y.max(transformed_y);
    }
    let result = repose_core::Rect {
        x: min_x - origin.0,
        y: min_y - origin.1,
        w: (max_x - min_x).max(0.0),
        h: (max_y - min_y).max(0.0),
    };
    (result.x.is_finite() && result.y.is_finite() && result.w.is_finite() && result.h.is_finite())
        .then_some(result)
}

fn parent_radii_to_layer_radii(radii: [f32; 4], parent_transform: &Transform) -> Option<[f32; 4]> {
    let m = parent_transform.linear();
    let sx = (m[0] * m[0] + m[2] * m[2]).sqrt();
    let sy = (m[1] * m[1] + m[3] * m[3]).sqrt();
    (sx.is_finite() && sy.is_finite() && sx > 1e-6 && sy > 1e-6)
        .then(|| [radii[0] / sx, radii[1] / sy, radii[2] / sx, radii[3] / sy])
}

fn parent_affine_to_layer_affine(
    affine: [f32; 6],
    parent_transform: &Transform,
    origin: (f32, f32),
) -> Option<[f32; 6]> {
    let inverse = parent_transform.inverse_linear()?;
    let tx = affine[4] - parent_transform.translate_x;
    let ty = affine[5] - parent_transform.translate_y;
    Some([
        inverse[0] * affine[0] + inverse[1] * affine[2],
        inverse[0] * affine[1] + inverse[1] * affine[3],
        inverse[2] * affine[0] + inverse[3] * affine[2],
        inverse[2] * affine[1] + inverse[3] * affine[3],
        inverse[0] * tx + inverse[1] * ty - origin.0,
        inverse[2] * tx + inverse[3] * ty - origin.1,
    ])
}

fn checked_copy_region(
    region: repose_core::Rect,
    target_width: u32,
    target_height: u32,
) -> Option<(u32, u32, u32, u32)> {
    if target_width == 0
        || target_height == 0
        || !region.x.is_finite()
        || !region.y.is_finite()
        || !region.w.is_finite()
        || !region.h.is_finite()
        || region.w <= 0.0
        || region.h <= 0.0
    {
        return None;
    }
    let x0 = region.x.floor().max(0.0).min(target_width as f32) as u32;
    let y0 = region.y.floor().max(0.0).min(target_height as f32) as u32;
    let x1 = (region.x + region.w)
        .ceil()
        .max(x0 as f32)
        .min(target_width as f32) as u32;
    let y1 = (region.y + region.h)
        .ceil()
        .max(y0 as f32)
        .min(target_height as f32) as u32;
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1 - x0, y1 - y0))
}

fn intersect(a: repose_core::Rect, b: repose_core::Rect) -> repose_core::Rect {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    repose_core::Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0.0),
        h: (y1 - y0).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_source_rect_uses_texel_edges() {
        let source = resolve_image_source(Some(ImageSourceRect::new(2, 1, 3, 2)), 10, 8)
            .expect("source should be valid");
        assert_eq!(source.uv_min, [0.2, 0.125]);
        assert_eq!(source.uv_max, [0.5, 0.375]);
        assert_eq!(source.width, 3.0);
        assert_eq!(source.height, 2.0);
        assert!(resolve_image_source(Some(ImageSourceRect::new(8, 0, 3, 1)), 10, 8).is_none());
        assert!(resolve_image_source(Some(ImageSourceRect::new(0, 0, 0, 1)), 10, 8).is_none());
    }

    #[test]
    fn image_fit_stays_inside_selected_source() {
        let source = resolve_image_source(Some(ImageSourceRect::new(2, 1, 4, 2)), 10, 8)
            .expect("source should be valid");
        let rect = repose_core::Rect {
            x: 20.0,
            y: 30.0,
            w: 8.0,
            h: 8.0,
        };
        let (_, uv) = image_fit_geometry(rect, ImageFit::Cover, ImageAlignment::Center, &source)
            .expect("cover geometry should be valid");
        assert!(uv[0] >= source.uv_min[0] && uv[2] <= source.uv_max[0]);
        assert!(uv[1] >= source.uv_min[1] && uv[3] <= source.uv_max[1]);
    }

    #[test]
    fn ring_alignment_rejects_bad_input() {
        assert_eq!(align_up(0, 4).unwrap(), 0);
        assert_eq!(align_up(1, 4).unwrap(), 4);
        assert!(align_up(1, 3).is_err());
        assert!(align_up(u64::MAX, 4).is_err());
    }

    /// Every stride must be a legal dynamic offset and a legal `align_up`
    /// alignment at every alignment a driver may report.
    #[test]
    fn mesh_uniform_stride_is_always_a_power_of_two() {
        for base in [4u64, 16, 32, 64, 128, 256, 512] {
            for size in [
                std::mem::size_of::<MeshUniform>() as u64,
                96,
                272,
                288,
                1024,
            ] {
                let stride = mesh_uniform_stride(size, base);
                assert!(
                    stride.is_power_of_two(),
                    "stride {stride} for size {size} base {base} is not a power of two"
                );
                assert_eq!(stride % base, 0, "stride {stride} misaligned to {base}");
                assert!(stride >= size, "stride {stride} below size {size}");
                assert!(
                    align_up(size, stride).is_ok(),
                    "capacity alignment rejects stride {stride}"
                );
            }
        }
    }

    /// Byte layout of one `MeshUniform`, as the shader sees it.
    fn wgsl_type_size(module: &naga::Module, ty: naga::Handle<naga::Type>) -> u32 {
        match &module.types[ty].inner {
            naga::TypeInner::Scalar(_) | naga::TypeInner::Atomic(_) => 4,
            naga::TypeInner::Vector { size, .. } => 4 * *size as u32,
            naga::TypeInner::Array {
                size: naga::ArraySize::Constant(count),
                stride,
                ..
            } => stride * count.get(),
            _ => 0,
        }
    }

    /// `shaders/mesh.wgsl` and `MeshUniform` are two halves of one contract:
    /// the shader reads the struct by byte offset, so any member added,
    /// dropped, resized or reordered on one side only shows up as scrambled
    /// gradient uniforms. Compare member offsets (and the total size) directly.
    #[test]
    fn mesh_uniform_matches_the_wgsl_member_layout() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/shaders/mesh.wgsl");
        let module = naga::front::wgsl::parse_str(&std::fs::read_to_string(path).expect("read"))
            .expect("mesh.wgsl parses");
        let wgsl = module
            .types
            .iter()
            .filter(|(_, ty)| ty.name.as_deref() == Some("MeshUniform"))
            .find_map(|(_, ty)| match &ty.inner {
                naga::TypeInner::Struct { members, .. } => Some(members.as_slice()),
                _ => None,
            })
            .expect("mesh.wgsl declares MeshUniform");
        let rust = [
            ("paint", std::mem::offset_of!(MeshUniform, paint)),
            ("color0", std::mem::offset_of!(MeshUniform, color0)),
            ("color1", std::mem::offset_of!(MeshUniform, color1)),
            ("grad_start", std::mem::offset_of!(MeshUniform, grad_start)),
            ("grad_end", std::mem::offset_of!(MeshUniform, grad_end)),
            (
                "stop_colors",
                std::mem::offset_of!(MeshUniform, stop_colors),
            ),
            (
                "stop_offsets",
                std::mem::offset_of!(MeshUniform, stop_offsets),
            ),
        ];
        assert_eq!(wgsl.len(), rust.len(), "MeshUniform member count");
        for (member, (name, offset)) in wgsl.iter().zip(rust) {
            assert_eq!(member.name.as_deref(), Some(name), "member order");
            assert_eq!(member.offset as usize, offset, "offset of {name}");
        }
        let last = wgsl.last().expect("non-empty");
        let wgsl_size = last.offset as usize + wgsl_type_size(&module, last.ty) as usize;
        assert_eq!(wgsl_size, std::mem::size_of::<MeshUniform>());
        assert_eq!(wgsl_size, MESH_UNIFORM_BYTES);
    }

    /// The stop table rides in the same uniform as the two-point ramps, so the
    /// packing invariants the shader relies on (count, clamped non-decreasing
    /// offsets, colours left in linear space) are checked where they are built.
    #[test]
    fn gradient_stops_pack_clamped_and_monotonic() {
        let stops = GradientStops::from_slice(&[
            repose_core::GradientStop {
                offset: 0.25,
                color: repose_core::Color::from_rgba(255, 0, 0, 255),
            },
            repose_core::GradientStop {
                offset: f32::NAN,
                color: repose_core::Color::from_rgba(0, 255, 0, 255),
            },
            repose_core::GradientStop {
                offset: -2.0,
                color: repose_core::Color::from_rgba(0, 0, 255, 255),
            },
            repose_core::GradientStop {
                offset: 9.0,
                color: repose_core::Color::from_rgba(255, 255, 255, 255),
            },
        ]);
        let (colors, offsets, count) = pack_gradient_stops(&stops);
        assert_eq!(count, 4);
        assert_eq!(offsets, [[0.25, 0.25, 0.25, 1.0], [0.0, 0.0, 0.0, 0.0]]);
        assert_eq!(colors[0], [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(colors[1], [0.0, 1.0, 0.0, 1.0]);
        assert_eq!(colors[2], [0.0, 0.0, 1.0, 1.0]);
        assert_eq!(colors[3], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(
            pack_gradient_stops(&GradientStops::default()).2,
            0,
            "an empty table paints nothing"
        );
    }

    /// A repack moves every surviving glyph, so eviction must never touch one
    /// the in-flight frame already holds UVs for, and must never empty the map.
    /// Glyph 1 is the coldest overall but in flight, so it has to survive even
    /// though glyphs 3 and 4 are warmer and evictable.
    #[test]
    fn atlas_eviction_spares_the_frame_in_flight() {
        fn key(glyph_id: u32) -> repose_text::CacheKey {
            repose_text::CacheKey {
                font_id: 1,
                glyph_id,
                font_size_bits: 16.0f32.to_bits(),
                variation: None,
                embolden: false,
                skew_bits: 0,
            }
        }
        let mut map: HashMap<repose_text::CacheKey, GlyphInfo> = HashMap::new();
        for (glyph_id, last_touch, last_used_frame) in
            [(1u32, 10u64, 9u64), (2, 20, 7), (3, 30, 7), (4, 40, 7)]
        {
            map.insert(
                key(glyph_id),
                GlyphInfo {
                    u0: 0.0,
                    v0: 0.0,
                    u1: 0.1,
                    v1: 0.1,
                    w: 10.0,
                    h: 10.0,
                    left: 0,
                    top: 0,
                    last_touch,
                    last_used_frame,
                    mask_area: 100,
                },
            );
        }
        let mut used_area = 400;
        assert!(evict_atlas_lru(&mut map, &mut used_area, 9, 250));
        assert_eq!(used_area, 200);
        assert!(map.contains_key(&key(1)), "in-flight glyph was evicted");
        assert!(!map.contains_key(&key(2)) && !map.contains_key(&key(3)));
        assert!(map.contains_key(&key(4)));
    }

    #[test]
    fn atlas_eviction_refuses_to_empty_the_atlas() {
        let only = repose_text::CacheKey {
            font_id: 1,
            glyph_id: 1,
            font_size_bits: 16.0f32.to_bits(),
            variation: None,
            embolden: false,
            skew_bits: 0,
        };
        let mut map: HashMap<repose_text::CacheKey, GlyphInfo> = HashMap::new();
        map.insert(
            only,
            GlyphInfo {
                u0: 0.0,
                v0: 0.0,
                u1: 0.1,
                v1: 0.1,
                w: 10.0,
                h: 10.0,
                left: 0,
                top: 0,
                last_touch: 1,
                last_used_frame: 1,
                mask_area: 100,
            },
        );
        let mut used_area = 100;
        assert!(!evict_atlas_lru(&mut map, &mut used_area, 2, 0));
        assert_eq!(map.len(), 1);
        assert_eq!(used_area, 100);
    }

    #[test]
    fn empty_and_negative_rects_are_suppressed() {
        assert_eq!(
            rect_to_scissor(
                repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: 0.0,
                    h: 4.0,
                },
                16,
                16,
            ),
            (0, 0, 0, 0)
        );
        assert_eq!(
            rect_to_scissor(
                repose_core::Rect {
                    x: 0.0,
                    y: 0.0,
                    w: -1.0,
                    h: 4.0,
                },
                16,
                16,
            ),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn copy_region_is_checked() {
        assert_eq!(
            checked_copy_region(
                repose_core::Rect {
                    x: 2.25,
                    y: 3.5,
                    w: 4.0,
                    h: 5.0,
                },
                16,
                16,
            ),
            Some((2, 3, 5, 6))
        );
        assert_eq!(
            checked_copy_region(
                repose_core::Rect {
                    x: 20.0,
                    y: 0.0,
                    w: 2.0,
                    h: 2.0,
                },
                16,
                16,
            ),
            None
        );
    }

    #[test]
    fn decode_budget_rejects_oversized_encoded_images() {
        assert!(validate_image_decode_budget(64, 64, 8192).is_ok());
        assert!(validate_image_decode_budget(0, 64, 8192).is_err());
        assert!(validate_image_decode_budget(64, 0, 8192).is_err());
        assert!(validate_image_decode_budget(8193, 1, 8192).is_err());
        assert!(validate_image_decode_budget(1, 8193, 8192).is_err());
        // Fits the device, but not the decode allocation budget.
        assert!(validate_image_decode_budget(8192, 4096, 8192).is_err());
    }

    #[test]
    fn only_wgpu_supported_sample_counts_are_accepted() {
        for samples in [1, 2, 4, 8, 16] {
            assert!(validate_sample_count("msaa_samples", samples).is_ok());
        }
        for samples in [0, 3, 5, 7, 9, 17, 32, u32::MAX] {
            assert!(
                validate_sample_count("msaa_samples", samples).is_err(),
                "{samples} must be rejected"
            );
        }
    }

    #[test]
    fn p010_uses_ten_bit_sample_range() {
        let raw = make_yuv_transform_raw(ColorInfo::default(), PixelFormat::P010);
        let expected = 65535.0 / (64.0 * 1020.0);
        assert!((raw.b[3] - expected).abs() < 1e-6);
        assert_eq!(canonical_fourcc(PixelFormat::P010), P010_FOURCC);
        assert_eq!(canonical_fourcc(PixelFormat::Nv12), NV12_FOURCC);
        assert_eq!(
            make_yuv_transform_raw(
                ColorInfo {
                    transfer: repose_core::color::Transfer::Pq,
                    ..ColorInfo::default()
                },
                PixelFormat::Nv12,
            )
            .transfer[0],
            3.0
        );
        assert_eq!(
            make_yuv_transform_raw(
                ColorInfo {
                    transfer: repose_core::color::Transfer::Hlg,
                    ..ColorInfo::default()
                },
                PixelFormat::Nv12,
            )
            .transfer[0],
            4.0
        );
    }
}
