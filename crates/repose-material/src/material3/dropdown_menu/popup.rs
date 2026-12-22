use super::position::MenuBounds;
use super::*;
use repose_ui::overlay::FocusReturn;

pub(super) struct MenuContent {
    pub state: Rc<MenuState>,
    pub items: Vec<DropdownMenuEntry>,
    pub config: DropdownMenuConfig,
    pub theme: Theme,
    pub on_expanded_change: Option<Rc<dyn Fn(bool)>>,
    pub trigger_key: Option<Rc<dyn Fn(KeyEvent) -> bool>>,
}

impl MenuContent {
    fn dismiss(&self) {
        if self.state.is_open() {
            self.state.dismiss();
            if let Some(change) = &self.on_expanded_change {
                change(false);
            }
        }
    }
}

struct Child {
    index: usize,
    header: FocusRequester,
    latched: bool,
    focus_pending: bool,
    close_timer: Option<TimerHandle>,
}

#[derive(Default)]
struct MenuPath {
    children: RefCell<Vec<Child>>,
}

impl MenuPath {
    fn enter(&self, depth: usize) {
        for child in self.children.borrow_mut().iter_mut().take(depth) {
            child.close_timer.take();
        }
    }

    fn close(&self, depth: usize, restore: bool) {
        let mut children = self.children.borrow_mut();
        if restore && let Some(child) = children.get(depth) {
            child.header.request_focus();
        }
        children.truncate(depth);
        request_frame();
    }

    fn open(
        &self,
        depth: usize,
        index: usize,
        header: FocusRequester,
        latched: bool,
        keyboard: bool,
    ) {
        self.enter(depth + 1);
        let mut children = self.children.borrow_mut();
        if depth > children.len() {
            return;
        }
        if let Some(current) = children.get(depth)
            && current.index == index
        {
            if !latched {
                return;
            }
            if current.latched && !keyboard {
                children.truncate(depth);
                request_frame();
                return;
            }
        }
        children.truncate(depth);
        children.push(Child {
            index,
            header,
            latched,
            focus_pending: keyboard,
            close_timer: None,
        });
        request_frame();
    }

    fn schedule_close(self: &Rc<Self>, depth: usize, index: usize) {
        let mut children = self.children.borrow_mut();
        let Some(child) = children
            .get_mut(depth)
            .filter(|c| c.index == index && !c.latched)
        else {
            return;
        };
        let path = Rc::downgrade(self);
        child.close_timer = Some(delay(Duration::from_millis(120), move || {
            if let Some(path) = path.upgrade() {
                path.close(depth, false);
            }
        }));
    }
}

#[derive(Default)]
pub(super) struct MenuPopup {
    pub trigger: Rc<Cell<Option<Rect>>>,
    content: RefCell<Option<Rc<MenuContent>>>,
    path: Rc<MenuPath>,
    panels: RefCell<Vec<Panel>>,
    guard: RefCell<Option<OverlayGuard>>,
}

impl MenuPopup {
    pub(super) fn update(self: &Rc<Self>, content: MenuContent) {
        if !content.state.is_open() {
            self.path.children.borrow_mut().clear();
            if self.panels.borrow().is_empty() {
                self.finish();
            }
            return;
        }
        *self.content.borrow_mut() = Some(Rc::new(content));
        if self.guard.borrow().is_none()
            && let Some(overlay) = ambient_overlay()
        {
            let popup = Rc::downgrade(self);
            let back = popup.clone();
            let guard = overlay.show_modal(
                Rc::new(move || {
                    popup
                        .upgrade()
                        .map_or_else(|| Box(Modifier::new()), |p| p.build())
                }),
                Rc::new(move || {
                    if let Some(popup) = back.upgrade() {
                        popup.back();
                    }
                }),
            );
            *self.guard.borrow_mut() = Some(guard);
        }
    }

    fn finish(&self) {
        self.guard.borrow_mut().take();
        self.content.borrow_mut().take();
    }

    fn back(&self) {
        let depth = self.path.children.borrow().len();
        if depth > 0 {
            self.path.close(depth - 1, true);
        } else if let Some(content) = self.content.borrow().clone() {
            content.dismiss();
        }
    }

    fn build(self: &Rc<Self>) -> View {
        let Some(model) = self.content.borrow().clone() else {
            return Box(Modifier::new());
        };
        let open = model.state.is_open();
        let mut panels = self.panels.borrow_mut();
        if open {
            let anchor = match model.state.anchor.get() {
                Some(pos) => Rc::new(Cell::new(Some(Rect {
                    x: Dp(pos.x).to_px().0,
                    y: Dp(pos.y).to_px().0,
                    w: 0.0,
                    h: 0.0,
                }))),
                None => self.trigger.clone(),
            };
            if anchor.get().is_none() {
                let mut waiting = Modifier::new().fill_max_size().input_blocker();
                waiting.on_key_event = model.trigger_key.clone();
                return Box(waiting);
            }
            self.refresh(&model, &mut panels, anchor);
        }

        let mut layers = vec![Box(Modifier::new()
            .fill_max_size()
            .z_index(-1.0)
            .focusable(false)
            .input_blocker()
            .on_scroll(|_| Vec2::ZERO)
            .on_click({
                let popup = Rc::downgrade(self);
                move || {
                    if let Some(popup) = popup.upgrade() {
                        popup.back();
                    }
                }
            }))];
        panels.sort_by_key(|p| (p.key.len(), p.fresh));
        panels.retain_mut(|panel| {
            if let Some(view) = panel.frame(&model.theme) {
                layers.push(view);
                true
            } else {
                false
            }
        });
        if panels.is_empty() && !open {
            self.finish();
        }
        ZStack(Modifier::new().fill_max_size().absolute().enabled(open)).with_children(layers)
    }

    fn refresh(
        &self,
        model: &MenuContent,
        panels: &mut Vec<Panel>,
        mut anchor: Rc<Cell<Option<Rect>>>,
    ) {
        let bounds = MenuBounds::new(&model.config, model.on_expanded_change.is_some());
        let mut items = model.items.as_slice();
        let mut key = Vec::new();
        loop {
            let depth = key.len();
            let panel = match panels.iter_mut().find(|p| p.key == key) {
                Some(panel) => panel,
                None => {
                    panels.push(Panel::new(key.clone(), &model.theme));
                    panels.last_mut().unwrap()
                }
            };
            let mut config = model.config.clone();
            let limit = bounds.constrain(&mut config, anchor.get().unwrap(), depth > 0);
            let index = self.path.children.borrow().get(depth).map(|c| c.index);
            let mut next_anchor = None;
            let rows = keyed(format!("menu:{}:{key:?}", model.state.id), || {
                items
                    .iter()
                    .enumerate()
                    .map(|(i, entry)| {
                        keyed(i.to_string(), || match entry {
                            DropdownMenuEntry::Item(item) => render_dropdown_item(
                                &model.theme,
                                item,
                                model.state.clone(),
                                &config,
                                model.on_expanded_change.clone(),
                            ),
                            DropdownMenuEntry::Group(group) => render_dropdown_group(
                                &model.theme,
                                group,
                                model.state.clone(),
                                &config,
                                model.on_expanded_change.clone(),
                            ),
                            DropdownMenuEntry::Custom(view) => view.clone(),
                            DropdownMenuEntry::Divider => render_dropdown_divider(&config),
                            DropdownMenuEntry::Submenu(sub) => {
                                let rect = remember_auto("anchor", || Cell::new(None));
                                let expanded = sub.enabled && index == Some(i);
                                if expanded {
                                    next_anchor = Some(rect.clone());
                                }
                                submenu_header(
                                    sub,
                                    &config,
                                    self.path.clone(),
                                    depth,
                                    i,
                                    expanded,
                                    rect,
                                    bounds.rtl,
                                )
                            }
                        })
                    })
                    .collect::<Vec<_>>()
            });
            panel.refresh(
                model,
                &config,
                rows,
                limit,
                self.path.clone(),
                bounds,
                anchor,
            );
            if depth == 0
                && let Some(guard) = self.guard.borrow().as_ref()
            {
                guard.set_focus_targets(panel.focus.clone(), FocusReturn::Previous);
            }
            if depth > 0
                && let Some(child) = self.path.children.borrow_mut().get_mut(depth - 1)
                && child.focus_pending
                && panel.focus.try_request_focus()
            {
                child.focus_pending = false;
                request_frame();
            }
            let (Some(i), Some(rect)) = (index, next_anchor) else {
                if index.is_some() {
                    self.path.close(depth, false);
                }
                break;
            };
            if rect.get().is_none() {
                break;
            }
            let DropdownMenuEntry::Submenu(sub) = &items[i] else {
                break;
            };
            items = &sub.children;
            anchor = rect;
            key.push(i);
        }
    }
}

struct Panel {
    id: u64,
    key: Vec<usize>,
    focus: FocusRequester,
    scroll: ScrollState,
    position: Rc<Cell<PopupPosition>>,
    content: Option<View>,
    fresh: bool,
    open: bool,
    scale: AnimatedValue<f32>,
    alpha: AnimatedValue<f32>,
}

impl Panel {
    fn new(key: Vec<usize>, th: &Theme) -> Self {
        Self {
            id: unique_component_id(),
            key,
            focus: FocusRequester::new(),
            scroll: ScrollState::new(),
            position: Rc::default(),
            content: None,
            fresh: false,
            open: false,
            scale: AnimatedValue::new(DDM_SCALE_FROM, th.motion.fast_spatial),
            alpha: AnimatedValue::new(0.0, th.motion.fast_effects),
        }
    }

    fn refresh(
        &mut self,
        model: &MenuContent,
        config: &DropdownMenuConfig,
        mut rows: Vec<View>,
        height: Dp,
        path: Rc<MenuPath>,
        bounds: MenuBounds,
        anchor: Rc<Cell<Option<Rect>>>,
    ) {
        let depth = self.key.len();
        let targets = Rc::new(RefCell::new(Vec::new()));
        for row in &mut rows {
            wire_keys(row, &targets);
        }
        let ScrollBinding::Vertical(axis) = self.scroll.to_binding() else {
            unreachable!()
        };
        let list = Box(Modifier::new()
            .fill_max_width()
            .max_height(Dp((height.0 - 2.0 * DDM_VERTICAL_PADDING.0).max(0.0)))
            .vertical_scroll(axis))
        .child(Column(Modifier::new().fill_max_width()).with_children(rows));
        let mut card = render_dropdown_card_modifier(&model.theme, config)
            .max_height(height)
            .focusable(true)
            .focus_requester(self.focus.clone())
            .on_key_event({
                let path = path.clone();
                let trigger_key = model.trigger_key.clone();
                let exposed = depth == 0 && model.on_expanded_change.is_some();
                move |event| {
                    if exposed && targets.borrow().is_empty() {
                        return trigger_key.as_ref().is_some_and(|f| f(event));
                    }
                    if event.event_type != KeyEventType::Down {
                        return false;
                    }
                    if depth > 0
                        && event.key
                            == if bounds.rtl {
                                Key::ArrowRight
                            } else {
                                Key::ArrowLeft
                            }
                    {
                        path.close(depth - 1, true);
                        return true;
                    }
                    move_focus(&targets.borrow(), None, &event)
                }
            });
        if let Some(&index) = self.key.last() {
            let enter = path.clone();
            card = card
                .on_pointer_enter(move |e| {
                    if e.kind != PointerKind::Touch {
                        enter.enter(depth);
                    }
                })
                .on_pointer_leave(move |e| {
                    if e.kind != PointerKind::Touch {
                        path.schedule_close(depth - 1, index);
                    }
                });
        }
        let saved = self.position.clone();
        let popup = Modifier::new()
            .key(self.id)
            .z_index(depth as f32 * 10.0)
            .popup_position(move |size| {
                if let Some(rect) = anchor.get() {
                    saved.set(if depth == 0 {
                        bounds.position(rect, size)
                    } else {
                        bounds.submenu(rect, size)
                    });
                }
                saved.get()
            });
        self.content = Some(Box(popup).child(Box(card).child(list)));
        self.fresh = true;
    }

    fn frame(&mut self, th: &Theme) -> Option<View> {
        let open = std::mem::take(&mut self.fresh);
        if self.open != open {
            self.open = open;
            self.scale.set_spec(th.motion.fast_spatial);
            self.alpha.set_spec(th.motion.fast_effects);
            self.scale
                .set_target(if open { 1.0 } else { DDM_SCALE_FROM });
            self.alpha.set_target(if open { 1.0 } else { 0.0 });
        }
        if self.scale.update() | self.alpha.update() {
            request_frame();
        } else if !open {
            return None;
        }
        let mut view = self.content.clone()?;
        if !open {
            let position = self.position.get();
            view.modifier = view.modifier.popup_position(move |_| position);
        }
        view.modifier = view
            .modifier
            .enabled(open)
            .scale(*self.scale.get())
            .graphics_layer(self.alpha.get().clamp(0.0, 1.0));
        Some(view)
    }
}

fn move_focus(targets: &[FocusRequester], current: Option<usize>, event: &KeyEvent) -> bool {
    if targets.is_empty() || event.event_type != KeyEventType::Down {
        return false;
    }
    let n = targets.len();
    let next = match event.key {
        Key::ArrowDown => current.map_or(0, |i| (i + 1) % n),
        Key::ArrowUp => (current.unwrap_or(0) + n - 1) % n,
        _ => return false,
    };
    let target = &targets[next];
    if !target.try_request_focus() {
        return false;
    }
    if let Some(id) = *target.target.borrow() {
        queue_bring_into_view(id);
    }
    true
}

fn wire_keys(view: &mut View, targets: &Rc<RefCell<Vec<FocusRequester>>>) {
    let m = &mut view.modifier;
    if !m.disabled
        && m.focusable.unwrap_or(m.click || m.on_action.is_some())
        && m.text_input.is_none()
    {
        let index = targets.borrow().len();
        targets
            .borrow_mut()
            .push(m.focus_requester.get_or_insert_default().clone());
        let targets = targets.clone();
        let previous = m.on_key_event.take();
        m.on_key_event = Some(Rc::new(move |event| {
            move_focus(&targets.borrow(), Some(index), &event)
                || previous.as_ref().is_some_and(|f| f(event))
        }));
    }
    for child in &mut view.children {
        wire_keys(child, targets);
    }
}

fn submenu_header(
    sub: &DropdownMenuSubmenu,
    config: &DropdownMenuConfig,
    path: Rc<MenuPath>,
    depth: usize,
    index: usize,
    expanded: bool,
    rect: Rc<Cell<Option<Rect>>>,
    rtl: bool,
) -> View {
    let mut item = DropdownMenuItem::new(&sub.text, || {});
    item.enabled = sub.enabled;
    item.trailing_icon = Some(
        Icon(DDM_SUBMENU_ARROW).size(Sp(20.0)).modifier(
            Modifier::new()
                .scale2(if rtl { -1.0 } else { 1.0 }, 1.0)
                .transform_origin(0.5, 0.5),
        ),
    );
    let mut header = dropdown_row(&theme(), &item, config);
    let focus = remember_auto("header-focus", FocusRequester::new);
    let mut modifier = header
        .modifier
        .on_globally_positioned(move |bounds| {
            if rect.replace(Some(bounds)).is_none() {
                request_frame();
            }
        })
        .semantics(Semantics {
            enabled: sub.enabled,
            ..Semantics::new(Role::Button)
                .with_label(sub.text.clone())
                .with_expanded(expanded)
        });
    if sub.enabled {
        let toggle = path.clone();
        let key = path.clone();
        let hover = path.clone();
        let click_focus = focus.clone();
        let key_focus = focus.clone();
        modifier = modifier
            .focus_requester((*focus).clone())
            .on_click(move || toggle.open(depth, index, (*click_focus).clone(), true, false))
            .on_key_event(move |event| {
                if event.event_type == KeyEventType::Down
                    && event.key == if rtl { Key::ArrowLeft } else { Key::ArrowRight }
                {
                    key.open(depth, index, (*key_focus).clone(), true, true);
                    true
                } else {
                    false
                }
            })
            .on_pointer_enter(move |event| {
                if event.kind != PointerKind::Touch {
                    hover.open(depth, index, (*focus).clone(), false, false);
                }
            })
            .on_pointer_leave(move |event| {
                if event.kind != PointerKind::Touch {
                    path.schedule_close(depth, index);
                }
            });
    }
    header.modifier = modifier;
    header
}
