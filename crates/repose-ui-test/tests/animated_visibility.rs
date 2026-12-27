use repose_core::*;
use repose_ui::Box as RBox;
use repose_ui::anim_ext::{AnimatedVisibility, AnimatedVisibilityConfig};
use repose_ui_test::UiTest;

#[test]
fn animated_visibility_exit_shrinks_toward_the_end_while_fading() {
    let visible = signal(true);
    let v = visible.clone();
    let mut config = AnimatedVisibilityConfig::with_key("av_exit");
    config.exit = repose_ui::anim_ext::ExitTransition::fade_out()
        .and(repose_ui::anim_ext::ExitTransition::shrink_out());
    let ui = UiTest::new((300, 100), move || {
        AnimatedVisibility(
            v.get(),
            RBox(
                Modifier::new()
                    .size(Dp(200.0), Dp(50.0))
                    .background(Color::from_rgb(255, 0, 0)),
            ),
            config.clone(),
        )
    });
    ui.advance_frames(4);
    visible.set(false);
    ui.advance_frames(4);
    let nodes = &ui.frame().scene.nodes;
    let clip = nodes
        .iter()
        .find_map(|n| match n {
            SceneNode::PushClip { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("exit clip");
    let translate_x = nodes
        .iter()
        .find_map(|n| match n {
            SceneNode::PushTransform { transform } => Some(transform.translate_x),
            _ => None,
        })
        .unwrap_or(0.0);
    let alpha = nodes
        .iter()
        .find_map(|n| match n {
            SceneNode::Rect {
                brush: Brush::Solid(color),
                ..
            } => Some(color.3),
            _ => None,
        })
        .expect("item painted");
    assert!(clip.w < 190.0, "the exit clip shrinks: {clip:?}");
    assert!(
        translate_x < -1.0,
        "content stays anchored at the end, translate_x={translate_x}"
    );
    assert!(alpha < 255, "the exit fades, alpha={alpha}");
}
