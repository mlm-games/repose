use std::rc::Rc;

use repose_core::prelude::*;
use repose_material::material3::dialog::{DatePickerDialog, DialogState, TimePickerDialog};
use repose_material::material3::{
    BottomSheet, BottomSheetConfig, Button, ButtonConfig, ButtonGroup, ButtonGroupScope,
    DatePickerDialogConfig, DatePickerState, DropdownMenu, DropdownMenuConfig, DropdownMenuEntry,
    DropdownMenuItem, DropdownMenuSubmenu, HorizontalMultiBrowseCarousel, MenuState,
    ModalBottomSheet, MultiBrowseCarouselConfig, NavRailItem, NavigationRail, NavigationRailConfig,
    SegmentConfig, SegmentedButton, SegmentedButtonConfig, SheetState, SplitButtonConfig,
    SplitButtonLayout, SplitButtonLeadingButton, SplitButtonTonalLeadingButton,
    SplitButtonTonalTrailingToggleButton, SplitButtonTrailingButton,
    SplitButtonTrailingToggleButton, TextButton, TimePickerDialogConfig, TimePickerState,
};
use repose_material::{Icon, material_symbols};

material_symbols! {
    cloud          : '\u{F15C}',
    settings       : '\u{E8B8}',
    shopping_cart  : '\u{E8CC}',
    star           : '\u{F09A}',
    expand_more    : '\u{E5CF}',
}
use repose_ui::scroll::remember_horizontal_scroll_state;
use repose_ui::{
    anim::{animate_f32, animate_keyframes},
    *,
};
use web_time::Duration;

use crate::ui::{Page, Section, sp};

fn rail_item(
    label: &str,
    icon: View,
    sel: impl Fn() + 'static,
    badge: Option<View>,
) -> NavRailItem {
    NavRailItem {
        label_view: None,
        icon,
        label: Some(label.into()),
        always_show_label: true,
        disabled_icon_color: None,
        disabled_label_color: None,
        on_click: Rc::new(sel),
        badge,
        enabled: true,
        interaction_source: None,
    }
}

pub fn screen() -> View {
    // DropdownMenu state
    let menu_state = remember(MenuState::new);
    let menu_label = remember(|| signal("Choose…".to_string()));

    // BottomSheet state
    let sheet_state = remember(|| SheetState::new(Dp(200.0)));
    let old_sheet_state = remember(|| signal(false));

    let browse_state = remember_horizontal_scroll_state("m3_multibrowse");

    // Date / time picker state
    let date_state = remember(|| DatePickerState::new(2026, 5, 29));
    let date_dialog_state = remember(DialogState::new);
    let date_result = remember(|| signal("Not set".to_string()));
    let time_state = remember(|| TimePickerState::new(14, 30));
    let time_dialog_state = remember(DialogState::new);
    let time_result = remember(|| signal("Not set".to_string()));

    use repose_core::animation::KeyframesSpec;
    let kf_val = animate_keyframes(
        "m3_kf",
        KeyframesSpec::new(vec![
            (0.0, 20.0),
            (0.25, 120.0),
            (0.5, 60.0),
            (0.75, 140.0),
            (1.0, 100.0),
        ]),
        AnimationSpec::tween(Duration::from_millis(800), Easing::EaseOut)
            .repeated(RepeatableSpec::infinite()),
    );
    let anim_target = remember(|| signal(0.0f32));
    let split_action = remember(|| signal("No split-button action yet".to_string()));
    let anim_val = animate_f32(
        "m3_demo_anim",
        anim_target.get(),
        AnimationSpec::tween(Duration::from_millis(600), Easing::FastOutSlowIn),
    );

    let rail_selected = remember(|| signal(0usize));
    let th = theme();

    let menu_items: Vec<DropdownMenuEntry> = vec![
        DropdownMenuEntry::Item(DropdownMenuItem::new("Item 1", {
            let l = menu_label.clone();
            move || l.set("Item 1".to_string())
        })),
        DropdownMenuEntry::Item(DropdownMenuItem::new("Item 2", {
            let l = menu_label.clone();
            move || l.set("Item 2".to_string())
        })),
        DropdownMenuEntry::Item(
            DropdownMenuItem::new("Item 3 (disabled)", || {
                log::info!("disabled menu item invoked")
            })
            .disabled(),
        ),
        DropdownMenuEntry::Divider,
        DropdownMenuEntry::Submenu(DropdownMenuSubmenu::new(
            "More",
            vec![
                DropdownMenuEntry::Item(DropdownMenuItem::new("Item 4", {
                    let l = menu_label.clone();
                    move || l.set("Item 4".to_string())
                })),
                DropdownMenuEntry::Item(DropdownMenuItem::new("Item 5", {
                    let l = menu_label.clone();
                    move || l.set("Item 5".to_string())
                })),
            ],
        )),
    ];

    Page(vec![
        Section(
            "DropdownMenu",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Text(format!("Selected: {}", menu_label.get()))
                    .color(th.on_surface)
                    .size(th.typography.body_medium),
                DropdownMenu(
                    menu_state.clone(),
                    Modifier::new().fill_max_width(),
                    Button(
                        Modifier::new(),
                        {
                            let s = menu_state.clone();
                            move || s.open()
                        },
                        ButtonConfig::default(),
                        || Text(menu_label.get().clone()).size(th.typography.body_large),
                    ),
                    menu_items.clone(),
                    DropdownMenuConfig::default(),
                ),
            )),
        ),
        Section(
            "Modal Bottom Sheet",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Button(
                    Modifier::new().fill_max_width(),
                    {
                        let s = sheet_state.clone();
                        move || s.show()
                    },
                    ButtonConfig::default(),
                    || Text("Open Bottom Sheet"),
                ),
                ModalBottomSheet(
                    sheet_state.clone(),
                    Modifier::new(),
                    Column(Modifier::new().padding(sp::XL).gap(sp::SM)).child((
                        Text("Sheet Content").color(th.on_surface).size(Sp(18.0)),
                        Text("This is a modal bottom sheet with a drag handle.")
                            .color(th.on_surface_variant),
                        TextButton(
                            Modifier::new(),
                            {
                                let s = sheet_state.clone();
                                move || s.dismiss()
                            },
                            ButtonConfig::default(),
                            || Text("Dismiss"),
                        ),
                    )),
                    BottomSheetConfig::default(),
                ),
            )),
        ),
        Section(
            "Multi-Browse Carousel",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                HorizontalMultiBrowseCarousel(
                    (1..=10).map(|i| format!("Item {i}")).collect::<Vec<_>>(),
                    browse_state.clone(),
                    |label, i| {
                        let th = theme();
                        let (bg, fg) = match i % 4 {
                            0 => (th.primary_container, th.on_primary_container),
                            1 => (th.secondary_container, th.on_secondary_container),
                            2 => (th.tertiary_container, th.on_tertiary_container),
                            _ => (th.error_container, th.on_error_container),
                        };
                        Box(Modifier::new()
                            .fill_max_size()
                            .background(bg)
                            .clip_rounded(Dp(16.0))
                            .align_items(AlignItems::CENTER)
                            .justify_content(JustifyContent::CENTER))
                        .child(Text(label).color(fg).size(th.typography.title_medium))
                    },
                    MultiBrowseCarouselConfig {
                        modifier: Modifier::new().fill_max_width().height(Dp(160.0)),
                        preferred_item_width: Dp(174.0),
                        ..Default::default()
                    },
                ),
            )),
        ),
        Section(
            "Simple Bottom Sheet (animated)",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Button(
                    Modifier::new().fill_max_width(),
                    {
                        let s = old_sheet_state.clone();
                        move || s.set(!s.get())
                    },
                    ButtonConfig::default(),
                    {
                        let s = old_sheet_state.clone();
                        move || Text(if s.get() { "Hide Sheet" } else { "Show Sheet" })
                    },
                ),
                BottomSheet(
                    old_sheet_state.get(),
                    {
                        let s = old_sheet_state.clone();
                        move || s.set(false)
                    },
                    Modifier::new()
                        .fill_max_width()
                        .background(th.surface_container_low)
                        .padding(sp::XL),
                    Text("This is a simple animated bottom sheet."),
                    BottomSheetConfig::default(),
                ),
            )),
        ),
        Section(
            "DatePicker + TimePicker",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Button(
                    Modifier::new().fill_max_width(),
                    {
                        let s = date_dialog_state.clone();
                        move || s.show()
                    },
                    ButtonConfig::default(),
                    || Text("Pick Date"),
                ),
                Text(format!("Date: {}", date_result.get()))
                    .color(th.on_surface)
                    .size(th.typography.body_medium),
                Button(
                    Modifier::new().fill_max_width(),
                    {
                        let s = time_dialog_state.clone();
                        move || s.show()
                    },
                    ButtonConfig::default(),
                    || Text("Pick Time"),
                ),
                Text(format!("Time: {}", time_result.get()))
                    .color(th.on_surface)
                    .size(th.typography.body_medium),
                DatePickerDialog(
                    date_dialog_state.clone(),
                    date_state.clone(),
                    Rc::new({
                        let r = date_result.clone();
                        let s = date_dialog_state.clone();
                        move |y, m, d| {
                            r.set(format!("{}-{:02}-{:02}", y, m, d));
                            s.dismiss();
                        }
                    }),
                    Rc::new({
                        let s = date_dialog_state.clone();
                        move || s.dismiss()
                    }),
                    DatePickerDialogConfig::default(),
                ),
                TimePickerDialog(
                    time_dialog_state.clone(),
                    time_state.clone(),
                    Rc::new({
                        let r = time_result.clone();
                        let s = time_dialog_state.clone();
                        move |h, m| {
                            r.set(format!("{:02}:{:02}", h, m));
                            s.dismiss();
                        }
                    }),
                    Rc::new({
                        let s = time_dialog_state.clone();
                        move || s.dismiss()
                    }),
                    TimePickerDialogConfig::default(),
                ),
            )),
        ),
        Section(
            "NavigationRail",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Text(format!("Selected: Item {}", rail_selected.get() + 1))
                    .color(th.on_surface)
                    .size(th.typography.body_medium),
                Row(Modifier::new().fill_max_width().height(Dp(400.0)).border(
                    Dp(1.0),
                    th.outline,
                    Dp(8.0),
                ))
                .child(NavigationRail(
                    rail_selected.get(),
                    vec![
                        rail_item(
                            "Favorites",
                            Icon(Symbols::star).size(Sp(20.0)),
                            {
                                let s = rail_selected.clone();
                                move || s.set(0)
                            },
                            None,
                        ),
                        rail_item(
                            "Cloud",
                            Icon(Symbols::cloud).size(Sp(20.0)),
                            {
                                let s = rail_selected.clone();
                                move || s.set(1)
                            },
                            None,
                        ),
                        rail_item(
                            "Settings",
                            Icon(Symbols::settings).size(Sp(20.0)),
                            {
                                let s = rail_selected.clone();
                                move || s.set(2)
                            },
                            Some(Box(Modifier::new()
                                .size(Dp(8.0), Dp(8.0))
                                .background(th.error)
                                .clip_rounded(Dp(4.0)))),
                        ),
                        rail_item(
                            "Cart",
                            Icon(Symbols::shopping_cart).size(Sp(20.0)),
                            {
                                let s = rail_selected.clone();
                                move || s.set(3)
                            },
                            Some(
                                Box(Modifier::new()
                                    .min_width(Dp(16.0))
                                    .height(Dp(16.0))
                                    .background(th.error)
                                    .clip_rounded(Dp(8.0))
                                    .align_items(AlignItems::CENTER)
                                    .justify_content(JustifyContent::CENTER))
                                .child(Text("3").color(th.on_error).size(Sp(10.0)).single_line()),
                            ),
                        ),
                    ],
                    None,
                    None,
                    NavigationRailConfig::default(),
                )),
            )),
        ),
        Section(
            "SegmentedButton",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child({
                let seg_sel = remember(|| signal(0usize));
                SegmentedButton(
                    &[seg_sel.get()],
                    vec![
                        SegmentConfig {
                            label: "Day".into(),
                            icon: None,
                            on_click: Rc::new({
                                let s = seg_sel.clone();
                                move || s.set(0)
                            }),
                            enabled: true,
                            ..Default::default()
                        },
                        SegmentConfig {
                            label: "Week".into(),
                            icon: None,
                            on_click: Rc::new({
                                let s = seg_sel.clone();
                                move || s.set(1)
                            }),
                            enabled: true,
                            ..Default::default()
                        },
                        SegmentConfig {
                            label: "Month".into(),
                            icon: None,
                            on_click: Rc::new({
                                let s = seg_sel.clone();
                                move || s.set(2)
                            }),
                            enabled: true,
                            ..Default::default()
                        },
                    ],
                    SegmentedButtonConfig::default(),
                )
            }),
        ),
        Section(
            "SplitButtonLayout",
            Column(Modifier::new().padding(sp::MD).gap(sp::LG)).child((
                Column(Modifier::new().gap(sp::SM)).child((
                    Text("Filled SplitButton (with toggleable trailing)")
                        .size(Sp(14.0))
                        .color(th.on_surface_variant),
                    {
                        let checked = remember(|| signal(false));
                        SplitButtonLayout(
                            SplitButtonLeadingButton(
                                Modifier::new(),
                                {
                                    let action = split_action.clone();
                                    move || action.set("Action".to_string())
                                },
                                ButtonConfig::default(),
                                || Text("Action"),
                            ),
                            SplitButtonTrailingToggleButton(
                                checked.get(),
                                {
                                    let c = checked.clone();
                                    move |v| c.set(v)
                                },
                                Modifier::new(),
                                Default::default(),
                                move |chk| {
                                    Icon(Symbols::settings).size(if chk {
                                        Sp(22.0)
                                    } else {
                                        Sp(18.0)
                                    })
                                },
                            ),
                            SplitButtonConfig::default(),
                        )
                    },
                )),
                Column(Modifier::new().gap(sp::SM)).child((
                    Text("Tonal SplitButton")
                        .size(Sp(14.0))
                        .color(th.on_surface_variant),
                    {
                        let checked = remember(|| signal(false));
                        SplitButtonLayout(
                            SplitButtonTonalLeadingButton(
                                Modifier::new(),
                                {
                                    let action = split_action.clone();
                                    move || action.set("Filter".to_string())
                                },
                                ButtonConfig::default(),
                                || Text("Filter"),
                            ),
                            SplitButtonTonalTrailingToggleButton(
                                checked.get(),
                                {
                                    let c = checked.clone();
                                    move |v| c.set(v)
                                },
                                Modifier::new(),
                                Default::default(),
                                move |chk| {
                                    Icon(Symbols::settings).size(if chk {
                                        Sp(22.0)
                                    } else {
                                        Sp(18.0)
                                    })
                                },
                            ),
                            SplitButtonConfig::default(),
                        )
                    },
                )),
                Column(Modifier::new().gap(sp::SM)).child((
                    Text("SplitButton with DropdownMenu")
                        .size(Sp(14.0))
                        .color(th.on_surface_variant),
                    {
                        let split_menu = remember(MenuState::new);
                        let split_menu_items: Vec<DropdownMenuEntry> = vec![
                            DropdownMenuEntry::Item(DropdownMenuItem::new("Save as PDF", {
                                let m = split_menu.clone();
                                move || m.dismiss()
                            })),
                            DropdownMenuEntry::Item(DropdownMenuItem::new("Save as DOCX", {
                                let m = split_menu.clone();
                                move || m.dismiss()
                            })),
                            DropdownMenuEntry::Divider,
                            DropdownMenuEntry::Item(DropdownMenuItem::new("Export as CSV", {
                                let m = split_menu.clone();
                                move || m.dismiss()
                            })),
                        ];
                        SplitButtonLayout(
                            SplitButtonLeadingButton(
                                Modifier::new(),
                                {
                                    let action = split_action.clone();
                                    move || action.set("Save".to_string())
                                },
                                ButtonConfig::default(),
                                || Text("Save"),
                            ),
                            DropdownMenu(
                                split_menu.clone(),
                                Modifier::new(),
                                SplitButtonTrailingButton(
                                    Modifier::new(),
                                    move || split_menu.open(),
                                    ButtonConfig::default(),
                                    || Icon(Symbols::expand_more).size(Sp(18.0)),
                                ),
                                split_menu_items.clone(),
                                DropdownMenuConfig::default(),
                            ),
                            SplitButtonConfig::default(),
                        )
                    },
                )),
                Text(format!("Last split action: {}", split_action.get()))
                    .size(Sp(13.0))
                    .color(th.on_surface_variant),
            )),
        ),
        Section(
            "ButtonGroup",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child({
                let sel = remember(|| signal(0usize));
                ButtonGroup(
                    Modifier::new().fill_max_width(),
                    Dp(8.0),
                    move |scope: &mut ButtonGroupScope| {
                        let s = sel.clone();
                        scope.clickable_item(move || s.set(0), "First".into(), None);
                        let s = sel.clone();
                        scope.clickable_item(move || s.set(1), "Second".into(), None);
                        let s = sel.clone();
                        scope.clickable_item(move || s.set(2), "Third".into(), None);
                    },
                )
            }),
        ),
        Section(
            "Animation: Keyframes (animate_keyframes)",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Text("Keyframe animation bouncing between sizes")
                    .size(Sp(14.0))
                    .color(th.on_surface_variant),
                Box(Modifier::new()
                    .size(Dp(kf_val), Dp(24.0))
                    .background(th.primary)
                    .clip_rounded(Dp(4.0))),
            )),
        ),
        Section(
            "Animation: Tween (animate_f32)",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child((
                Button(
                    Modifier::new().fill_max_width(),
                    {
                        let t = anim_target.clone();
                        move || t.set(rand_val())
                    },
                    ButtonConfig::default(),
                    || Text("Animate to random"),
                ),
                Box(Modifier::new()
                    .size(Dp(anim_val * 100.0 + 20.0), Dp(20.0))
                    .background(th.tertiary)
                    .clip_rounded(Dp(4.0))),
            )),
        ),
        Section(
            "Font Loading",
            Column(Modifier::new().padding(sp::MD).gap(sp::SM)).child({
                let font_name = remember(|| signal(String::new()));
                let font_family = remember(|| signal(None::<&'static str>));
                (
                    Button(
                        Modifier::new().fill_max_width(),
                        {
                            let fn2 = font_name.clone();
                            let ff2 = font_family.clone();
                            move || {
                                let fn2 = fn2.clone();
                                let ff2 = ff2.clone();
                                let future = async move {
                                    use rlobkit_dialogs::picker::OpenFileOptions;
                                    use rlobkit_dialogs::{RlobKit, RlobKitMode, RlobKitType};
                                    match RlobKit::open_file_picker(OpenFileOptions {
                                        file_type: RlobKitType::Custom {
                                            extensions: vec!["ttf".to_string(), "otf".to_string()],
                                            mime_types: vec![
                                                "font/ttf".to_string(),
                                                "font/otf".to_string(),
                                            ],
                                        },
                                        mode: RlobKitMode::Single,
                                        title: Some("Select a font file".to_string()),
                                        initial_directory: None,
                                    })
                                    .await
                                    {
                                        Ok(Some(mut files)) => {
                                            if let Some(file) = files.pop() {
                                                match file.read_bytes() {
                                                    Ok(bytes) => {
                                                        let family =
                                                            repose_text::font_family_name(&bytes)
                                                                .unwrap_or_else(|| {
                                                                    file.name().to_string()
                                                                });
                                                        repose_text::register_font_data(&bytes);
                                                        let family: &'static str =
                                                            Box::leak(family.into_boxed_str());
                                                        ff2.set(Some(family));
                                                        fn2.set(format!("Loaded: {family}"));
                                                    }
                                                    Err(e) => {
                                                        fn2.set(format!("Error: {e}"));
                                                    }
                                                }
                                            }
                                        }
                                        Ok(None) => {}
                                        Err(e) => fn2.set(format!("Error: {e}")),
                                    }
                                };
                                #[cfg(not(target_arch = "wasm32"))]
                                pollster::block_on(future);
                                #[cfg(target_arch = "wasm32")]
                                wasm_bindgen_futures::spawn_local(future);
                            }
                        },
                        ButtonConfig::default(),
                        || Text("Pick Font File"),
                    ),
                    Text(font_name.get())
                        .color(th.on_surface)
                        .size(th.typography.body_medium),
                    {
                        let ff = font_family.get();
                        if let Some(family) = ff {
                            Text("The quick brown fox jumps over the lazy dog 1234567890")
                                .font_family(family)
                                .color(th.primary)
                                .size(th.typography.body_large)
                        } else {
                            Box(Modifier::new())
                        }
                    },
                )
            }),
        ),
    ])
}

fn rand_val() -> f32 {
    use web_time::{SystemTime, UNIX_EPOCH};
    let t = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    ((t % 1000) as f32) / 1000.0
}
