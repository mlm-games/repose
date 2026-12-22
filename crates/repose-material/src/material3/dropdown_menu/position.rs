use super::*;

#[derive(Clone, Copy)]
pub(super) struct MenuBounds {
    width: f32,
    height: f32,
    margin: f32,
    offset: Vec2,
    pub(super) rtl: bool,
    exposed: bool,
}

impl MenuBounds {
    pub(super) fn new(config: &DropdownMenuConfig, exposed: bool) -> Self {
        let rtl = locals::text_direction() == locals::TextDirection::Rtl;
        Self {
            width: Dp(get_window_container_width()).to_px().0.round().max(1.0),
            height: (Dp(get_window_container_height()).to_px().0
                - locals::window_insets().ime_bottom)
                .round()
                .max(1.0),
            margin: config.vertical_margin.to_px().0.round().max(0.0),
            offset: Vec2 {
                x: config.offset_x.to_px().0.round() * if rtl { -1.0 } else { 1.0 },
                y: config.offset_y.to_px().0.round(),
            },
            rtl,
            exposed,
        }
    }

    pub(super) fn constrain(
        &self,
        config: &mut DropdownMenuConfig,
        anchor: Rect,
        child: bool,
    ) -> Dp {
        let width = Px(self.width).to_dp();
        if config.match_anchor_width && !child && anchor.w > 0.0 {
            config.min_width = Px(anchor.w).to_dp().min(width);
            config.max_width = config.min_width;
        } else {
            config.min_width = config.min_width.min(width);
            config.max_width = config.max_width.min(width).max(config.min_width);
        }
        Px(self.height_limit(anchor, child)).to_dp()
    }

    fn height_limit(&self, anchor: Rect, child: bool) -> f32 {
        let height = if child {
            (self.height - self.margin - anchor.y - self.offset.y)
                .max((anchor.y + anchor.h + self.offset.y).min(self.height) - self.margin)
        } else if self.exposed && anchor.y <= self.height && anchor.y + anchor.h >= 0.0 {
            (anchor.y - self.margin).max(self.height - self.margin - anchor.y - anchor.h)
        } else {
            self.height - 2.0 * self.margin
        };
        height.clamp(0.0, self.height)
    }

    pub(super) fn position(&self, anchor: Rect, size: Vec2) -> PopupPosition {
        let a = anchor.x.round();
        let b = anchor.y.round();
        let right = a + anchor.w.round();
        let bottom = b + anchor.h.round();
        let w = size.x.round();
        let h = size.y.round();
        let xs = if self.rtl {
            [right - w, a]
        } else {
            [a, right - w]
        };
        let x_edge = if a + right < self.width {
            0.0
        } else {
            self.width - w
        };
        let x = xs
            .into_iter()
            .map(|x| x + self.offset.x)
            .find(|x| *x >= 0.0 && *x + w <= self.width)
            .unwrap_or_else(|| clamp_to_window(x_edge + self.offset.x, w, self.width, 0.0));

        let y_edge = if b + bottom < self.height {
            0.0
        } else {
            self.height - h
        };
        let margin = if self.exposed { 0.0 } else { self.margin };
        let y = [bottom, b - h, b - (h * 0.5).round()]
            .into_iter()
            .take(if self.exposed { 2 } else { 3 })
            .map(|y| y + self.offset.y)
            .find(|y| *y >= margin && *y + h <= self.height - margin)
            .unwrap_or_else(|| {
                clamp_to_window(y_edge + self.offset.y, h, self.height, self.margin)
            });
        position_with_pivot(anchor, size, Vec2 { x, y })
    }

    pub(super) fn submenu(&self, anchor: Rect, size: Vec2) -> PopupPosition {
        let gap = if self.rtl {
            -self.offset.x
        } else {
            self.offset.x
        };
        let after = anchor.x + anchor.w + gap;
        let before = anchor.x - size.x - gap;
        let (first, second) = if self.rtl {
            (before, after)
        } else {
            (after, before)
        };
        let x = if first >= 0.0 && first + size.x <= self.width {
            first
        } else {
            clamp_to_window(second, size.x, self.width, 0.0)
        };
        let below = anchor.y + self.offset.y;
        let above = (below + anchor.h).min(self.height) - size.y;
        let y = if below + size.y <= self.height - self.margin {
            below
        } else {
            above
        };
        position_with_pivot(
            anchor,
            size,
            Vec2 {
                x,
                y: y.max(self.margin).min((self.height - size.y).max(0.0)),
            },
        )
    }
}

fn clamp_to_window(value: f32, size: f32, window: f32, margin: f32) -> f32 {
    if size >= window - 2.0 * margin {
        ((window - size) * 0.5).round()
    } else {
        value.clamp(margin, window - margin - size)
    }
}

fn position_with_pivot(anchor: Rect, size: Vec2, offset_px: Vec2) -> PopupPosition {
    fn pivot(a: f32, length: f32, start: f32, size: f32) -> f32 {
        if start >= a + length {
            0.0
        } else if start + size <= a {
            1.0
        } else if size == 0.0 {
            0.0
        } else {
            let center = ((a.max(start) + (a + length).min(start + size)) * 0.5).trunc();
            ((center - start) / size).clamp(0.0, 1.0)
        }
    }
    PopupPosition {
        offset_px,
        transform_origin: Vec2 {
            x: pivot(anchor.x, anchor.w, offset_px.x, size.x),
            y: pivot(anchor.y, anchor.h, offset_px.y, size.y),
        },
    }
}

#[cfg(test)]
mod submenu_placement_tests {
    use super::*;

    fn entries(count: usize) -> Vec2 {
        Vec2 {
            x: 220.0,
            y: 16.0 + count as f32 * 48.0,
        }
    }

    fn place(anchor_y: f32, win_h: f32, entries: &Vec2) -> (f32, f32, f32) {
        let bounds = MenuBounds {
            width: 1200.0,
            height: win_h,
            margin: 48.0,
            offset: Vec2::ZERO,
            rtl: false,
            exposed: false,
        };
        let anchor = Rect {
            x: 220.0,
            y: anchor_y,
            w: 220.0,
            h: 48.0,
        };
        let height = bounds.height_limit(anchor, true);
        let size = Vec2 {
            x: entries.x,
            y: entries.y.min(height),
        };
        let pos = bounds.submenu(anchor, size).offset_px;
        (pos.x, pos.y, height)
    }
    #[test]
    fn submenu_opens_below_its_header_row_when_it_fits() {
        assert_eq!(place(200.0, 760.0, &entries(6)), (440.0, 200.0, 512.0));
    }

    #[test]
    fn submenu_opens_above_its_header_row_when_it_does_not_fit_below() {
        assert_eq!(place(600.0, 760.0, &entries(6)), (440.0, 344.0, 600.0));
    }

    #[test]
    fn submenu_stays_inside_the_window_when_its_header_row_overhangs_the_bottom() {
        assert_eq!(place(716.0, 760.0, &entries(1)), (440.0, 696.0, 712.0));
    }

    #[test]
    fn submenu_opens_above_when_neither_side_fits() {
        assert_eq!(place(380.0, 760.0, &entries(8)), (440.0, 48.0, 380.0));
    }
}
