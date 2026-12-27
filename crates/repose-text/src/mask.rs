use super::{
    CacheKey, Lru, MAX_RASTER_BYTES, MAX_RASTER_DIMENSION, decode_variation, engine,
    normalized_raster_px,
};
use skrifa::instance::Size;
use skrifa::outline::{HintingInstance, HintingMode, LcdLayout, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::sync::Arc;
use swash::scale::{Render, Source, StrikeWith, image::Image};
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources, peniko::ImageAlphaType};
use zeno::{Command, Format, Mask, Origin, PathBuilder, Placement, Scratch, Transform};

type HintKey = (u64, u32, Option<Arc<str>>, bool);

pub struct RasterMask {
    pub placement: Placement,
    pub data: Vec<u8>,
}

pub(super) struct MaskRasterizer {
    scratch: Scratch,
    hints: Lru<HintKey, Option<HintingInstance>>,
}

impl Default for MaskRasterizer {
    fn default() -> Self {
        Self {
            scratch: Scratch::new(),
            hints: Lru::new(32),
        }
    }
}

pub fn rasterize_mask(key: &CacheKey, bin_x: u8, hinted: bool, lcd: bool) -> Option<RasterMask> {
    let px = normalized_raster_px(f32::from_bits(key.font_size_bits))?;
    let mut eng = engine().lock().unwrap();
    let record = eng.font_registry.iter().find(|r| r.id == key.font_id)?;
    let bytes = record.font.data.clone();
    let font = FontRef::from_index(bytes.as_ref(), record.font.index).ok()?;
    let outlines = font.outline_glyphs();
    let glyph = outlines.get(GlyphId::new(key.glyph_id))?;
    let size = Size::new(px);
    let location = font
        .axes()
        .location(decode_variation(key.variation.as_deref()));
    let rasterizer = &mut eng.mask_rasterizer;
    let mut pen = ZenoPen(Vec::new());
    let mut drawn = false;
    if hinted {
        let hint_key = (key.font_id, px.to_bits(), key.variation.clone(), lcd);
        if rasterizer.hints.get(&hint_key).is_none() {
            let hint = HintingInstance::new(
                &outlines,
                size,
                &location,
                HintingMode::Smooth {
                    lcd_subpixel: lcd.then_some(LcdLayout::Horizontal),
                    preserve_linear_metrics: true,
                },
            )
            .ok();
            rasterizer.hints.put(hint_key.clone(), hint);
        }
        if let Some(Some(hint)) = rasterizer.hints.get(&hint_key) {
            drawn = glyph.draw(hint, &mut pen).is_ok();
        }
    }
    if !drawn {
        pen.0.clear();
        glyph.draw((size, &location), &mut pen).ok()?;
    }
    if pen.0.is_empty() {
        return None;
    }
    let mut mask = Mask::with_scratch(&pen.0, &mut rasterizer.scratch);
    let mut valid = false;
    mask.origin(Origin::BottomLeft)
        .transform(Some(Transform::translation(f32::from(bin_x) * 0.25, 0.0)))
        .format(if lcd { Format::Subpixel } else { Format::Alpha })
        .inspect(|format, w, h| {
            valid = w > 0
                && h > 0
                && w <= MAX_RASTER_DIMENSION
                && h <= MAX_RASTER_DIMENSION
                && format.buffer_size(w, h) <= MAX_RASTER_BYTES;
        });
    let (data, placement) = valid.then(|| mask.render())?;
    Some(RasterMask { placement, data })
}

pub fn rasterize_color(key: &CacheKey) -> Option<RasterMask> {
    let px = normalized_raster_px(f32::from_bits(key.font_size_bits))?;
    let image = engine().lock().unwrap().render_glyph(
        key.font_id,
        key.glyph_id,
        px,
        key.variation.as_deref(),
        true,
    )?;
    Some(RasterMask {
        placement: image.placement,
        data: image.data,
    })
}

impl super::Engine {
    pub(super) fn render_glyph(
        &mut self,
        font_id: u64,
        glyph_id: u32,
        px: f32,
        variation: Option<&str>,
        color_only: bool,
    ) -> Option<Image> {
        let record = self.font_registry.iter().find(|r| r.id == font_id)?;
        let face = &record.font;
        if record.has_colr_v1
            && let Some(image) = render_colr_v1(face, glyph_id, px, variation)
        {
            return Some(image);
        }
        let font = swash::FontRef::from_index(face.data.as_ref(), face.index as usize)?;
        let mut scaler = self
            .swash_cx
            .builder(font)
            .size(px)
            .hint(!color_only)
            .variations(super::swash_settings(variation))
            .build();
        let sources = [
            Source::ColorBitmap(StrikeWith::BestFit),
            Source::ColorOutline(0),
            Source::Outline,
        ];
        let sources = if color_only {
            &sources[..2]
        } else {
            &sources[..]
        };
        let image =
            Render::new(sources).render(&mut scaler, super::swash_glyph_id(font_id, glyph_id))?;
        if (color_only && image.content != super::SwashContent::Color)
            || image.placement.width > MAX_RASTER_DIMENSION
            || image.placement.height > MAX_RASTER_DIMENSION
            || image.data.len() > MAX_RASTER_BYTES
        {
            return None;
        }
        Some(image)
    }
}

fn render_colr_v1(
    face: &parley::FontData,
    glyph_id: u32,
    px: f32,
    variation: Option<&str>,
) -> Option<Image> {
    let font = FontRef::from_index(face.data.as_ref(), face.index).ok()?;
    let glyph = font.color_glyphs().get_with_format(
        GlyphId::new(glyph_id),
        skrifa::color::ColorGlyphFormat::ColrV1,
    )?;
    let location = font.axes().location(decode_variation(variation));
    let size = Size::new(px);
    let bounds = glyph
        .bounding_box(&location, size)
        .or_else(|| font.metrics(size, &location).bounds)?;
    let left = bounds.x_min.floor();
    let top = bounds.y_max.ceil();
    let width = (bounds.x_max.ceil() - left) as u32;
    let height = (top - bounds.y_min.floor()) as u32;
    if width == 0
        || height == 0
        || width > MAX_RASTER_DIMENSION
        || height > MAX_RASTER_DIMENSION
        || (width * height) as usize > MAX_RASTER_BYTES / 4
    {
        return None;
    }
    let coords: Vec<_> = location.coords().iter().map(|c| c.to_bits()).collect();
    let mut resources = Resources::new();
    let mut ctx = RenderContext::new(width as u16, height as u16);
    ctx.glyph_run(&mut resources, face)
        .font_size(px)
        .normalized_coords(&coords)
        .fill_glyphs(std::iter::once(Glyph {
            id: glyph_id,
            x: -left,
            y: top,
        }))
        .ok()?;
    let mut pixmap = Pixmap::new(width as u16, height as u16);
    ctx.render(&mut pixmap, &mut resources);
    Some(Image {
        source: Source::ColorOutline(0),
        content: super::SwashContent::Color,
        placement: Placement {
            left: left as i32,
            top: top as i32,
            width,
            height,
        },
        data: pixmap.take_rgba8(ImageAlphaType::Alpha),
    })
}

struct ZenoPen(Vec<Command>);

impl OutlinePen for ZenoPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to([x, y]);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to([x, y]);
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        self.0.quad_to([cx, cy], [x, y]);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to([cx0, cy0], [cx1, cy1], [x, y]);
    }

    fn close(&mut self) {
        self.0.close();
    }
}
