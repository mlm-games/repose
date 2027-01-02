//! CPU cost of turning a `Scene` into GPU commands.
//! `cargo run --release -p repose-render-wgpu --example render_bench`
use repose_core::{Brush, Color, Px, Rect, Scene, SceneNode, TextPaintStyle};
use repose_render_wgpu::offscreen::OffscreenRenderer;
use std::hash::{Hash, Hasher};

fn scene(n: usize, backgrounds: bool, tick: usize) -> Scene {
    let mut scene = Scene {
        clear_color: Color(255, 255, 255, 255),
        nodes: vec![],
    };
    for i in 0..n {
        let rect = Rect {
            x: 8.0 + (i % 12) as f32 * 105.0,
            y: 4.0 + (i / 12) as f32 * 14.0,
            w: 100.0,
            h: 13.0,
        };
        if backgrounds {
            scene.nodes.push(SceneNode::Rect {
                rect,
                radius: [Px(2.0); 4],
                brush: Brush::Solid(Color(230, 230, (i % 255) as u8, 255)),
            });
        }
        let text = if i == 0 {
            format!("Tick {tick}")
        } else {
            format!("Label {i}")
        };
        scene.nodes.push(SceneNode::Text {
            rect,
            text: text.into(),
            color: Color(20, 20, 20, 255),
            size: Px(11.0),
            style: TextPaintStyle::default(),
        });
    }
    scene
}

fn main() {
    let mut r = OffscreenRenderer::new_blocking(1280, 1500, 1).expect("adapter");
    for (name, n, bg) in [
        ("labels_300", 300, false),
        ("labels_1200", 1200, false),
        ("rows_300", 300, true),
        ("rows_1200", 1200, true),
    ] {
        let (mut build, mut total, mut h) = (
            vec![],
            vec![],
            std::collections::hash_map::DefaultHasher::new(),
        );
        for i in 0..33 {
            let s = scene(n, bg, i);
            let t = std::time::Instant::now();
            let px = r.render_rgba(&s, None).unwrap();
            if i >= 3 {
                total.push(t.elapsed().as_secs_f64() * 1e3);
                build.push(r.renderer().last_render_stats().build_ms as f64);
            }
            px.hash(&mut h);
        }
        build.sort_by(f64::total_cmp);
        total.sort_by(f64::total_cmp);
        let s = r.renderer().last_render_stats();
        println!(
            "{{\"name\":\"{name}\",\"cmds\":{},\"build_ms\":{:.3},\"total_ms\":{:.2},\"uploaded\":{},\"hash\":\"{:016x}\"}}",
            s.cmds,
            build[15],
            total[15],
            s.uploaded_bytes,
            h.finish()
        );
    }
}
