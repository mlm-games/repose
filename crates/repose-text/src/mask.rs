use super::{
    CacheKey, Lru, MAX_RASTER_BYTES, MAX_RASTER_DIMENSION, decode_variation, engine,
    normalized_raster_px,
};
use skrifa::instance::Size;
use skrifa::outline::{HintingInstance, HintingMode, LcdLayout, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use std::sync::Arc;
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
    let bytes = record.data_bytes.clone();
    let font = FontRef::from_index(&bytes, record.face_index).ok()?;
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
    use swash::scale::{Render, Source, StrikeWith};

    let px = normalized_raster_px(f32::from_bits(key.font_size_bits))?;
    let mut eng = engine().lock().unwrap();
    let record = eng.font_registry.iter().find(|r| r.id == key.font_id)?;
    let bytes = record.data_bytes.clone();
    let face_index = usize::try_from(record.face_index).ok()?;
    let font = swash::FontRef::from_index(&bytes, face_index)?;
    let mut scaler = eng
        .swash_cx
        .builder(font)
        .size(px)
        .variations(super::swash_settings(key.variation.as_deref()))
        .build();
    let image = Render::new(&[
        Source::ColorBitmap(StrikeWith::BestFit),
        Source::ColorOutline(0),
    ])
    .render(&mut scaler, u16::try_from(key.glyph_id).ok()?)?;
    if image.content != super::SwashContent::Color
        || image.placement.width > MAX_RASTER_DIMENSION
        || image.placement.height > MAX_RASTER_DIMENSION
        || image.data.len() > MAX_RASTER_BYTES
    {
        return None;
    }
    Some(RasterMask {
        placement: image.placement,
        data: image.data,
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
