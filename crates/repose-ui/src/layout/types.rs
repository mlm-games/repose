#![allow(non_snake_case)]

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use repose_core::*;
use repose_tree::{NodeId, TreeStats, ViewTree};

use crate::hit_testing::HitRegionMetadata;
use rustc_hash::{FxHashMap, FxHashSet};
use taffy::TaffyTree;

/// Measured text geometry feeding baseline alignment, by ViewTree NodeId.
/// `first`/`last` are real baselines (px from the text block top);
/// `content_h` is the un-stretched content height. Content height matters
/// because `Row` children default to `stretch`: layout height follows the
/// row, content height does not, and the grow pass must fit content rather
/// than stretch slack.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TextBaselines {
    pub(crate) first: f32,
    pub(crate) last: f32,
    pub(crate) content_h: f32,
}

pub(crate) struct ScopeLayoutTree {
    pub(crate) taffy: TaffyTree<NodeContext>,
    pub(crate) taffy_map: FxHashMap<NodeId, taffy::NodeId>,
    pub(crate) reverse_map: FxHashMap<taffy::NodeId, NodeId>,
    pub(crate) root_taffy_id: Option<taffy::NodeId>,
    pub(crate) last_constraints:
        Option<(taffy::Size<Option<f32>>, taffy::Size<taffy::AvailableSpace>)>,
    pub(crate) cached_size: Option<taffy::Size<f32>>,
    pub(crate) text_cache: NodeTextCache,
    pub(crate) intrinsic_cache: FxHashMap<NodeId, IntrinsicTextSize>,
    pub(crate) wrap_keys: FxHashMap<NodeId, u32>,
    pub(crate) valid: bool,
    pub(crate) definite_size_active: bool,
    /// Measured text geometry by ViewTree NodeId, filled during measure.
    /// Consumed by the baseline-alignment post-pass (and grow pass).
    pub(crate) baseline_map: FxHashMap<NodeId, TextBaselines>,
    /// Vertical px shifts from baseline alignment, applied in
    /// `layout_for_node`. Overwritten every layout of this tree.
    pub(crate) baseline_shifts: FxHashMap<NodeId, f32>,
    pub(crate) baseline_pad_map: FxHashMap<NodeId, f32>,
}

impl ScopeLayoutTree {
    pub(crate) fn new() -> Self {
        let mut taffy = TaffyTree::new();
        taffy.disable_rounding();
        Self {
            taffy,
            taffy_map: FxHashMap::default(),
            reverse_map: FxHashMap::default(),
            root_taffy_id: None,
            last_constraints: None,
            cached_size: None,
            text_cache: NodeTextCache::default(),
            intrinsic_cache: FxHashMap::default(),
            wrap_keys: FxHashMap::default(),
            valid: false,
            definite_size_active: false,
            baseline_map: FxHashMap::default(),
            baseline_shifts: FxHashMap::default(),
            baseline_pad_map: FxHashMap::default(),
        }
    }
}

pub struct LayoutEngine {
    pub(crate) tree: ViewTree,

    /// Root Taffy layout tree (inter-scope layout + non-scope nodes).
    pub(crate) taffy: TaffyTree<NodeContext>,

    pub(crate) taffy_map: FxHashMap<NodeId, taffy::NodeId>,

    /// Reverse map: root Taffy NodeId to ViewTree NodeId.
    pub(crate) reverse_map: FxHashMap<taffy::NodeId, NodeId>,

    /// Per-scope TaffyTrees for scope! macro isolation.
    pub(crate) scope_trees: HashMap<String, ScopeLayoutTree>,

    /// ViewTree NodeId -> scope key for scope boundary root nodes.
    pub(crate) scope_root_map: FxHashMap<NodeId, String>,

    /// ViewTree NodeId -> scope key for ALL nodes belonging to a scope.
    pub(crate) node_to_scope: FxHashMap<NodeId, String>,

    pub(crate) scope_root_ids: FxHashMap<String, Vec<NodeId>>,
    pub(crate) removed_scope_entries: FxHashMap<NodeId, String>,
    pub(crate) scope_maps_valid: bool,
    pub(crate) publish_window_locals: bool,
    pub(crate) scroll_node_ids: Vec<NodeId>,
    pub(crate) deferred_z_cache: FxHashMap<NodeId, bool>,
    pub(crate) transform_layer_cache: FxHashMap<NodeId, bool>,
    pub(crate) shared_element_cache: FxHashMap<NodeId, bool>,
    pub(crate) shared_element_bundles: Vec<SharedElementBundle>,
    pub(crate) shared_element_depth: usize,

    /// Cached text layouts for non-scope nodes (persists across frames).
    pub(crate) text_cache: NodeTextCache,
    /// Cached min/max-content text sizes for non-scope nodes.
    pub(crate) intrinsic_cache: FxHashMap<NodeId, IntrinsicTextSize>,
    /// Wrap-width bits of the text_cache entry each node last measured at.
    pub(crate) wrap_keys: FxHashMap<NodeId, u32>,

    /// Measured text geometry by ViewTree NodeId, filled during measure.
    /// Consumed by the baseline-alignment post-pass (and grow pass).
    pub(crate) baseline_map: FxHashMap<NodeId, TextBaselines>,
    /// Vertical px shifts from baseline alignment, applied in
    /// `layout_for_node`. Overwritten every root layout.
    pub(crate) baseline_shifts: FxHashMap<NodeId, f32>,
    pub(crate) baseline_pad_map: FxHashMap<NodeId, f32>,
    pub(crate) unbounded_height_measure: bool,
    pub(crate) suppress_position_callbacks: bool,
    pub(crate) definite_size_active: bool,

    /// Last window size used for layout.
    pub(crate) last_size_px: Option<(u32, u32)>,

    /// Whether root Taffy has a valid computed layout for `last_size_px`.
    pub(crate) layout_valid: bool,

    /// Repaint-boundary cache (SceneNodes + hits + semantics).
    pub(crate) paint_cache: FxHashMap<NodeId, PaintCacheEntry>,

    /// Statistics from the last frame.
    pub stats: LayoutStats,

    /// Tracks the previously focused view ID to detect focus changes.
    pub(crate) prev_focused: Option<u64>,

    /// Last frame's IME inset, to re-reveal the focused field when the
    /// keyboard opens or closes.
    pub(crate) prev_ime_bottom: f32,

    /// Callbacks registered via `on_focus_changed` modifier, keyed by view ID.
    pub(crate) focus_callbacks: FxHashMap<u64, Rc<dyn Fn(bool)>>,

    /// Last "locals" stamp used for layout decisions (density/text scale/dir).
    pub(crate) last_locals_stamp: Option<u64>,

    /// Stable, unique ViewId per ViewTree NodeId.
    pub(crate) view_ids: FxHashMap<NodeId, u64>,
    pub(crate) next_view_id: u64,

    /// Monotonic counter for graphics layer ids, assigned during paint.
    pub(crate) layer_id_counter: u32,

    pub(crate) paint_generation: u64,

    /// Whether the viewport size changed on the current frame (forces
    /// repaint-boundary misses regardless of paint-dirty propagation).
    pub(crate) size_changed_this_frame: bool,

    pub(crate) scene_generation: u64,

    pub(crate) gen_bumps_paint: u64,
    pub(crate) gen_bumps_interactions: u64,
    pub(crate) gen_bumps_scroll: u64,
    pub(crate) gen_bumps_layout: u64,
    pub(crate) gen_bumps_external: u64,
    pub(crate) last_interactions_hash: u64,
    pub(crate) last_external_paint_hash: u64,

    /// Heights from `measure_height_at_width`, by (subtree hash, width bits,
    /// locals stamp). Lazy lists re-measure every mounted row each frame, and
    /// each miss builds and lays out a scratch engine.
    pub(crate) height_memo: FxHashMap<(u64, u32, u64), f32>,

    /// Theme fingerprint for the frame being painted, shared by every
    /// repaint-boundary stamp.
    pub(crate) frame_theme_fingerprint: u64,

    pub(crate) graphics_scope_epoch: u64,

    /// Previous absolute rects for `on_globally_positioned` / `on_size_changed` callbacks.
    pub(crate) prev_observed_rects: FxHashMap<u64, (repose_core::Rect, u32)>,
    pub(crate) prev_text_layouts: FxHashMap<NodeId, (String, repose_core::TextLayoutResult)>,

    /// Stack of active focus group IDs. When non-empty, newly created hit regions
    /// get `focus_group_id` set to the top of this stack. A focus group is entered
    /// when a node with `modifier.focus_group == true` is traversed.
    pub(crate) focus_group_stack: Vec<u64>,

    /// InteractionSources that should receive Focus/Unfocus for the current paint tree,
    /// keyed by view ID.
    pub(crate) focus_interaction_sources: FxHashMap<u64, InteractionSource>,
}

/// Statistics about layout performance.
#[derive(Clone, Debug, Default)]
pub struct LayoutStats {
    pub tree: TreeStats,

    /// Taffy nodes created this frame.
    pub taffy_created: usize,

    /// Taffy nodes reused this frame.
    pub taffy_reused: usize,

    /// Layout cache hits.
    pub layout_hits: usize,

    /// Layout cache misses.
    pub layout_misses: usize,

    /// Paint cache hits (repaint boundaries).
    pub paint_cache_hits: usize,

    /// Paint cache misses (repaint boundaries).
    pub paint_cache_misses: usize,

    /// Nodes skipped due to clip/viewport culling.
    pub paint_culled: usize,

    /// Total time for layout+paint (ms).
    pub layout_time_ms: f32,

    /// Total time spent in the paint pass only (ms).
    pub paint_time_ms: f32,

    /// Time in tree reconcile, invalidation, and scope/scroll map sync (ms).
    pub reconcile_time_ms: f32,
    pub tree_update_time_ms: f32,
    pub invalidation_time_ms: f32,
    /// Time syncing Taffy trees (ms).
    pub taffy_sync_time_ms: f32,
    /// Time in Taffy measure/layout pass (ms).
    pub measure_time_ms: f32,

    /// Bumps whenever anything that can change the painted scene changed:
    /// paint mutation, layout recompute, size change, interaction state, or
    /// an animated scroll binding. Equal generations may retain the
    /// previously translated frame.
    pub scene_generation: u64,

    /// Cumulative `scene_generation` bumps by cause since engine creation.
    pub gen_bumps_paint: u64,
    pub gen_bumps_interactions: u64,
    pub gen_bumps_scroll: u64,
    pub gen_bumps_layout: u64,
    pub gen_bumps_external: u64,
}

pub(crate) struct SharedElementBundle {
    pub(crate) state: SharedElementState,
    pub(crate) world_rect: Rect,
    pub(crate) local_to_world: [f64; 9],
    pub(crate) scene_index: usize,
    pub(crate) hit_index: usize,
    pub(crate) sem_index: usize,
    pub(crate) scene: Vec<SceneNode>,
    pub(crate) hits: Vec<HitRegion>,
    pub(crate) sems: Vec<SemNode>,
}

#[derive(Clone)]
pub(crate) struct PaintCacheEntry {
    pub(crate) subtree_hash: u64,
    pub(crate) stamp: u64,
    pub(crate) rect: repose_core::Rect,
    pub(crate) parent_offset_px: (f32, f32),
    pub(crate) sem_parent: Option<u64>,
    pub(crate) alpha_q: u8,
    pub(crate) hit_context_key: u64,
    pub(crate) paint_generation: u64,
    pub(crate) nodes: Rc<Vec<SceneNode>>,
    pub(crate) hits: Rc<Vec<HitRegion>>,
    pub(crate) hit_metadata: Rc<Vec<Option<Arc<HitRegionMetadata>>>>,
    pub(crate) sems: Rc<Vec<SemNode>>,
}

/// Selects the intrinsic sizing mode for [`LayoutEngine::intrinsic_size`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntrinsicSizeMode {
    /// Smallest size at which the view's content does not overflow.
    MinContent,
    /// Largest size the view's content would take if unconstrained.
    MaxContent,
}

/// Context stored with each Taffy node.
/// Text sizes are [`Sp`](repose_core::Sp) (authoring units); converted to px
/// by the `font_px` closure at the measure boundary.
#[derive(Clone)]
pub(crate) enum NodeContext {
    Text {
        text: String,
        font_sp: Sp,
        soft_wrap: bool,
        max_lines: Option<usize>,
        overflow: TextOverflow,
        font_family: Option<&'static str>,
        font_weight: FontWeight,
        font_style: FontStyle,
        letter_spacing: Sp,
        line_height: Sp,
        font_variation_settings: Option<Arc<str>>,
        annotations: Option<Arc<[TextSpan]>>,
        inline_content: Option<Arc<[repose_core::text::InlineTextSpan]>>,
    },
    Container,
    ScrollContainer,
    TextInput {
        multiline: bool,
        value: String,
        hint: String,
        min_lines: usize,
        max_lines: Option<usize>,
        font_sp: Sp,
        line_height: Sp,
        font_family: Option<&'static str>,
        font_weight: Option<u16>,
        font_style: Option<u8>,
        letter_spacing: Sp,
        font_variation_settings: Option<String>,
    },
    /// An image leaf, carrying its natural pixel size so an unsized view can
    /// report an intrinsic size. `w`/`h` are `0.0` while the size is unknown
    /// (encoded uploads are decoded by the renderer), which measures to zero
    /// exactly like a Compose `Painter` with an unspecified `intrinsicSize`.
    Image {
        w: f32,
        h: f32,
        fit: ImageFit,
    },
}

pub(crate) fn context_layout_eq(a: &NodeContext, b: &NodeContext) -> bool {
    match (a, b) {
        (
            NodeContext::Text {
                text: t1,
                font_sp: fs1,
                soft_wrap: sw1,
                max_lines: ml1,
                overflow: of1,
                font_family: ff1,
                font_weight: fw1,
                font_style: fst1,
                letter_spacing: ls1,
                line_height: lh1,
                font_variation_settings: fvs1,
                annotations: an1,
                inline_content: ic1,
            },
            NodeContext::Text {
                text: t2,
                font_sp: fs2,
                soft_wrap: sw2,
                max_lines: ml2,
                overflow: of2,
                font_family: ff2,
                font_weight: fw2,
                font_style: fst2,
                letter_spacing: ls2,
                line_height: lh2,
                font_variation_settings: fvs2,
                annotations: an2,
                inline_content: ic2,
            },
        ) => {
            t1 == t2
                && fs1 == fs2
                && sw1 == sw2
                && ml1 == ml2
                && of1 == of2
                && ff1 == ff2
                && fw1 == fw2
                && fst1 == fst2
                && ls1 == ls2
                && lh1 == lh2
                && fvs1 == fvs2
                && an1 == an2
                && {
                    let a: &[repose_core::text::InlineTextSpan] = ic1.as_deref().unwrap_or(&[]);
                    let b: &[repose_core::text::InlineTextSpan] = ic2.as_deref().unwrap_or(&[]);
                    a.len() == b.len()
                        && a.iter().zip(b.iter()).all(|(a, b)| {
                            a.start == b.start && a.end == b.end && a.placeholder == b.placeholder
                        })
                }
        }
        (
            NodeContext::TextInput {
                multiline: m1,
                value: v1,
                hint: h1,
                min_lines: min1,
                max_lines: max1,
                font_sp: fs1,
                line_height: lh1,
                font_family: ff1,
                font_weight: fw1,
                font_style: fst1,
                letter_spacing: ls1,
                font_variation_settings: fvs1,
            },
            NodeContext::TextInput {
                multiline: m2,
                value: v2,
                hint: h2,
                min_lines: min2,
                max_lines: max2,
                font_sp: fs2,
                line_height: lh2,
                font_family: ff2,
                font_weight: fw2,
                font_style: fst2,
                letter_spacing: ls2,
                font_variation_settings: fvs2,
            },
        ) => {
            m1 == m2
                && v1 == v2
                && h1 == h2
                && min1 == min2
                && max1 == max2
                && fs1 == fs2
                && lh1 == lh2
                && ff1 == ff2
                && fw1 == fw2
                && fst1 == fst2
                && ls1 == ls2
                && fvs1 == fvs2
        }
        (
            NodeContext::Image {
                w: w1,
                h: h1,
                fit: f1,
            },
            NodeContext::Image {
                w: w2,
                h: h2,
                fit: f2,
            },
        ) => w1 == w2 && h1 == h2 && f1 == f2,
        (NodeContext::Container, NodeContext::Container)
        | (NodeContext::ScrollContainer, NodeContext::ScrollContainer) => true,
        _ => false,
    }
}

#[derive(Default)]
pub(crate) struct NodeTextCache {
    entries: FxHashMap<NodeId, Vec<(u32, TextLayout)>>,
}

impl NodeTextCache {
    pub(crate) fn get(&self, node_id: NodeId, wrap_bits: u32) -> Option<&TextLayout> {
        self.entries
            .get(&node_id)?
            .iter()
            .find(|(bits, _)| *bits == wrap_bits)
            .map(|(_, layout)| layout)
    }

    pub(crate) fn insert(&mut self, node_id: NodeId, wrap_bits: u32, layout: TextLayout) {
        let bucket = self.entries.entry(node_id).or_default();
        while bucket.iter().filter(|(bits, _)| *bits != wrap_bits).count() >= 4 {
            let Some(pos) = bucket.iter().position(|(bits, _)| *bits != wrap_bits) else {
                break;
            };
            bucket.remove(pos);
        }
        if let Some(entry) = bucket.iter_mut().find(|(bits, _)| *bits == wrap_bits) {
            entry.1 = layout;
        } else {
            bucket.push((wrap_bits, layout));
        }
    }

    pub(crate) fn node_ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.entries.keys().copied()
    }

    pub(crate) fn remove(&mut self, node_id: NodeId) {
        self.entries.remove(&node_id);
    }

    pub(crate) fn retain_dirty(&mut self, dirty: &FxHashSet<NodeId>) {
        for &node_id in dirty {
            self.entries.remove(&node_id);
        }
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.entries.values().map(Vec::len).sum()
    }
}

/// Whether two inline content lists describe the same placeholders.
pub(crate) fn inline_content_eq(
    a: Option<&[repose_core::text::InlineTextSpan]>,
    b: Option<&[repose_core::text::InlineTextSpan]>,
) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.len() == b.len()
                && a.iter().zip(b).all(|(a, b)| {
                    a.start == b.start && a.end == b.end && a.placeholder == b.placeholder
                })
        }
        _ => false,
    }
}

#[derive(Clone)]
pub(crate) struct TextLayout {
    pub(crate) lines: Vec<String>,
    pub(crate) truncated: bool,
    pub(crate) suffix_width: f32,
    /// Byte ranges into the original text for each line (used for annotation splitting).
    pub(crate) line_ranges: Vec<(usize, usize)>,
    pub(crate) wrap_w_px: f32,
    pub(crate) style: TextMeasureStyle,
    pub(crate) line_h_px: f32,
    /// Pre-measured width per line, in the same order as `lines`.
    pub(crate) line_widths: Vec<f32>,
    /// Per-line height in px (accounts for larger annotated font sizes, baseline shifts, stroke).
    /// Uniform fallback is `line_h_px` when empty.
    pub(crate) line_heights: Vec<f32>,
}

/// Cross-frame cache of a text node's intrinsic sizes. Min/max-content
/// widths are container-independent, so they survive width changes that
/// invalidate `TextLayout`; heights are only recorded for the wrap width a
/// miss actually laid out at.
#[derive(Clone)]
pub(crate) struct IntrinsicTextSize {
    pub(crate) style: TextMeasureStyle,
    pub(crate) min_w: f32,
    pub(crate) max_w: f32,
    pub(crate) min_h: Option<f32>,
    pub(crate) max_h: Option<f32>,
}

#[derive(Clone)]
pub(crate) struct TextMeasureStyle {
    pub(crate) size_px: f32,
    pub(crate) font_family: Option<&'static str>,
    pub(crate) font_weight: FontWeight,
    pub(crate) font_style: FontStyle,
    pub(crate) letter_spacing_px: f32,
    pub(crate) regular_line_h: f32,
    pub(crate) soft_wrap: bool,
    pub(crate) max_lines: Option<usize>,
    pub(crate) overflow: TextOverflow,
    pub(crate) font_variation_settings: Option<Arc<str>>,
    pub(crate) annotations: Option<Arc<[TextSpan]>>,
    pub(crate) inline_content: Option<Arc<[repose_core::text::InlineTextSpan]>>,
}

impl PartialEq for TextMeasureStyle {
    fn eq(&self, other: &Self) -> bool {
        self.size_px == other.size_px
            && self.font_family == other.font_family
            && self.font_weight == other.font_weight
            && self.font_style == other.font_style
            && self.letter_spacing_px == other.letter_spacing_px
            && self.regular_line_h == other.regular_line_h
            && self.soft_wrap == other.soft_wrap
            && self.max_lines == other.max_lines
            && self.overflow == other.overflow
            && self.font_variation_settings == other.font_variation_settings
            && self.annotations == other.annotations
            && inline_content_eq(
                self.inline_content.as_deref(),
                other.inline_content.as_deref(),
            )
    }
}

#[cfg(test)]
mod text_cache_tests {
    use super::*;

    fn layout(wrap_w_px: f32) -> TextLayout {
        TextLayout {
            lines: vec![],
            truncated: false,
            suffix_width: 0.0,
            line_ranges: vec![],
            wrap_w_px,
            style: TextMeasureStyle {
                size_px: 16.0,
                font_family: None,
                font_weight: FontWeight::NORMAL,
                font_style: FontStyle::Normal,
                letter_spacing_px: 0.0,
                regular_line_h: 20.0,
                soft_wrap: true,
                max_lines: None,
                overflow: TextOverflow::Visible,
                font_variation_settings: None,
                annotations: None,
                inline_content: None,
            },
            line_h_px: 20.0,
            line_widths: vec![],
            line_heights: vec![],
        }
    }

    #[test]
    fn keeps_the_newest_widths_per_node() {
        let mut tree = ViewTree::new();
        let id = tree.update(&View::new(0, ViewKind::Box));
        let mut cache = NodeTextCache::default();
        for width in 0..6u32 {
            cache.insert(id, width, layout(width as f32));
        }
        assert!(cache.get(id, 0).is_none());
        assert!(cache.get(id, 1).is_none());
        for width in 2..6u32 {
            assert_eq!(cache.get(id, width).unwrap().wrap_w_px, width as f32);
        }

        cache.insert(id, 2, layout(99.0));
        assert_eq!(cache.get(id, 2).unwrap().wrap_w_px, 99.0);
        assert!(cache.get(id, 3).is_some());

        cache.remove(id);
        assert_eq!(cache.node_ids().count(), 0);
    }
}
