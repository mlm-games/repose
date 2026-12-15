use std::rc::Rc;

use repose_core::{prelude::*, signal};
use repose_material::material3::{
    Carousel, CarouselConfig, SwipeToDismiss, SwipeToDismissConfig, SwipeToDismissState,
};
use repose_material::{Icon, material_symbols};
use repose_ui::{
    lazy::{LazyColumn, LazyRow},
    lazy_states::{LazyColumnConfig, LazyColumnState, LazyRowConfig, LazyRowState},
    *,
};

material_symbols! {
    check_circle    : '\u{F0BE}',
    circle          : '\u{EF4A}',
    notifications   : '\u{E7F5}',
}

use crate::ui::{Page, Section};

#[derive(Clone)]
struct Item {
    id: usize,
    title: String,
    done: bool,
}

fn make_items(count: usize) -> Vec<Item> {
    (0..count)
        .map(|i| Item {
            id: i,
            title: format!("Task #{}", i + 1),
            done: i % 3 == 0,
        })
        .collect()
}

/// icon over title card
fn cell_card(m: Modifier, icon: View, title: String, pad: Dp) -> View {
    Box(m).child(
        Column(
            Modifier::new()
                .fill_max_size()
                .justify_content(JustifyContent::CENTER)
                .align_items(AlignItems::CENTER)
                .padding(pad),
        )
        .child((
            icon,
            Text(title)
                .size(Sp(14.0))
                .single_line()
                .overflow_ellipsize(),
        )),
    )
}

pub fn screen() -> View {
    let items = remember_with_key("items", || signal(make_items(1_000)));
    let scroll = remember_with_key("lazy", LazyColumnState::new);
    let row_items = remember_with_key("row_items", || signal(make_items(50)));
    let row_scroll = remember_with_key("lazy_row", LazyRowState::new);
    let carousel_items = remember_with_key("carousel_items", || signal(make_items(20)));
    let carousel_scroll = remember_with_key("carousel_scroll", LazyRowState::new);

    let dismiss_items = remember_with_key("dismiss_items", || {
        signal(
            (0..10)
                .map(|i| format!("Notification #{}", i + 1))
                .collect::<Vec<_>>(),
        )
    });
    let dismiss_states = remember_with_key("dismiss_states", || {
        (0..10)
            .map(|_| Rc::new(SwipeToDismissState::new()))
            .collect::<Vec<_>>()
    });
    let dismissed = remember_with_key("dismissed", || signal(vec![false; 10]));

    let th = theme();

    Page(vec![
        Section("LazyColumn (Vertical)", {
            LazyColumn(
                items.get(),
                |it: &Item| it.id as u64,
                move |it, _| {
                    let th = theme();
                    let done_tint = th.primary.with_alpha(48);
                    Row(Modifier::new()
                        .fill_max_width()
                        .padding(Dp(12.0))
                        .align_items(AlignItems::CENTER)
                        .background(if it.done { done_tint } else { th.surface })
                        .border(Dp(1.0), th.outline, Dp(0.0)))
                    .child((
                        (if it.done {
                            Icon(Symbols::check_circle)
                        } else {
                            Icon(Symbols::circle)
                        })
                        .size(Sp(16.0))
                        .modifier(Modifier::new().padding(Dp(8.0))),
                        Text(it.title).modifier(Modifier::new().padding(Dp(4.0))),
                    ))
                },
                LazyColumnConfig {
                    state: scroll,
                    modifier: Modifier::new().fill_max_width().height(Dp(400.0)),
                    ..Default::default()
                },
            )
        }),
        Section("LazyColumn (Heterogeneous heights)", {
            let hetero_items: Vec<Item> = (0..200)
                .map(|i| Item {
                    id: i + 10_000,
                    title: format!("Row #{}", i + 1),
                    done: i % 2 == 0,
                })
                .collect();
            let hetero_scroll = remember_with_key("lazy_hetero", LazyColumnState::new);
            LazyColumn(
                hetero_items,
                |it: &Item| it.id as u64,
                move |it, _| {
                    let th = theme();
                    let bg = if it.done {
                        th.primary.with_alpha(48)
                    } else {
                        th.surface_container
                    };
                    let h = 48.0 + (it.id % 5) as f32 * 16.0;
                    Box(Modifier::new()
                        .fill_max_width()
                        .height(Dp(h))
                        .background(bg)
                        .border(Dp(1.0), th.outline_variant, Dp(0.0))
                        .padding(Dp(12.0))
                        .justify_content(JustifyContent::CENTER))
                    .child(Text(format!("{} (height = {}dp)", it.title, h as i32)))
                },
                LazyColumnConfig {
                    state: hetero_scroll,
                    modifier: Modifier::new().fill_max_width().height(Dp(400.0)),
                    ..Default::default()
                },
            )
        }),
        Section("LazyRow (Horizontal)", {
            LazyRow(
                row_items.get(),
                120.0,
                move |it, _| {
                    let th = theme();
                    let bg = if it.done {
                        th.primary.with_alpha(48)
                    } else {
                        th.surface_container
                    };
                    cell_card(
                        Modifier::new()
                            .width(Dp(120.0))
                            .height(Dp(140.0))
                            .background(bg)
                            .border(Dp(1.0), th.outline, Dp(0.0))
                            .clip_rounded(Dp(12.0)),
                        if it.done {
                            Icon(Symbols::check_circle).size(Sp(24.0))
                        } else {
                            Icon(Symbols::circle).size(Sp(24.0))
                        },
                        it.title,
                        Dp(8.0),
                    )
                },
                LazyRowConfig {
                    state: row_scroll,
                    modifier: Modifier::new().fill_max_width().height(Dp(160.0)),
                    ..Default::default()
                },
            )
        }),
        Section("Carousel (LazyRow + Peek)", {
            Carousel(
                carousel_items.get(),
                160.0,
                24.0,
                carousel_scroll,
                move |it, _| {
                    let th = theme();
                    cell_card(
                        Modifier::new()
                            .fill_max_width()
                            .height(Dp(160.0))
                            .background(th.primary.with_alpha(32))
                            .clip_rounded(Dp(16.0)),
                        Text(if it.done { "★" } else { "☆" }).size(Sp(32.0)),
                        it.title,
                        Dp(12.0),
                    )
                },
                CarouselConfig {
                    modifier: Modifier::new().fill_max_width().height(Dp(180.0)),
                },
            )
        }),
        Section("SwipeToDismiss", {
            let vis: Vec<View> = dismiss_items
                .get()
                .into_iter()
                .enumerate()
                .filter(|(i, _)| !dismissed.get()[*i])
                .map(|(i, msg)| {
                    let state = dismiss_states[i].clone();
                    let is_dismissed = dismissed.clone();
                    SwipeToDismiss(
                        state,
                        Some(Rc::new(move || {
                            let mut d = is_dismissed.get();
                            d[i] = true;
                            is_dismissed.set(d);
                        })),
                        // Background (revealed behind content when swiping)
                        Box(Modifier::new()
                            .fill_max_width()
                            .fill_max_height()
                            .background(th.error)
                            .padding(Dp(16.0))
                            .justify_content(JustifyContent::END)
                            .align_items(AlignItems::CENTER))
                        .child(Text("Delete").color(th.on_error).size(Sp(16.0))),
                        // Foreground content (draggable)
                        Box(Modifier::new()
                            .fill_max_width()
                            .background(th.surface_container)
                            .border(Dp(1.0), th.outline_variant, Dp(0.0))
                            .padding(Dp(16.0)))
                        .child(
                            Row(Modifier::new().align_items(AlignItems::CENTER)).child((
                                Icon(Symbols::notifications).size(Sp(20.0)),
                                Box(Modifier::new().width(Dp(12.0)).height(Dp(1.0))),
                                Column(Modifier::new()).child((
                                    Text(msg)
                                        .size(th.typography.body_large)
                                        .color(th.on_surface),
                                    Text("Swipe left to dismiss")
                                        .size(th.typography.body_small)
                                        .color(th.on_surface_variant),
                                )),
                            )),
                        ),
                        Modifier::new().fill_max_width(),
                        SwipeToDismissConfig {
                            enable_dismiss_from_start_to_end: false,
                            ..Default::default()
                        },
                    )
                })
                .collect();

            if vis.is_empty() {
                Column(
                    Modifier::new()
                        .padding(Dp(24.0))
                        .align_items(AlignItems::CENTER),
                )
                .child(
                    Text("All dismissed! 🎉")
                        .size(Sp(18.0))
                        .color(th.on_surface_variant),
                )
            } else {
                Column(Modifier::new().fill_max_width()).with_children(vis)
            }
        }),
    ])
}
