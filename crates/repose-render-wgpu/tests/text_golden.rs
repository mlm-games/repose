use font_awl::FontProvider;
use repose_core::{Brush, Color, Px, Rect, Scene, SceneNode, TextPaintStyle};
use repose_render_wgpu::offscreen::OffscreenRenderer;

const WIDTH: u32 = 896;
const PANEL_HEIGHT: u32 = 210;
const FONT: &str = "Text golden Open Sans";

fn register_font() {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        let mut provider = font_awl::Provider::new();
        provider.load_bundled_fonts();
        let bytes = provider
            .drain_font_data()
            .into_iter()
            .find(|blob| {
                repose_text::font_family_name(blob.as_ref()).as_deref() == Some("Open Sans")
            })
            .expect("bundled Open Sans");
        assert!(repose_text::register_font_as(bytes.as_ref(), FONT));
    });
}

fn specimen(scale: f32) -> Scene {
    let mut scene = Scene {
        clear_color: Color::from_rgba(255, 255, 255, 255),
        nodes: vec![SceneNode::Rect {
            rect: Rect {
                x: WIDTH as f32 * 0.5,
                y: 0.0,
                w: WIDTH as f32 * 0.5,
                h: PANEL_HEIGHT as f32,
            },
            radius: [Px(0.0); 4],
            brush: Brush::Solid(Color::from_rgba(23, 23, 23, 255)),
        }],
    };
    for (x, color) in [
        (14.25, Color::from_rgba(0, 0, 0, 255)),
        (
            WIDTH as f32 * 0.5 + 14.25,
            Color::from_rgba(255, 255, 255, 255),
        ),
    ] {
        for (row, size) in [11.0, 12.0, 13.0, 14.0, 16.0].into_iter().enumerate() {
            scene.nodes.push(SceneNode::Text {
                rect: Rect {
                    x,
                    y: 20.0 + row as f32 * 37.0,
                    w: WIDTH as f32 * 0.5 - 14.0,
                    h: 37.0,
                },
                text: format!("{size:2} px   IlH ease   fi rn AV To").into(),
                color,
                size: Px(size * scale),
                style: TextPaintStyle {
                    font_family: Some(FONT),
                    ..Default::default()
                },
            });
        }
        scene.nodes.push(SceneNode::Text {
            rect: Rect {
                x,
                y: 0.0,
                w: 100.0,
                h: 23.0,
            },
            text: format!("{scale}x DPI").into(),
            color,
            size: Px(12.0),
            style: TextPaintStyle {
                font_family: Some(FONT),
                ..Default::default()
            },
        });
    }
    scene
}

#[test]
fn grayscale_text_matches_golden_at_three_densities() {
    let Ok(mut renderer) = OffscreenRenderer::new_blocking(WIDTH, PANEL_HEIGHT, 1) else {
        eprintln!("SKIP: no offscreen WGPU adapter");
        return;
    };
    register_font();
    let mut actual = Vec::new();
    for scale in [1.0, 1.25, 2.0] {
        renderer.renderer_mut().set_pixels_per_point(scale);
        let pixels = renderer.render_rgba(&specimen(scale), None).unwrap();
        assert!(
            pixels
                .chunks_exact(4)
                .enumerate()
                .any(|(i, p)| i % (WIDTH as usize) < WIDTH as usize / 2 && p == [0, 0, 0, 255])
        );
        assert!(
            pixels
                .chunks_exact(4)
                .enumerate()
                .any(
                    |(i, p)| i % (WIDTH as usize) > WIDTH as usize / 2 && p == [255, 255, 255, 255]
                )
        );
        assert!(pixels.chunks_exact(4).all(|p| p[0] == p[1] && p[1] == p[2]));
        actual.extend(pixels);
    }

    let golden = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/goldens/text-grayscale.png"
    );
    if std::env::var_os("REPOSE_UPDATE_TEXT_GOLDEN").is_some() {
        image::save_buffer(
            golden,
            &actual,
            WIDTH,
            PANEL_HEIGHT * 3,
            image::ColorType::Rgba8,
        )
        .unwrap();
        return;
    }
    let expected = image::open(golden).unwrap().into_rgba8();
    assert_eq!(expected.dimensions(), (WIDTH, PANEL_HEIGHT * 3));
    let changed = expected
        .into_raw()
        .chunks_exact(4)
        .zip(actual.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
        .count();
    assert!(changed <= 32, "text golden differs at {changed} pixels");
}

#[test]
fn lcd_uses_color_coverage_only_on_low_dpi_opaque_targets() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&Default::default())) else {
        eprintln!("SKIP: no offscreen WGPU adapter");
        return;
    };
    let feature = wgpu::Features::DUAL_SOURCE_BLENDING;
    if !adapter.features().contains(feature) || adapter.get_info().backend == wgpu::Backend::Gl {
        eprintln!("SKIP: adapter has no eligible dual-source blending");
        return;
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: feature,
        ..Default::default()
    }))
    .unwrap();
    let mut renderer = OffscreenRenderer::from_device_with_adapter(
        device,
        queue,
        &adapter,
        WIDTH,
        PANEL_HEIGHT,
        1,
    )
    .unwrap();
    register_font();
    let chromatic = |pixels: Vec<u8>| pixels.chunks_exact(4).any(|p| p[0] != p[1] || p[1] != p[2]);
    let scene = specimen(1.0);
    assert!(chromatic(renderer.render_rgba(&scene, None).unwrap()));
    assert!(!chromatic(
        renderer.render_rgba(&scene, Some([0.0; 4])).unwrap()
    ));
    renderer.renderer_mut().set_pixels_per_point(2.0);
    assert!(!chromatic(
        renderer.render_rgba(&specimen(2.0), None).unwrap()
    ));
}
