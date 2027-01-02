//! Additional tests for the view tree.

#[cfg(test)]
mod tests {
    use crate::ViewTree;
    use repose_core::{
        Color, DrawStyle, FontStyle, FontWeight, Modifier, Sp, TextAlign, TextDecoration,
        TextOverflow, UnitExt, View, ViewKind,
    };

    fn make_text(s: &str) -> View {
        View::new(
            0,
            ViewKind::Text {
                inline_content: None,
                text: s.to_string(),
                color: Color::WHITE,
                font_size: 16.0.sp(),
                soft_wrap: true,
                max_lines: None,
                min_lines: 1,
                overflow: TextOverflow::Visible,
                font_family: None,
                annotations: None,
                text_align: TextAlign::Unspecified,
                font_weight: FontWeight::NORMAL,
                font_style: FontStyle::Normal,
                text_decoration: TextDecoration::default(),
                letter_spacing: Sp::ZERO,
                line_height: Sp::ZERO,
                url: None,
                font_variation_settings: None,
                draw_style: DrawStyle::Fill,
            },
        )
    }

    fn make_box() -> View {
        View::new(0, ViewKind::Box)
    }

    fn make_column() -> View {
        View::new(0, ViewKind::Column)
    }

    #[test]
    fn test_deep_tree() {
        let mut tree = ViewTree::new();

        let mut current = make_text("Leaf");
        for _ in 0..10 {
            current = make_box().with_children(vec![current]);
        }

        tree.update(&current);
        assert_eq!(tree.len(), 11);
    }

    #[test]
    fn test_wide_tree() {
        let mut tree = ViewTree::new();

        let children: Vec<View> = (0..100)
            .map(|i| make_text(&format!("Item {}", i)))
            .collect();

        let root = make_column().with_children(children);
        tree.update(&root);

        assert_eq!(tree.len(), 101); // 1 column + 100 text
    }

    #[test]
    fn test_incremental_add_child() {
        let mut tree = ViewTree::new();

        // Start with 2 children
        let root1 = make_column().with_children(vec![
            make_text("A").modifier(Modifier::new().key(1)),
            make_text("B").modifier(Modifier::new().key(2)),
        ]);
        tree.update(&root1);
        assert_eq!(tree.len(), 3);

        // Add a third child
        let root2 = make_column().with_children(vec![
            make_text("A").modifier(Modifier::new().key(1)),
            make_text("B").modifier(Modifier::new().key(2)),
            make_text("C").modifier(Modifier::new().key(3)),
        ]);
        tree.update(&root2);
        assert_eq!(tree.len(), 4);
        assert_eq!(tree.stats.created_nodes, 1); // Only C was created
    }

    #[test]
    fn test_incremental_remove_child() {
        let mut tree = ViewTree::new();

        // Start with 3 children
        let root1 = make_column().with_children(vec![
            make_text("A").modifier(Modifier::new().key(1)),
            make_text("B").modifier(Modifier::new().key(2)),
            make_text("C").modifier(Modifier::new().key(3)),
        ]);
        tree.update(&root1);
        assert_eq!(tree.len(), 4);

        let root2 = make_column().with_children(vec![
            make_text("A").modifier(Modifier::new().key(1)),
            make_text("C").modifier(Modifier::new().key(3)),
        ]);
        tree.update(&root2);
        assert_eq!(tree.len(), 3);
        assert_eq!(tree.stats.removed_nodes, 1); // B was removed
    }

    #[test]
    fn test_dirty_propagation() {
        let mut tree = ViewTree::new();

        let root =
            make_column().with_children(vec![make_box().with_children(vec![make_text("Deep")])]);
        tree.update(&root);
        tree.clear_dirty();

        // Change the deep text
        let root2 =
            make_column().with_children(vec![make_box().with_children(vec![make_text("Changed")])]);
        tree.update(&root2);

        // All ancestors should be dirty
        assert!(tree.dirty_nodes().len() >= 3);
    }

    #[test]
    fn test_layout_cache_invalidation() {
        let mut tree = ViewTree::new();

        let root = make_text("Hello");
        let root_id = tree.update(&root);

        // Set layout cache
        tree.set_layout(
            root_id,
            repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 20.0,
            },
            repose_core::Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 20.0,
            },
            crate::LayoutConstraints::default(),
        );

        assert!(tree.get(root_id).unwrap().has_valid_layout());

        // Change content
        let root2 = make_text("Changed");
        tree.update(&root2);

        // Cache should be invalidated
        assert!(!tree.get(root_id).unwrap().has_valid_layout());
    }

    struct SimpleRng(u64);

    impl SimpleRng {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: usize) -> usize {
            (self.next_u64() % n as u64) as usize
        }
    }

    #[test]
    fn keyed_reconcile_matches_naive_model_under_random_ops() {
        use std::collections::{HashMap, HashSet};

        let mut tree = ViewTree::new();
        let mut rng = SimpleRng(0x9E37_79B9_7F4A_7C15);
        let mut model: Vec<(u64, String)> = (1..=8u64).map(|k| (k, format!("Item {k}"))).collect();
        let mut next_key = 9u64;
        let mut ids_by_key: HashMap<u64, crate::NodeId> = HashMap::new();

        for step in 0..200 {
            match rng.below(6) {
                0 => {
                    for i in (1..model.len()).rev() {
                        let j = rng.below(i + 1);
                        model.swap(i, j);
                    }
                }
                1 => model.reverse(),
                2 => {
                    let at = rng.below(model.len() + 1);
                    model.insert(at, (next_key, format!("Item {next_key}")));
                    next_key += 1;
                }
                3 => {
                    if model.len() > 1 {
                        let at = rng.below(model.len());
                        model.remove(at);
                    }
                }
                4 => {
                    if model.len() > 1 {
                        let a = rng.below(model.len());
                        let b = rng.below(model.len());
                        model.swap(a, b);
                    }
                }
                _ => {
                    if !model.is_empty() {
                        let at = rng.below(model.len());
                        model[at].1 = format!("Item {} v{step}", model[at].0);
                    }
                }
            }

            let root = make_column().with_children(
                model
                    .iter()
                    .map(|(key, text)| make_text(text).modifier(Modifier::new().key(*key)))
                    .collect(),
            );
            let root_id = tree.update(&root);
            assert_eq!(tree.len(), model.len() + 1, "step {step} tree size");

            let root_node = tree.get(root_id).expect("root node");
            assert_eq!(
                root_node.children.len(),
                model.len(),
                "step {step} child count"
            );
            let mut seen_ids = HashSet::new();
            for (child_id, (key, text)) in root_node.children.iter().zip(&model) {
                assert!(seen_ids.insert(*child_id), "step {step} duplicate child id");
                let child = tree.get(*child_id).expect("child node");
                assert_eq!(
                    child.parent,
                    Some(root_id),
                    "step {step} parent of key {key}"
                );
                assert_eq!(child.modifier.key, Some(*key), "step {step} child key");
                match &*child.kind {
                    ViewKind::Text {
                        inline_content: None,
                        text: actual,
                        ..
                    } => {
                        assert_eq!(actual, text, "step {step} text for key {key}");
                    }
                    other => panic!("step {step} key {key} has non-text kind {other:?}"),
                }
                if let Some(prev_id) = ids_by_key.get(key) {
                    assert_eq!(
                        child_id, prev_id,
                        "step {step} key {key} node identity changed across a surviving frame"
                    );
                }
            }
            ids_by_key = root_node
                .children
                .iter()
                .zip(&model)
                .map(|(id, (key, _))| (*key, *id))
                .collect();
        }
    }

    #[test]
    fn a_keyed_subcompose_does_not_adopt_an_unrelated_sibling() {
        use std::sync::Arc;

        let make = |key: u64| {
            make_column().with_children(vec![
                View::new(
                    0,
                    ViewKind::SubcomposeLayout {
                        content: Arc::new(|_scope| Vec::new()),
                    },
                )
                .modifier(Modifier::new().key(key)),
                make_text("plain"),
            ])
        };
        let mut tree = ViewTree::new();
        let root = tree.update(&make(1));
        let plain_before = tree.get(root).unwrap().children[1];
        let root = tree.update(&make(2));
        let plain_after = tree.get(root).unwrap().children[1];
        assert_eq!(
            plain_before, plain_after,
            "a keyed subcompose with a new key must not take its sibling's node"
        );
    }

    #[test]
    fn measured_subtree_hash_tracks_size_inputs_and_refuses_closures() {
        use std::rc::Rc;

        let row = |text: &str| make_column().with_children(vec![make_text(text)]);
        let hash = |view: &View| crate::hash_measured_subtree(view);
        assert!(hash(&row("a")).is_some());
        assert_eq!(hash(&row("a")), hash(&row("a")));
        assert_ne!(hash(&row("a")), hash(&row("a longer label")));

        let mut padded = row("a");
        padded.children[0].modifier = Modifier::new().padding(4.0.dp());
        assert_ne!(hash(&row("a")), hash(&padded));

        let mut narrowed = row("a");
        narrowed.children[0].modifier.max_width_fraction = Some(0.5);
        assert_ne!(hash(&row("a")), hash(&narrowed));

        // A nested closure can return a new size for equal hashes.
        let mut custom = row("a");
        custom.children[0].modifier.layout = Some(Rc::new(|_| (1.0.dp(), 1.0.dp())));
        assert_eq!(hash(&custom), None);

        let mut hidden = row("a");
        hidden.children[0].modifier.visible = Some(false);
        assert_eq!(hash(&hidden), None);
    }
}
