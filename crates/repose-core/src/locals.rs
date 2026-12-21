//! # Theming and locals
//!
//! Repose uses thread‑local “composition locals” for global UI parameters:
//!
//! - `Theme` - colors for surfaces, text, controls, etc.
//! - `Density` - dp->px device scale factor (platform sets this).
//! - `UiScale` - app-controlled UI scale multiplier (defaults to 1.0).
//! - `TextScale` - user text scaling (defaults to 1.0).
//! - `TextDirection` - LTR or RTL (defaults to LTR).
//! - `Locale` - BCP-47-ish language tag for component strings (defaults to "en").
//!
//! Locals can be overridden for a subtree with `with_*`. If no local is set,
//! getters fall back to global defaults (which an app can set each frame).

use std::ops::Deref;

use std::any::{Any, TypeId};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;

use parking_lot::RwLock;

use std::rc::Rc;

use crate::Color;
use crate::animation::{AnimationSpec, Easing, SpringSpec};
use crate::indication::IndicationNodeFactory;
use web_time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TextDirection {
    #[default]
    Ltr,
    Rtl,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct LocaleTag(pub String);

impl LocaleTag {
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn language(&self) -> &str {
        self.0
            .split(['-', '_'])
            .next()
            .filter(|part| !part.is_empty())
            .unwrap_or("en")
    }
}

fn fingerprint_locale(value: &LocaleTag) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.0.hash(&mut hasher);
    hasher.finish()
}

static LOCALE_DEFAULT: OnceLock<RwLock<String>> = OnceLock::new();

fn locale_default() -> String {
    LOCALE_DEFAULT
        .get_or_init(|| RwLock::new("en".to_string()))
        .read()
        .clone()
}

/// Set the global default locale tag used when no local `LocaleTag` is active.
pub fn set_locale_default(tag: impl AsRef<str>) {
    let tag = tag.as_ref();
    let changed = {
        let mut guard = LOCALE_DEFAULT
            .get_or_init(|| RwLock::new("en".to_string()))
            .write();
        let changed = guard.as_str() != tag;
        *guard = tag.to_string();
        changed
    };
    if changed {
        crate::request_frame();
    }
}

thread_local! {
    static LOCALS_STACK: RefCell<Vec<HashMap<TypeId, Rc<dyn Any>>>> = RefCell::new(Vec::new());
    static THEME_FINGERPRINT: Cell<Option<(Theme, u64)>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
pub(crate) enum LocalId {
    Theme,
    Density,
    UiScale,
    TextScale,
    TextDirection,
    WindowInsets,
    WindowSizeClass,
    ContainerWidth,
    ContainerHeight,
    ContentColor,
    TextSize,
    Indication,
    InputMode,
    TextStyle,
    Locale,
    MinimumInteractiveComponentSize,
    AbsoluteTonalElevation,
    TextSelectionColors,
    RippleConfiguration,
    TonalElevationEnabled,
    AccessibilityTimeout,
}

const LOCAL_COUNT: usize = LocalId::AccessibilityTimeout as usize + 1;

impl LocalId {
    fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, Debug)]
pub struct MinimumInteractiveComponentSize(pub DpSize);

impl Default for MinimumInteractiveComponentSize {
    fn default() -> Self {
        Self(DpSize::new(Dp(48.0), Dp(48.0)))
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Defaults {
    theme: Theme,
    text_direction: TextDirection,
    ui_scale: UiScale,
    text_scale: TextScale,
    density: Density,
    window_insets: WindowInsets,
    window_size_class: WindowSizeClass,
    minimum_interactive_component_size: MinimumInteractiveComponentSize,
}

static DEFAULTS: OnceLock<RwLock<Defaults>> = OnceLock::new();

fn defaults() -> &'static RwLock<Defaults> {
    DEFAULTS.get_or_init(|| RwLock::new(Defaults::default()))
}

thread_local! {
    static CONTAINER_SIZE: Cell<(f32, f32)> = const { Cell::new((360.0, 800.0)) };
}

fn container_size() -> (f32, f32) {
    CONTAINER_SIZE.with(|size| size.get())
}

fn set_container_size(width_dp: f32, height_dp: f32) -> bool {
    CONTAINER_SIZE.with(|size| {
        let (old_w, old_h) = size.get();
        let changed =
            old_w.to_bits() != width_dp.to_bits() || old_h.to_bits() != height_dp.to_bits();
        if changed {
            size.set((width_dp, height_dp));
        }
        changed
    })
}

/// Set the global default theme used when no local Theme is active.
pub fn set_theme_default(t: Theme) {
    let changed = {
        let mut defaults = defaults().write();
        let changed = fingerprint_theme(&defaults.theme) != fingerprint_theme(&t);
        defaults.theme = t;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Set the global default text direction used when no local TextDirection is active.
pub fn set_text_direction_default(d: TextDirection) {
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults.text_direction != d;
        defaults.text_direction = d;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Set the global default UI scale used when no local UiScale is active.
pub fn set_ui_scale_default(s: UiScale) {
    let value = UiScale(s.0.max(0.0));
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults.ui_scale.0.to_bits() != value.0.to_bits();
        defaults.ui_scale = value;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Set the global default text scale used when no local TextScale is active.
pub fn set_text_scale_default(s: TextScale) {
    let value = TextScale(s.0.max(0.0));
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults.text_scale.0.to_bits() != value.0.to_bits();
        defaults.text_scale = value;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Set the global default minimum interactive component size used when no
/// local [`MinimumInteractiveComponentSize`] is active. `Dp::ZERO` disables
/// the minimum (Compose `LocalMinimumInteractiveComponentSize`).
pub fn set_minimum_interactive_component_size_default(s: MinimumInteractiveComponentSize) {
    let value = MinimumInteractiveComponentSize(DpSize::new(
        s.0.width.max(Dp::ZERO),
        s.0.height.max(Dp::ZERO),
    ));
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults
            .minimum_interactive_component_size
            .0
            .width
            .to_bits()
            != value.0.width.to_bits()
            || defaults
                .minimum_interactive_component_size
                .0
                .height
                .to_bits()
                != value.0.height.to_bits();
        defaults.minimum_interactive_component_size = value;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Set the global default device density (dp->px) used when no local Density is active.
/// Platform runners should call this whenever the window scale factor changes.
pub fn set_density_default(d: Density) {
    let value = Density {
        scale: d.scale.max(0.0),
    };
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults.density.scale.to_bits() != value.scale.to_bits();
        defaults.density = value;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

pub use crate::units::{Dp, DpOffset, DpRect, DpSize, Px, Sp, UnitExt};

/// Effective dp→px scale: device density × app UI scale.
#[inline]
pub fn effective_density_scale() -> f32 {
    (density().scale * ui_scale().0).max(0.0001)
}

/// Convert [`Dp`] into [`Px`] using current Density * UiScale.
#[inline]
pub fn dp_to_px(dp: Dp) -> Px {
    dp.to_px()
}

/// Convert [`Px`] into [`Dp`] using current Density * UiScale.
#[inline]
pub fn px_to_dp(px: Px) -> Dp {
    px.to_dp()
}

fn with_locals_frame<R>(f: impl FnOnce() -> R) -> R {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            let frame = LOCALS_STACK
                .try_with(|stack| {
                    stack
                        .try_borrow_mut()
                        .ok()
                        .and_then(|mut stack| stack.pop())
                })
                .ok()
                .flatten();
            drop(frame);
        }
    }
    LOCALS_STACK.with(|stack| stack.borrow_mut().push(HashMap::new()));
    let _guard = Guard;
    f()
}

/// Capture provider overrides for content composed later in layout.
#[doc(hidden)]
pub fn capture_local_context() -> LocalContext {
    let overrides: HashMap<_, _> = LOCALS_STACK.with(|stack| {
        stack
            .borrow()
            .iter()
            .flat_map(|frame| frame.iter())
            .map(|(key, value)| (*key, value.clone()))
            .collect()
    });
    LocalContext(overrides)
}

#[doc(hidden)]
pub struct LocalContext(HashMap<TypeId, Rc<dyn Any>>);

impl LocalContext {
    pub fn run<R>(&self, f: impl FnOnce() -> R) -> R {
        with_locals_frame(|| {
            LOCALS_STACK.with(|stack| {
                stack
                    .borrow_mut()
                    .last_mut()
                    .unwrap()
                    .extend(self.0.clone())
            });
            f()
        })
    }
}

fn set_local_boxed(t: TypeId, value: Box<dyn Any>) {
    let old = LOCALS_STACK
        .try_with(|stack| {
            let mut stack = stack.try_borrow_mut().ok()?;
            let old = stack.last_mut()?.insert(t, Rc::from(value));
            Some(old)
        })
        .ok()
        .flatten();
    drop(old);
}

fn get_local<T: 'static + Copy>() -> Option<T> {
    LOCALS_STACK.with(|stack| {
        for frame in stack.borrow().iter().rev() {
            if let Some(value) = frame.get(&TypeId::of::<T>())
                && let Some(value) = value.downcast_ref::<T>()
            {
                return Some(*value);
            }
        }
        None
    })
}

fn get_local_cloned<T: 'static + Clone>() -> Option<T> {
    LOCALS_STACK.with(|stack| {
        for frame in stack.borrow().iter().rev() {
            if let Some(value) = frame.get(&TypeId::of::<T>())
                && let Some(value) = value.downcast_ref::<T>()
            {
                return Some(value.clone());
            }
        }
        None
    })
}

fn record_local<T: 'static>(id: LocalId, value: &T, fingerprint: impl FnOnce(&T) -> u64) {
    crate::scope_cache::record_scope_local_read(id.index(), fingerprint(value));
}

fn fingerprint_color(value: &Color) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.0.hash(&mut hasher);
    value.1.hash(&mut hasher);
    value.2.hash(&mut hasher);
    value.3.hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_theme(value: &Theme) -> u64 {
    THEME_FINGERPRINT.with(|cache| {
        if let Some((cached, fingerprint)) = cache.get()
            && cached == *value
        {
            fingerprint
        } else {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            format!("{value:?}").hash(&mut hasher);
            let fingerprint = hasher.finish();
            cache.set(Some((*value, fingerprint)));
            fingerprint
        }
    })
}

fn fingerprint_text_size(value: Option<Sp>) -> u64 {
    value.map(|size| size.0.to_bits() as u64).unwrap_or(0)
}

fn fingerprint_input_mode(value: crate::input::InputMode) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(&value).hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_f32(value: f32) -> u64 {
    value.to_bits() as u64
}

fn fingerprint_window_insets(value: &WindowInsets) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.top.to_bits().hash(&mut hasher);
    value.bottom.to_bits().hash(&mut hasher);
    value.left.to_bits().hash(&mut hasher);
    value.right.to_bits().hash(&mut hasher);
    value.ime_bottom.to_bits().hash(&mut hasher);
    value.corner_radius.to_bits().hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_window_size_class(value: &WindowSizeClass) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.width.hash(&mut hasher);
    value.height.hash(&mut hasher);
    value.posture.hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_text_direction(value: &TextDirection) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(value).hash(&mut hasher);
    hasher.finish()
}

fn fingerprint_indication(value: &Option<Rc<dyn IndicationNodeFactory>>) -> u64 {
    value
        .as_ref()
        .map(|value| Rc::as_ptr(value) as *const () as usize as u64)
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct ColorScheme {
    pub primary: Color,
    pub on_primary: Color,
    pub primary_container: Color,
    pub on_primary_container: Color,

    pub secondary: Color,
    pub on_secondary: Color,
    pub secondary_container: Color,
    pub on_secondary_container: Color,

    pub tertiary: Color,
    pub on_tertiary: Color,
    pub tertiary_container: Color,
    pub on_tertiary_container: Color,

    pub error: Color,
    pub on_error: Color,
    pub error_container: Color,
    pub on_error_container: Color,

    pub background: Color,
    pub on_background: Color,
    pub surface: Color,
    pub on_surface: Color,
    pub surface_variant: Color,
    pub on_surface_variant: Color,
    pub surface_container_lowest: Color,
    pub surface_container_low: Color,
    pub surface_container: Color,
    pub surface_container_high: Color,
    pub surface_container_highest: Color,
    pub surface_bright: Color,
    pub surface_dim: Color,
    pub surface_tint: Color,

    pub inverse_surface: Color,
    pub inverse_on_surface: Color,
    pub inverse_primary: Color,

    pub primary_fixed: Color,
    pub primary_fixed_dim: Color,
    pub on_primary_fixed: Color,
    pub on_primary_fixed_variant: Color,
    pub secondary_fixed: Color,
    pub secondary_fixed_dim: Color,
    pub on_secondary_fixed: Color,
    pub on_secondary_fixed_variant: Color,
    pub tertiary_fixed: Color,
    pub tertiary_fixed_dim: Color,
    pub on_tertiary_fixed: Color,
    pub on_tertiary_fixed_variant: Color,

    pub outline: Color,
    pub outline_variant: Color,

    pub scrim: Color,
    pub shadow: Color,
    pub focus: Color,
}

/// Number of RGBA entries in a platform dynamic-color palette
/// (see [`ColorScheme::from_rgba_palette`]).
pub const DYNAMIC_PALETTE_LEN: usize = 38;

impl ColorScheme {
    /// Compose `dynamicLightColorScheme` / `dynamicDarkColorScheme`: use the
    /// platform palette when it is available, otherwise the static scheme.
    ///
    /// Whether the platform can supply wallpaper colors at all (Android only
    /// from API 31) is decided by the platform layer that produced
    /// `palette`; this mirrors Compose, whose Android functions fall back to
    /// the static scheme when the system has no dynamic colors.
    pub fn dynamic(palette: Option<&[[u8; 4]]>, dark: bool) -> Self {
        match palette {
            Some(palette) if palette.len() >= DYNAMIC_PALETTE_LEN => {
                Self::from_rgba_palette(palette)
            }
            _ => {
                if dark {
                    Self::dark()
                } else {
                    Self::light()
                }
            }
        }
    }

    /// Build a scheme from a platform-provided Material You palette.
    ///
    /// The palette is the flat RGBA array a platform dynamic-color provider
    /// hands out, in this order: primary, on_primary, primary_container,
    /// on_primary_container, secondary, on_secondary, secondary_container,
    /// on_secondary_container, tertiary, on_tertiary, tertiary_container,
    /// on_tertiary_container, error, on_error, error_container,
    /// on_error_container, background, on_background, surface, on_surface,
    /// surface_variant, on_surface_variant, surface_container_lowest,
    /// surface_container_low, surface_container, surface_container_high,
    /// surface_container_highest, surface_bright, surface_dim, surface_tint,
    /// inverse_surface, inverse_on_surface, inverse_primary, outline,
    /// outline_variant, scrim, shadow, focus.
    ///
    /// Whether the platform can supply a palette at all is the platform's
    /// call (Android only has wallpaper colors from API 31); callers fall
    /// back to [`dark`](Self::dark) / [`light`](Self::light) when it cannot.
    pub fn from_rgba_palette(palette: &[[u8; 4]]) -> Self {
        assert!(
            palette.len() >= DYNAMIC_PALETTE_LEN,
            "dynamic palette needs {DYNAMIC_PALETTE_LEN} entries, got {}",
            palette.len()
        );
        let c =
            |i: usize| Color::from_rgba(palette[i][0], palette[i][1], palette[i][2], palette[i][3]);
        // Fixed roles are the 90/80/10/30 tones of each hue's tonal palette,
        // which the platform palette does not carry.
        let fixed_roles = |base: Color| {
            let tones = crate::hct::TonalPalette::of_color(base.0, base.1, base.2);
            (
                tones.tone(90.0),
                tones.tone(80.0),
                tones.tone(10.0),
                tones.tone(30.0),
            )
        };
        let (primary_fixed, primary_fixed_dim, on_primary_fixed, on_primary_fixed_variant) =
            fixed_roles(c(0));
        let (secondary_fixed, secondary_fixed_dim, on_secondary_fixed, on_secondary_fixed_variant) =
            fixed_roles(c(4));
        let (tertiary_fixed, tertiary_fixed_dim, on_tertiary_fixed, on_tertiary_fixed_variant) =
            fixed_roles(c(8));
        Self {
            primary: c(0),
            on_primary: c(1),
            primary_container: c(2),
            on_primary_container: c(3),
            secondary: c(4),
            on_secondary: c(5),
            secondary_container: c(6),
            on_secondary_container: c(7),
            tertiary: c(8),
            on_tertiary: c(9),
            tertiary_container: c(10),
            on_tertiary_container: c(11),
            error: c(12),
            on_error: c(13),
            error_container: c(14),
            on_error_container: c(15),
            background: c(16),
            on_background: c(17),
            surface: c(18),
            on_surface: c(19),
            surface_variant: c(20),
            on_surface_variant: c(21),
            surface_container_lowest: c(22),
            surface_container_low: c(23),
            surface_container: c(24),
            surface_container_high: c(25),
            surface_container_highest: c(26),
            surface_bright: c(27),
            surface_dim: c(28),
            surface_tint: c(29),
            inverse_surface: c(30),
            inverse_on_surface: c(31),
            inverse_primary: c(32),
            outline: c(33),
            outline_variant: c(34),
            scrim: c(35),
            shadow: c(36),
            focus: c(37),
            // The fixed roles are not part of the platform palette; they are
            // approximated from the matching base/container roles.
            primary_fixed,
            primary_fixed_dim,
            on_primary_fixed,
            on_primary_fixed_variant,
            secondary_fixed,
            secondary_fixed_dim,
            on_secondary_fixed,
            on_secondary_fixed_variant,
            tertiary_fixed,
            tertiary_fixed_dim,
            on_tertiary_fixed,
            on_tertiary_fixed_variant,
        }
    }

    pub fn dark() -> Self {
        Self {
            primary: Color::from_hex("#69FDBE"),
            on_primary: Color::from_hex("#003020"),
            primary_container: Color::from_hex("#004D40"),
            on_primary_container: Color::from_hex("#6FF7F6"),

            secondary: Color::from_hex("#B3C9A7"),
            on_secondary: Color::from_hex("#1C3519"),
            secondary_container: Color::from_hex("#334D2E"),
            on_secondary_container: Color::from_hex("#CCE8B3"),

            tertiary: Color::from_hex("#FFC9C1"),
            on_tertiary: Color::from_hex("#3F1619"),
            tertiary_container: Color::from_hex("#5D1F22"),
            on_tertiary_container: Color::from_hex("#FFDBD8"),

            error: Color::from_hex("#F2B8B5"),
            on_error: Color::from_hex("#601410"),
            error_container: Color::from_hex("#8C1D18"),
            on_error_container: Color::from_hex("#F9DEDC"),

            background: Color::from_hex("#1A1C1E"),
            on_background: Color::from_hex("#E6E1E5"),
            surface: Color::from_hex("#1A1C1E"),
            on_surface: Color::from_hex("#E6E1E5"),
            surface_variant: Color::from_hex("#44474E"),
            on_surface_variant: Color::from_hex("#C4C6CE"),
            surface_container_lowest: Color::from_hex("#0A0A0C"),
            surface_container_low: Color::from_hex("#141115"),
            surface_container: Color::from_hex("#19131A"),
            surface_container_high: Color::from_hex("#1F1B22"),
            surface_container_highest: Color::from_hex("#2A2930"),
            surface_bright: Color::from_hex("#26292F"),
            surface_dim: Color::from_hex("#1A1C1E"),
            surface_tint: Color::from_hex("#69FDBE"),

            inverse_surface: Color::from_hex("#E6E1E5"),
            inverse_on_surface: Color::from_hex("#2A2930"),
            inverse_primary: Color::from_hex("#005048"),
            primary_fixed: Color::from_hex("#D0BCFF"),
            primary_fixed_dim: Color::from_hex("#9A82DB"),
            on_primary_fixed: Color::from_hex("#21005D"),
            on_primary_fixed_variant: Color::from_hex("#4F378B"),
            secondary_fixed: Color::from_hex("#E8DEF8"),
            secondary_fixed_dim: Color::from_hex("#CCC2DC"),
            on_secondary_fixed: Color::from_hex("#1D192B"),
            on_secondary_fixed_variant: Color::from_hex("#4A4458"),
            tertiary_fixed: Color::from_hex("#FFD8E4"),
            tertiary_fixed_dim: Color::from_hex("#EFB8C8"),
            on_tertiary_fixed: Color::from_hex("#31111D"),
            on_tertiary_fixed_variant: Color::from_hex("#633B48"),

            outline: Color::from_hex("#74777F"),
            outline_variant: Color::from_hex("#44474E"),

            scrim: Color::from_hex("#000000"),
            shadow: Color::from_hex("#000000"),
            focus: Color::from_hex("#006A6A"),
        }
    }

    pub fn light() -> Self {
        Self {
            primary: Color::from_hex("#006A6A"),
            on_primary: Color::WHITE,
            primary_container: Color::from_hex("#9EF0EC"),
            on_primary_container: Color::from_hex("#002020"),

            secondary: Color::from_hex("#586146"),
            on_secondary: Color::WHITE,
            secondary_container: Color::from_hex("#D8E3B8"),
            on_secondary_container: Color::from_hex("#161C0A"),

            tertiary: Color::from_hex("#744639"),
            on_tertiary: Color::WHITE,
            tertiary_container: Color::from_hex("#FFD9CD"),
            on_tertiary_container: Color::from_hex("#2C0E07"),

            error: Color::from_hex("#BA1A1A"),
            on_error: Color::WHITE,
            error_container: Color::from_hex("#FFDAD6"),
            on_error_container: Color::from_hex("#410002"),

            background: Color::from_hex("#FEF7FF"),
            on_background: Color::from_hex("#1A1C1E"),
            surface: Color::from_hex("#FEF7FF"),
            on_surface: Color::from_hex("#1A1C1E"),
            surface_variant: Color::from_hex("#E1E3DE"),
            on_surface_variant: Color::from_hex("#44474E"),
            surface_container_lowest: Color::WHITE,
            surface_container_low: Color::from_hex("#F4F5F0"),
            surface_container: Color::from_hex("#EEF0E9"),
            surface_container_high: Color::from_hex("#E9EAE4"),
            surface_container_highest: Color::from_hex("#E3E5DF"),
            surface_bright: Color::from_hex("#FEF7FF"),
            surface_dim: Color::from_hex("#DEDAD0"),
            surface_tint: Color::from_hex("#006A6A"),

            inverse_surface: Color::from_hex("#2F3033"),
            inverse_on_surface: Color::from_hex("#F1F0F4"),
            inverse_primary: Color::from_hex("#69FDBE"),
            primary_fixed: Color::from_hex("#D0BCFF"),
            primary_fixed_dim: Color::from_hex("#9A82DB"),
            on_primary_fixed: Color::from_hex("#21005D"),
            on_primary_fixed_variant: Color::from_hex("#4F378B"),
            secondary_fixed: Color::from_hex("#E8DEF8"),
            secondary_fixed_dim: Color::from_hex("#CCC2DC"),
            on_secondary_fixed: Color::from_hex("#1D192B"),
            on_secondary_fixed_variant: Color::from_hex("#4A4458"),
            tertiary_fixed: Color::from_hex("#FFD8E4"),
            tertiary_fixed_dim: Color::from_hex("#EFB8C8"),
            on_tertiary_fixed: Color::from_hex("#31111D"),
            on_tertiary_fixed_variant: Color::from_hex("#633B48"),

            outline: Color::from_hex("#74777F"),
            outline_variant: Color::from_hex("#C4C6CE"),

            scrim: Color::from_hex("#000000"),
            shadow: Color::from_hex("#000000"),
            focus: Color::from_hex("#1D4ED8"),
        }
    }

    /// Compose `ColorScheme.contentColorFor(backgroundColor)`.
    /// Maps a scheme container/background role to its paired on-* content color.
    pub fn content_color_for(self, background: Color) -> Option<Color> {
        if background == self.primary {
            Some(self.on_primary)
        } else if background == self.primary_container {
            Some(self.on_primary_container)
        } else if background == self.secondary {
            Some(self.on_secondary)
        } else if background == self.secondary_container {
            Some(self.on_secondary_container)
        } else if background == self.tertiary {
            Some(self.on_tertiary)
        } else if background == self.tertiary_container {
            Some(self.on_tertiary_container)
        } else if background == self.background {
            Some(self.on_background)
        } else if background == self.surface
            || background == self.surface_bright
            || background == self.surface_dim
            || background == self.surface_container
            || background == self.surface_container_low
            || background == self.surface_container_high
            || background == self.surface_container_highest
            || background == self.surface_container_lowest
        {
            Some(self.on_surface)
        } else if background == self.surface_variant {
            Some(self.on_surface_variant)
        } else if background == self.primary_fixed {
            Some(self.on_primary_fixed)
        } else if background == self.primary_fixed_dim {
            Some(self.on_primary_fixed)
        } else if background == self.secondary_fixed {
            Some(self.on_secondary_fixed)
        } else if background == self.secondary_fixed_dim {
            Some(self.on_secondary_fixed)
        } else if background == self.tertiary_fixed {
            Some(self.on_tertiary_fixed)
        } else if background == self.tertiary_fixed_dim {
            Some(self.on_tertiary_fixed)
        } else if background == self.inverse_surface {
            Some(self.inverse_on_surface)
        } else if background == self.error {
            Some(self.on_error)
        } else if background == self.error_container {
            Some(self.on_error_container)
        } else {
            None
        }
    }
}

impl Default for ColorScheme {
    fn default() -> Self {
        Self::dark()
    }
}

/// One role of the M3 type scale: size plus the token weight, line height and
/// tracking. Compose's per-role `TextStyle` reduced to the Copy fields the
/// theme needs (a full [`TextStyle`](crate::TextStyle) is one conversion away).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TypeStyle {
    pub font_size: Sp,
    pub font_weight: u16,
    pub line_height: Sp,
    pub letter_spacing: Sp,
    /// Per-role family; `None` falls back to [`Typography::font_family`].
    pub font_family: Option<&'static str>,
}

impl TypeStyle {
    pub fn from_role(role: TypographyRole, emphasized: bool) -> Self {
        let (size, line, tracking) = if emphasized {
            role.emphasized_metrics()
        } else {
            role.metrics()
        };
        Self {
            font_size: Sp(size),
            font_weight: if emphasized {
                role.emphasized_weight()
            } else {
                role.weight()
            },
            line_height: Sp(line),
            letter_spacing: Sp(tracking),
            font_family: None,
        }
    }

    pub fn to_text_style(self) -> crate::TextStyle {
        crate::TextStyle {
            font_size: self.font_size,
            font_weight: Some(self.font_weight),
            font_family: self.font_family,
            line_height: self.line_height,
            letter_spacing: self.letter_spacing,
            ..Default::default()
        }
    }
}

impl From<TypeStyle> for Sp {
    fn from(style: TypeStyle) -> Sp {
        style.font_size
    }
}

/// Material type scale. Each role carries its full Compose text style.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Typography {
    pub display_large: TypeStyle,
    pub display_medium: TypeStyle,
    pub display_small: TypeStyle,
    pub headline_large: TypeStyle,
    pub headline_medium: TypeStyle,
    pub headline_small: TypeStyle,
    pub title_large: TypeStyle,
    pub title_medium: TypeStyle,
    pub title_small: TypeStyle,
    pub body_large: TypeStyle,
    pub body_medium: TypeStyle,
    pub body_small: TypeStyle,
    pub label_large: TypeStyle,
    pub label_medium: TypeStyle,
    pub label_small: TypeStyle,
    /// M3 Expressive emphasized styles (Compose `*Emphasized` tokens).
    pub display_large_emphasized: TypeStyle,
    pub display_medium_emphasized: TypeStyle,
    pub display_small_emphasized: TypeStyle,
    pub headline_large_emphasized: TypeStyle,
    pub headline_medium_emphasized: TypeStyle,
    pub headline_small_emphasized: TypeStyle,
    pub title_large_emphasized: TypeStyle,
    pub title_medium_emphasized: TypeStyle,
    pub title_small_emphasized: TypeStyle,
    pub body_large_emphasized: TypeStyle,
    pub body_medium_emphasized: TypeStyle,
    pub body_small_emphasized: TypeStyle,
    pub label_large_emphasized: TypeStyle,
    pub label_medium_emphasized: TypeStyle,
    pub label_small_emphasized: TypeStyle,
    /// Default font family for every style. `None` resolves to the platform
    /// sans (`"sans-serif"`), matching Compose's `FontFamily.Default`.
    pub font_family: Option<&'static str>,
}

/// One role of the M3 type scale (Compose `Typography` members).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TypographyRole {
    DisplayLarge,
    DisplayMedium,
    DisplaySmall,
    HeadlineLarge,
    HeadlineMedium,
    HeadlineSmall,
    TitleLarge,
    TitleMedium,
    TitleSmall,
    BodyLarge,
    BodyMedium,
    BodySmall,
    LabelLarge,
    LabelMedium,
    LabelSmall,
}

impl TypographyRole {
    pub const ALL: [TypographyRole; 15] = [
        Self::DisplayLarge,
        Self::DisplayMedium,
        Self::DisplaySmall,
        Self::HeadlineLarge,
        Self::HeadlineMedium,
        Self::HeadlineSmall,
        Self::TitleLarge,
        Self::TitleMedium,
        Self::TitleSmall,
        Self::BodyLarge,
        Self::BodyMedium,
        Self::BodySmall,
        Self::LabelLarge,
        Self::LabelMedium,
        Self::LabelSmall,
    ];

    /// Compose weight for the plain token.
    pub fn weight(self) -> u16 {
        match self {
            Self::TitleMedium
            | Self::TitleSmall
            | Self::LabelLarge
            | Self::LabelMedium
            | Self::LabelSmall => 500,
            _ => 400,
        }
    }

    /// Compose weight for the emphasized token.
    pub fn emphasized_weight(self) -> u16 {
        match self {
            Self::TitleMedium
            | Self::TitleSmall
            | Self::LabelLarge
            | Self::LabelMedium
            | Self::LabelSmall => 700,
            _ => 500,
        }
    }

    /// `(size, line height, tracking)` of the plain token in sp.
    pub fn metrics(self) -> (f32, f32, f32) {
        match self {
            Self::DisplayLarge => (57.0, 64.0, -0.2),
            Self::DisplayMedium => (45.0, 52.0, 0.0),
            Self::DisplaySmall => (36.0, 44.0, 0.0),
            Self::HeadlineLarge => (32.0, 40.0, 0.0),
            Self::HeadlineMedium => (28.0, 36.0, 0.0),
            Self::HeadlineSmall => (24.0, 32.0, 0.0),
            Self::TitleLarge => (22.0, 28.0, 0.0),
            Self::TitleMedium => (16.0, 24.0, 0.2),
            Self::TitleSmall => (14.0, 20.0, 0.1),
            Self::BodyLarge => (16.0, 24.0, 0.5),
            Self::BodyMedium => (14.0, 20.0, 0.2),
            Self::BodySmall => (12.0, 16.0, 0.4),
            Self::LabelLarge => (14.0, 20.0, 0.1),
            Self::LabelMedium => (12.0, 16.0, 0.5),
            Self::LabelSmall => (11.0, 16.0, 0.5),
        }
    }

    /// `(size, line height, tracking)` of the emphasized token in sp.
    pub fn emphasized_metrics(self) -> (f32, f32, f32) {
        let (size, line, _) = self.metrics();
        let tracking = match self {
            Self::DisplayLarge
            | Self::DisplayMedium
            | Self::DisplaySmall
            | Self::HeadlineLarge
            | Self::HeadlineMedium
            | Self::HeadlineSmall
            | Self::TitleLarge => 0.0,
            Self::TitleMedium | Self::BodyLarge => 0.15,
            Self::TitleSmall | Self::LabelLarge => 0.1,
            Self::BodyMedium => 0.25,
            Self::BodySmall => 0.4,
            Self::LabelMedium | Self::LabelSmall => 0.5,
        };
        (size, line, tracking)
    }
}

impl Typography {
    pub fn with_font_family(mut self, family: &'static str) -> Self {
        self.font_family = Some(family);
        self
    }

    fn role_style(&self, role: TypographyRole) -> TypeStyle {
        match role {
            TypographyRole::DisplayLarge => self.display_large,
            TypographyRole::DisplayMedium => self.display_medium,
            TypographyRole::DisplaySmall => self.display_small,
            TypographyRole::HeadlineLarge => self.headline_large,
            TypographyRole::HeadlineMedium => self.headline_medium,
            TypographyRole::HeadlineSmall => self.headline_small,
            TypographyRole::TitleLarge => self.title_large,
            TypographyRole::TitleMedium => self.title_medium,
            TypographyRole::TitleSmall => self.title_small,
            TypographyRole::BodyLarge => self.body_large,
            TypographyRole::BodyMedium => self.body_medium,
            TypographyRole::BodySmall => self.body_small,
            TypographyRole::LabelLarge => self.label_large,
            TypographyRole::LabelMedium => self.label_medium,
            TypographyRole::LabelSmall => self.label_small,
        }
    }

    fn emphasized_style(&self, role: TypographyRole) -> TypeStyle {
        match role {
            TypographyRole::DisplayLarge => self.display_large_emphasized,
            TypographyRole::DisplayMedium => self.display_medium_emphasized,
            TypographyRole::DisplaySmall => self.display_small_emphasized,
            TypographyRole::HeadlineLarge => self.headline_large_emphasized,
            TypographyRole::HeadlineMedium => self.headline_medium_emphasized,
            TypographyRole::HeadlineSmall => self.headline_small_emphasized,
            TypographyRole::TitleLarge => self.title_large_emphasized,
            TypographyRole::TitleMedium => self.title_medium_emphasized,
            TypographyRole::TitleSmall => self.title_small_emphasized,
            TypographyRole::BodyLarge => self.body_large_emphasized,
            TypographyRole::BodyMedium => self.body_medium_emphasized,
            TypographyRole::BodySmall => self.body_small_emphasized,
            TypographyRole::LabelLarge => self.label_large_emphasized,
            TypographyRole::LabelMedium => self.label_medium_emphasized,
            TypographyRole::LabelSmall => self.label_small_emphasized,
        }
    }

    /// Font size of a role, as configured on this theme.
    pub fn role(&self, role: TypographyRole) -> Sp {
        self.role_style(role).font_size
    }

    /// Font size of an emphasized role, as configured on this theme.
    pub fn role_emphasized(&self, role: TypographyRole) -> Sp {
        self.emphasized_style(role).font_size
    }

    /// Full Compose text style for a role.
    pub fn style(&self, role: TypographyRole, emphasized: bool) -> crate::TextStyle {
        let style = if emphasized {
            self.emphasized_style(role)
        } else {
            self.role_style(role)
        };
        let mut text_style = style.to_text_style();
        text_style.font_family = text_style.font_family.or(self.font_family);
        text_style
    }
}

impl Default for Typography {
    fn default() -> Self {
        let role_style = TypeStyle::from_role;
        Self {
            display_large: role_style(TypographyRole::DisplayLarge, false),
            display_medium: role_style(TypographyRole::DisplayMedium, false),
            display_small: role_style(TypographyRole::DisplaySmall, false),
            headline_large: role_style(TypographyRole::HeadlineLarge, false),
            headline_medium: role_style(TypographyRole::HeadlineMedium, false),
            headline_small: role_style(TypographyRole::HeadlineSmall, false),
            title_large: role_style(TypographyRole::TitleLarge, false),
            title_medium: role_style(TypographyRole::TitleMedium, false),
            title_small: role_style(TypographyRole::TitleSmall, false),
            body_large: role_style(TypographyRole::BodyLarge, false),
            body_medium: role_style(TypographyRole::BodyMedium, false),
            body_small: role_style(TypographyRole::BodySmall, false),
            label_large: role_style(TypographyRole::LabelLarge, false),
            label_medium: role_style(TypographyRole::LabelMedium, false),
            label_small: role_style(TypographyRole::LabelSmall, false),
            display_large_emphasized: role_style(TypographyRole::DisplayLarge, true),
            display_medium_emphasized: role_style(TypographyRole::DisplayMedium, true),
            display_small_emphasized: role_style(TypographyRole::DisplaySmall, true),
            headline_large_emphasized: role_style(TypographyRole::HeadlineLarge, true),
            headline_medium_emphasized: role_style(TypographyRole::HeadlineMedium, true),
            headline_small_emphasized: role_style(TypographyRole::HeadlineSmall, true),
            title_large_emphasized: role_style(TypographyRole::TitleLarge, true),
            title_medium_emphasized: role_style(TypographyRole::TitleMedium, true),
            title_small_emphasized: role_style(TypographyRole::TitleSmall, true),
            body_large_emphasized: role_style(TypographyRole::BodyLarge, true),
            body_medium_emphasized: role_style(TypographyRole::BodyMedium, true),
            body_small_emphasized: role_style(TypographyRole::BodySmall, true),
            label_large_emphasized: role_style(TypographyRole::LabelLarge, true),
            label_medium_emphasized: role_style(TypographyRole::LabelMedium, true),
            label_small_emphasized: role_style(TypographyRole::LabelSmall, true),
            font_family: None,
        }
    }
}

/// Corner radii in [`Dp`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Shapes {
    pub extra_small: Dp,
    pub small: Dp,
    pub medium: Dp,
    pub large: Dp,
    pub extra_large: Dp,
    pub large_increased: Dp,
    pub extra_large_increased: Dp,
    pub extra_extra_large: Dp,
    pub full: Dp,
    pub none: Dp,
}

impl Default for Shapes {
    fn default() -> Self {
        Self {
            extra_small: Dp(4.0),
            small: Dp(8.0),
            medium: Dp(12.0),
            large: Dp(16.0),
            extra_large: Dp(28.0),
            large_increased: Dp(20.0),
            extra_large_increased: Dp(32.0),
            extra_extra_large: Dp(40.0),
            full: Dp(999.0),
            none: Dp(0.0),
        }
    }
}

/// Layout gaps in [`Dp`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Spacing {
    pub xs: Dp,
    pub sm: Dp,
    pub md: Dp,
    pub lg: Dp,
    pub xl: Dp,
    pub xxl: Dp,
}

impl Default for Spacing {
    fn default() -> Self {
        Self {
            xs: Dp(4.0),
            sm: Dp(8.0),
            md: Dp(12.0),
            lg: Dp(16.0),
            xl: Dp(24.0),
            xxl: Dp(32.0),
        }
    }
}

/// Elevation levels in [`Dp`].
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Elevation {
    pub level0: Dp,
    pub level1: Dp,
    pub level2: Dp,
    pub level3: Dp,
    pub level4: Dp,
    pub level5: Dp,
}

impl Default for Elevation {
    fn default() -> Self {
        Self {
            level0: Dp(0.0),
            level1: Dp(1.0),
            level2: Dp(3.0),
            level3: Dp(6.0),
            level4: Dp(8.0),
            level5: Dp(12.0),
        }
    }
}

/// Centralized animation specs for M3 motion design.
#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct MotionScheme {
    /// Shape / size / bounds transitions (e.g., indicator position, elevation).
    /// M3 standard: 200 ms FastOutSlowIn.
    pub shape: AnimationSpec,
    /// Color state transitions (e.g., label, tab text, selection).
    /// M3 DefaultEffects spring.
    pub color: AnimationSpec,
    /// Quick color changes (e.g., checkbox fill, switch track, radio ring).
    /// M3 FastEffects spring.
    pub color_fast: AnimationSpec,
    /// Overlay / popup enter‑exit (menus, dialogs, tooltips).
    /// M3 standard: 120 ms FastOutSlowIn.
    pub overlay: AnimationSpec,
    /// Spring‑based positional animation (sheets, drawers, swipe‑to‑dismiss).
    /// M3 standard: gentle spring (ζ = 0.5, k = 200).
    pub spring: AnimationSpec,
    /// Expanding containers (search bar, docked search suggestions).
    /// M3 standard: 250 ms FastOutSlowIn.
    pub expand: AnimationSpec,
    /// Large layout transitions (bottom sheet height, scaffold reflow).
    /// M3 standard: 300 ms EaseOut.
    pub layout: AnimationSpec,
    /// M3 DefaultSpatial spring (0.9, 700).
    pub default_spatial: AnimationSpec,
    /// M3 FastSpatial spring (0.9, 1400).
    pub fast_spatial: AnimationSpec,
    /// M3 SlowSpatial spring (0.9, 300).
    pub slow_spatial: AnimationSpec,
    /// M3 DefaultEffects spring (1.0, 1600).
    pub default_effects: AnimationSpec,
    /// M3 FastEffects spring (1.0, 3800).
    pub fast_effects: AnimationSpec,
    /// M3 SlowEffects spring (1.0, 800).
    pub slow_effects: AnimationSpec,
}

impl Default for MotionScheme {
    fn default() -> Self {
        let mut scheme = Self {
            shape: AnimationSpec::tween(Duration::from_millis(200), Easing::FastOutSlowIn),
            color: AnimationSpec::spring_crit(40.0),
            color_fast: AnimationSpec::spring(SpringSpec::new(1.0, 3800.0)),
            overlay: AnimationSpec::tween(Duration::from_millis(120), Easing::FastOutSlowIn),
            spring: AnimationSpec::spring_gentle(),
            expand: AnimationSpec::tween(Duration::from_millis(250), Easing::FastOutSlowIn),
            layout: AnimationSpec::tween(Duration::from_millis(300), Easing::EaseOut),
            default_spatial: AnimationSpec::spring(SpringSpec::new(0.9, 700.0)),
            fast_spatial: AnimationSpec::spring(SpringSpec::new(0.9, 1400.0)),
            slow_spatial: AnimationSpec::spring(SpringSpec::new(0.9, 300.0)),
            default_effects: AnimationSpec::spring(SpringSpec::new(1.0, 1600.0)),
            fast_effects: AnimationSpec::spring(SpringSpec::new(1.0, 3800.0)),
            slow_effects: AnimationSpec::spring(SpringSpec::new(1.0, 800.0)),
        };
        scheme.fast_effects = scheme.color_fast;
        scheme
    }
}

impl MotionScheme {
    /// Compose M3 expressive scheme tokens. The tween-shaped fields keep the
    /// standard scheme's durations; only the spatial/effects springs differ.
    pub fn expressive() -> Self {
        Self {
            default_spatial: AnimationSpec::spring(SpringSpec::new(0.8, 380.0)),
            fast_spatial: AnimationSpec::spring(SpringSpec::new(0.6, 800.0)),
            slow_spatial: AnimationSpec::spring(SpringSpec::new(0.8, 200.0)),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[must_use]
pub struct Theme {
    pub colors: ColorScheme,
    pub typography: Typography,
    pub shapes: Shapes,
    pub spacing: Spacing,
    pub elevation: Elevation,
    pub motion: MotionScheme,

    pub focus: Color,
    pub scrollbar_track: Color,
    pub scrollbar_thumb: Color,
    pub button_bg: Color,
    pub button_bg_hover: Color,
    pub button_bg_pressed: Color,
}

impl Deref for Theme {
    type Target = ColorScheme;
    fn deref(&self) -> &Self::Target {
        &self.colors
    }
}

impl Default for Theme {
    fn default() -> Self {
        let colors = ColorScheme::default();
        Self {
            colors,
            typography: Typography::default(),
            shapes: Shapes::default(),
            spacing: Spacing::default(),
            elevation: Elevation::default(),
            motion: MotionScheme::default(),
            focus: colors.focus,
            scrollbar_track: Color::TRANSPARENT,
            scrollbar_thumb: colors.outline.with_alpha(179),
            button_bg: colors.primary,
            button_bg_hover: colors.primary_container,
            button_bg_pressed: colors.secondary_container,
        }
    }
}

impl Theme {
    pub fn with_colors(mut self, colors: ColorScheme) -> Self {
        self.colors = colors;
        self
    }

    /// A dark theme around the default dark color scheme.
    pub fn dark() -> Self {
        Self::default().with_colors(ColorScheme::dark())
    }

    /// A light theme: default colors swapped for the light scheme plus light
    /// chrome/button derivatives.
    pub fn light() -> Self {
        let colors = ColorScheme::light();
        Self {
            focus: colors.focus,
            scrollbar_thumb: colors.outline.with_alpha(179),
            button_bg: colors.primary,
            button_bg_hover: colors.primary_container,
            button_bg_pressed: colors.secondary_container,
            colors,
            ..Self::default()
        }
    }

    /// Whether the theme's background reads as dark, for syncing OS window
    /// chrome (titlebar / caption buttons) to the app theme.
    pub fn is_dark(&self) -> bool {
        self.colors.background.is_dark()
    }
}

/// Platform/device scale (dp->px multiplier). Platform runner should set this.
#[derive(Clone, Copy, Debug)]
pub struct Density {
    pub scale: f32,
}
impl Default for Density {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

/// Additional UI scale multiplier (app-controlled).
#[derive(Clone, Copy, Debug)]
pub struct UiScale(pub f32);
impl Default for UiScale {
    fn default() -> Self {
        Self(1.0)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct TextScale(pub f32);
impl Default for TextScale {
    fn default() -> Self {
        Self(1.0)
    }
}

pub fn with_theme<R>(theme: Theme, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<Theme>(), Box::new(theme));
        f()
    })
}

pub fn with_density<R>(density: Density, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<Density>(), Box::new(density));
        f()
    })
}

pub fn with_ui_scale<R>(s: UiScale, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<UiScale>(), Box::new(s));
        f()
    })
}

pub fn with_text_scale<R>(ts: TextScale, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<TextScale>(), Box::new(ts));
        f()
    })
}

pub fn with_minimum_interactive_component_size<R>(
    size: MinimumInteractiveComponentSize,
    f: impl FnOnce() -> R,
) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<MinimumInteractiveComponentSize>(),
            Box::new(size),
        );
        f()
    })
}

pub fn with_text_direction<R>(dir: TextDirection, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<TextDirection>(), Box::new(dir));
        f()
    })
}

pub fn with_locale<R>(tag: impl AsRef<str>, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<LocaleTag>(),
            Box::new(LocaleTag(tag.as_ref().to_string())),
        );
        f()
    })
}

pub fn with_window_insets<R>(insets: WindowInsets, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<WindowInsets>(), Box::new(insets));
        f()
    })
}

/// Run `f` with `insets` marked as consumed: anything composed inside sees the
/// ambient window insets minus the consumed ones (Compose
/// `Modifier.consumeWindowInsets`). Applies no padding itself.
pub fn consume_window_insets<R>(insets: WindowInsets, f: impl FnOnce() -> R) -> R {
    with_window_insets(window_insets().exclude(insets), f)
}

/// Compose `LocalTextSelectionColors`: handle and highlight colors for text
/// selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSelectionColors {
    pub handle: Color,
    pub background: Color,
}

impl Default for TextSelectionColors {
    fn default() -> Self {
        let th = theme();
        Self {
            handle: th.colors.primary,
            background: th.colors.primary.with_alpha_f32(0.4),
        }
    }
}

pub fn with_text_selection_colors<R>(colors: TextSelectionColors, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<TextSelectionColors>(), Box::new(colors));
        f()
    })
}

pub fn text_selection_colors() -> TextSelectionColors {
    let value = get_local::<TextSelectionColors>().unwrap_or_default();
    record_local(LocalId::TextSelectionColors, &value, |v| {
        fingerprint_color(&v.handle) ^ fingerprint_color(&v.background).rotate_left(17)
    });
    value
}

/// Per-subtree ripple configuration (Compose `LocalRippleConfiguration`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RippleConfiguration {
    pub color: Option<Color>,
    pub ripple_alpha: Option<RippleAlpha>,
    pub enabled: bool,
}

/// Per-state ripple alphas (Compose `RippleAlpha`). Each `None` keeps the
/// default for that state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RippleAlpha {
    pub pressed_alpha: Option<f32>,
    pub focused_alpha: Option<f32>,
    pub dragged_alpha: Option<f32>,
    pub hovered_alpha: Option<f32>,
}

impl RippleAlpha {
    pub const fn new() -> Self {
        Self {
            pressed_alpha: None,
            focused_alpha: None,
            dragged_alpha: None,
            hovered_alpha: None,
        }
    }

    /// The same alpha for every state.
    pub const fn all(alpha: f32) -> Self {
        Self {
            pressed_alpha: Some(alpha),
            focused_alpha: Some(alpha),
            dragged_alpha: Some(alpha),
            hovered_alpha: Some(alpha),
        }
    }
}

impl Default for RippleConfiguration {
    fn default() -> Self {
        Self {
            color: None,
            ripple_alpha: None,
            enabled: true,
        }
    }
}

impl RippleConfiguration {
    pub fn new() -> Self {
        Self {
            color: None,
            ripple_alpha: None,
            enabled: true,
        }
    }
}

pub fn with_ripple_configuration<R>(config: RippleConfiguration, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<RippleConfiguration>(), Box::new(config));
        f()
    })
}

pub fn ripple_configuration() -> RippleConfiguration {
    let value = get_local::<RippleConfiguration>().unwrap_or(RippleConfiguration {
        color: None,
        ripple_alpha: None,
        enabled: true,
    });
    record_local(LocalId::RippleConfiguration, &value, |v| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        format!("{v:?}").hash(&mut hasher);
        hasher.finish()
    });
    value
}

#[derive(Clone, Copy, Debug)]
pub struct ContentColor(pub Color);

pub fn with_content_color<R>(color: Color, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<ContentColor>(), Box::new(ContentColor(color)));
        f()
    })
}

/// Compose `LocalAbsoluteTonalElevation`: the sum of the tonal elevations of
/// every enclosing `Surface`. Components that paint their own tonal overlay
/// add it to their local elevation so nested surfaces do not double-tint.
#[derive(Clone, Copy, Debug, Default)]
pub struct AbsoluteTonalElevation(pub Dp);

pub fn with_absolute_tonal_elevation<R>(elevation: Dp, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<AbsoluteTonalElevation>(),
            Box::new(AbsoluteTonalElevation(elevation)),
        );
        f()
    })
}

pub fn absolute_tonal_elevation() -> Dp {
    let value = get_local::<AbsoluteTonalElevation>()
        .map(|e| e.0)
        .unwrap_or(Dp::ZERO);
    record_local(LocalId::AbsoluteTonalElevation, &value, |v| {
        fingerprint_f32(v.0)
    });
    value
}

/// Compose `LocalTonalElevationEnabled`: when false, surfaces skip the
/// tonal elevation overlay.
#[derive(Clone, Copy, Debug)]
pub struct TonalElevationEnabled(pub bool);

pub fn with_tonal_elevation_enabled<R>(enabled: bool, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<TonalElevationEnabled>(),
            Box::new(TonalElevationEnabled(enabled)),
        );
        f()
    })
}

/// User-configured "time to take action" for transient messages, in ms
/// (Compose's `AccessibilityManager.calculateRecommendedTimeoutMillis`).
#[derive(Clone, Copy, Debug)]
pub struct AccessibilityTimeout(pub Option<u64>);

pub fn with_accessibility_timeout<R>(timeout: Option<u64>, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<AccessibilityTimeout>(),
            Box::new(AccessibilityTimeout(timeout)),
        );
        f()
    })
}

pub fn accessibility_timeout() -> Option<u64> {
    let value = get_local::<AccessibilityTimeout>().and_then(|v| v.0);
    record_local(LocalId::AccessibilityTimeout, &value, |v| {
        v.map(|ms| ms as u64).unwrap_or(0)
    });
    value
}

pub fn tonal_elevation_enabled() -> bool {
    let value = get_local::<TonalElevationEnabled>()
        .map(|v| v.0)
        .unwrap_or(true);
    record_local(LocalId::TonalElevationEnabled, &value, |v| {
        fingerprint_f32(if *v { 1.0 } else { 0.0 })
    });
    value
}

pub fn content_color() -> Color {
    let value = get_local::<ContentColor>()
        .map(|color| color.0)
        .unwrap_or_else(|| {
            get_local::<Theme>()
                .unwrap_or_else(|| defaults().read().theme)
                .on_surface
        });
    record_local(LocalId::ContentColor, &value, fingerprint_color);
    value
}

/// Compose `@Composable contentColorFor(backgroundColor)`.
/// Scheme role pair if known, otherwise the current `LocalContentColor`.
pub fn content_color_for(background: Color) -> Color {
    if let Some(c) = theme().colors.content_color_for(background) {
        return c;
    }
    content_color()
}

/// Composition-local default text size ([`Sp`]). Bare `Text(...)`
/// children inherit the container's typography instead of the global default.
#[derive(Clone, Copy, Debug)]
pub struct TextSize(pub Sp);

pub fn with_text_size<R>(size: Sp, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<TextSize>(), Box::new(TextSize(size)));
        f()
    })
}

pub fn text_size() -> Option<Sp> {
    let value = get_local::<TextSize>().map(|size| size.0);
    record_local(LocalId::TextSize, &value, |value| {
        fingerprint_text_size(*value)
    });
    value
}

/// Composition-local ambient text style (Compose `LocalTextStyle`). Bare
/// `Text(...)` inherits family, weight, style, spacing and line height from
/// it; an explicit `with_text_size` still wins for the size.
#[derive(Clone, Debug)]
pub struct LocalTextStyle(pub crate::text::TextStyle);

fn fingerprint_text_style(value: &Option<crate::text::TextStyle>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    format!("{value:?}").hash(&mut hasher);
    hasher.finish()
}

pub fn with_text_style<R>(style: crate::text::TextStyle, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<LocalTextStyle>(),
            Box::new(LocalTextStyle(style)),
        );
        f()
    })
}

fn raw_text_style() -> Option<crate::text::TextStyle> {
    LOCALS_STACK.with(|stack| {
        for frame in stack.borrow().iter().rev() {
            if let Some(value) = frame.get(&TypeId::of::<LocalTextStyle>())
                && let Some(style) = value.downcast_ref::<LocalTextStyle>()
            {
                return Some(style.0.clone());
            }
        }
        None
    })
}

pub fn text_style() -> Option<crate::text::TextStyle> {
    let value = raw_text_style();
    record_local(LocalId::TextStyle, &value, fingerprint_text_style);
    value
}

/// Ambient font family: local text style first, then the theme's typography
/// family. `None` means the platform default (`"sans-serif"`).
pub fn font_family_default() -> Option<&'static str> {
    text_style()
        .and_then(|style| style.font_family)
        .or_else(|| theme().typography.font_family)
}

/// Composition-local default indication (ripple/highlight) factory.
/// Components like `Button` read this to get the default press feedback.
/// Mirrors Compose's `LocalIndication`.
#[derive(Clone, Debug, Default)]
pub struct LocalIndication(pub Option<Rc<dyn IndicationNodeFactory>>);

pub fn with_local_indication<R>(
    indication: Option<Rc<dyn IndicationNodeFactory>>,
    f: impl FnOnce() -> R,
) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            std::any::TypeId::of::<LocalIndication>(),
            Box::new(LocalIndication(indication)),
        );
        f()
    })
}

/// Optional composition-local override for [`crate::input::InputMode`].
/// Mirrors Compose `LocalInputModeManager` for tests and nested hosts.
#[derive(Clone, Copy, Debug)]
struct LocalInputMode(pub crate::input::InputMode);

/// Override input mode for a composition subtree.
pub fn with_input_mode<R>(mode: crate::input::InputMode, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(
            TypeId::of::<LocalInputMode>(),
            Box::new(LocalInputMode(mode)),
        );
        f()
    })
}

/// Read a composition-local input mode override, if any.
pub(crate) fn local_input_mode() -> Option<crate::input::InputMode> {
    let value = get_local::<LocalInputMode>().map(|mode| mode.0);
    let effective = value.unwrap_or_else(crate::input::default_input_mode);
    record_local(LocalId::InputMode, &effective, |value| {
        fingerprint_input_mode(*value)
    });
    value
}

fn raw_local_indication() -> Option<Rc<dyn IndicationNodeFactory>> {
    LOCALS_STACK.with(|stack| {
        for frame in stack.borrow().iter().rev() {
            if let Some(value) = frame.get(&TypeId::of::<LocalIndication>())
                && let Some(indication) = value.downcast_ref::<LocalIndication>()
            {
                return indication.0.clone();
            }
        }
        None
    })
}

pub fn local_indication() -> Option<Rc<dyn IndicationNodeFactory>> {
    let value = raw_local_indication();
    record_local(LocalId::Indication, &value, fingerprint_indication);
    value
}

/// System window insets (status bar, navigation bar, IME keyboard, etc.)
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowInsets {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
    /// Soft keyboard (IME) inset from bottom of screen. Set by platform runner
    /// when the keyboard opens/closes. Used by `imePadding()` modifier.
    pub ime_bottom: f32,
    /// Physical corner radius of the display in px, or 0 when the platform
    /// does not report one.
    pub corner_radius: f32,
}

/// Sides selected for [`WindowInsets::only`] (Compose `WindowInsetsSides`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WindowInsetsSides(u8);

impl WindowInsetsSides {
    pub const TOP: Self = Self(1);
    pub const BOTTOM: Self = Self(2);
    pub const LEFT: Self = Self(4);
    pub const RIGHT: Self = Self(8);
    pub const HORIZONTAL: Self = Self(4 | 8);
    pub const VERTICAL: Self = Self(1 | 2);
    pub const START: Self = Self::LEFT;
    pub const END: Self = Self::RIGHT;
    pub const ALL: Self = Self(1 | 2 | 4 | 8);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for WindowInsetsSides {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl WindowInsets {
    /// Keep only the given sides (Compose `WindowInsets.only`).
    pub fn only(self, sides: WindowInsetsSides) -> Self {
        let pick = |keep: bool, value: f32| if keep { value } else { 0.0 };
        Self {
            top: pick(sides.contains(WindowInsetsSides::TOP), self.top),
            bottom: pick(sides.contains(WindowInsetsSides::BOTTOM), self.bottom),
            left: pick(sides.contains(WindowInsetsSides::LEFT), self.left),
            right: pick(sides.contains(WindowInsetsSides::RIGHT), self.right),
            ime_bottom: pick(sides.contains(WindowInsetsSides::BOTTOM), self.ime_bottom),
            corner_radius: self.corner_radius,
        }
    }

    /// Combine with `other`, taking the larger value per side
    /// (Compose `WindowInsets.union`).
    pub fn union(self, other: Self) -> Self {
        Self {
            top: self.top.max(other.top),
            bottom: self.bottom.max(other.bottom),
            left: self.left.max(other.left),
            right: self.right.max(other.right),
            ime_bottom: self.ime_bottom.max(other.ime_bottom),
            corner_radius: self.corner_radius.max(other.corner_radius),
        }
    }

    /// Subtract `other`, saturating at zero (Compose `WindowInsets.exclude`).
    pub fn exclude(self, other: Self) -> Self {
        let sub = |a: f32, b: f32| (a - b).max(0.0);
        Self {
            top: sub(self.top, other.top),
            bottom: sub(self.bottom, other.bottom),
            left: sub(self.left, other.left),
            right: sub(self.right, other.right),
            ime_bottom: sub(self.ime_bottom, other.ime_bottom),
            corner_radius: self.corner_radius,
        }
    }

    /// Express the insets as padding (Compose `asPaddingValues`).
    pub fn as_padding_values(self) -> crate::PaddingValues {
        crate::PaddingValues {
            left: crate::Dp(crate::units::Px(self.left).to_dp().0),
            right: crate::Dp(crate::units::Px(self.right).to_dp().0),
            top: crate::Dp(crate::units::Px(self.top).to_dp().0),
            bottom: crate::Dp(crate::units::Px(self.bottom).to_dp().0),
        }
    }
}

/// Set the global default window insets (platform should call this when insets change).
pub fn set_window_insets_default(insets: WindowInsets) {
    let changed = {
        let mut defaults = defaults().write();
        let old = defaults.window_insets;
        let changed = old.top.to_bits() != insets.top.to_bits()
            || old.bottom.to_bits() != insets.bottom.to_bits()
            || old.left.to_bits() != insets.left.to_bits()
            || old.right.to_bits() != insets.right.to_bits()
            || old.ime_bottom.to_bits() != insets.ime_bottom.to_bits()
            || old.corner_radius.to_bits() != insets.corner_radius.to_bits();
        defaults.window_insets = insets;
        changed
    };
    set_local_boxed(TypeId::of::<WindowInsets>(), Box::new(insets));
    if changed {
        crate::request_frame();
    }
}

/// Update just the IME bottom inset (keyboard height in px). Platform runners
/// call this when the soft keyboard opens/closes.
pub fn set_ime_inset(height_px: f32) {
    let insets = {
        let mut defaults = defaults().write();
        let changed = defaults.window_insets.ime_bottom.to_bits() != height_px.to_bits();
        defaults.window_insets.ime_bottom = height_px;
        (changed, defaults.window_insets)
    };
    set_local_boxed(TypeId::of::<WindowInsets>(), Box::new(insets.1));
    if insets.0 {
        crate::request_frame();
    }
}

/// Query current window insets.
pub fn window_insets() -> WindowInsets {
    let value = get_local::<WindowInsets>().unwrap_or_else(|| defaults().read().window_insets);
    record_local(LocalId::WindowInsets, &value, fingerprint_window_insets);
    value
}

/// Set the logical window container size (in dp). The `LayoutEngine` calls
/// this on every layout from the physical viewport + density.
pub fn set_window_container_size(width_dp: f32, height_dp: f32) {
    if set_container_size(width_dp, height_dp) {
        crate::request_frame();
    }
}

/// Set just the logical window container width (in dp). Prefer
/// [`set_window_container_size`]. Kept for hosts that update one axis at a time.
pub fn set_window_container_width(w_dp: f32) {
    if set_container_size(w_dp, container_size().1) {
        crate::request_frame();
    }
}

/// Set just the logical window container height (in dp). Prefer
/// [`set_window_container_size`]. Kept for hosts that update one axis at a time.
pub fn set_window_container_height(h_dp: f32) {
    if set_container_size(container_size().0, h_dp) {
        crate::request_frame();
    }
}

/// The logical window container width in dp (used by Material dropdowns).
pub fn get_window_container_width() -> f32 {
    let value = container_size().0;
    record_local(LocalId::ContainerWidth, &value, |value| {
        fingerprint_f32(*value)
    });
    value
}

/// The logical window container height in dp (used by Material search bars).
pub fn get_window_container_height() -> f32 {
    let value = container_size().1;
    record_local(LocalId::ContainerHeight, &value, |value| {
        fingerprint_f32(*value)
    });
    value
}

/// Coarse width category for a window, computed from its current size.
///
/// Thresholds (in dp) match the Material 3 adaptive spec:
///
/// - [`WidthClass::Compact`]    : width < 600 dp
/// - [`WidthClass::Medium`]     : 600 dp <= width < 840 dp
/// - [`WidthClass::Expanded`]   : 840 dp <= width < 1200 dp
/// - [`WidthClass::Large`]      : 1200 dp <= width < 1600 dp
/// - [`WidthClass::ExtraLarge`] : width >= 1600 dp
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, PartialOrd, Ord)]
pub enum WidthClass {
    #[default]
    Compact,
    Medium,
    Expanded,
    Large,
    ExtraLarge,
}

/// Coarse height category for a window, computed from its current size.
///
/// Thresholds (in dp) match the Material 3 adaptive spec:
///
/// - [`HeightClass::Compact`]  : height < 480 dp
/// - [`HeightClass::Medium`]   : 480 dp <= height < 900 dp
/// - [`HeightClass::Expanded`] : height >= 900 dp
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum HeightClass {
    #[default]
    Compact,
    Medium,
    Expanded,
}

/// Whether the window should forbid screenshots (Compose `SecureFlagPolicy`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SecureFlagPolicy {
    /// Keep whatever the window already has.
    #[default]
    Inherit,
    /// Forbid screenshots.
    SecureOn,
    /// Allow screenshots.
    SecureOff,
}

static SECURE_FLAG_POLICY: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
static SECURE_LAYERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
static UNSECURED_LAYERS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Default)]
pub struct SecureLayer(Cell<SecureFlagPolicy>);

impl SecureLayer {
    pub fn set(&self, policy: SecureFlagPolicy) {
        let old = self.0.replace(policy);
        if old == policy {
            return;
        }
        let counter = |policy| match policy {
            SecureFlagPolicy::SecureOn => Some(&SECURE_LAYERS),
            SecureFlagPolicy::SecureOff => Some(&UNSECURED_LAYERS),
            SecureFlagPolicy::Inherit => None,
        };
        if let Some(count) = counter(policy) {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        if let Some(count) = counter(old) {
            count.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Drop for SecureLayer {
    fn drop(&mut self) {
        self.set(SecureFlagPolicy::Inherit);
    }
}

/// Publish the secure-flag policy for the platform window backend.
pub fn set_secure_flag_policy(policy: SecureFlagPolicy) {
    SECURE_FLAG_POLICY.store(
        match policy {
            SecureFlagPolicy::Inherit => 0,
            SecureFlagPolicy::SecureOn => 1,
            SecureFlagPolicy::SecureOff => 2,
        },
        std::sync::atomic::Ordering::Relaxed,
    );
}

/// The secure-flag policy last published by the UI.
pub fn secure_flag_policy() -> SecureFlagPolicy {
    use std::sync::atomic::Ordering::Relaxed;
    let base = SECURE_FLAG_POLICY.load(Relaxed);
    if base == 1 || SECURE_LAYERS.load(Relaxed) > 0 {
        SecureFlagPolicy::SecureOn
    } else if base == 2 || UNSECURED_LAYERS.load(Relaxed) > 0 {
        SecureFlagPolicy::SecureOff
    } else {
        SecureFlagPolicy::Inherit
    }
}

/// Snapshot of the current window's size category.
///
/// The `LayoutEngine` updates the `WindowSizeClass` default local every time
/// the window is resized, so UI can read it via [`window_size_class()`] during
/// composition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct WindowSizeClass {
    pub width: WidthClass,
    pub height: HeightClass,
    /// Physical posture of a foldable, when the platform reports one.
    pub posture: Posture,
}

/// Device posture for foldables (Compose `WindowPosture`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Posture {
    /// A normal, unfolded window.
    #[default]
    Flat,
    /// Half-folded like a book, one pane on each side.
    Book,
    /// Half-folded like a tent, content on the table half.
    Tabletop,
}

impl WindowSizeClass {
    /// `true` when there is enough horizontal space for multi-pane layouts.
    pub fn is_expanded_width(&self) -> bool {
        self.width >= WidthClass::Expanded
    }
    /// `true` when there is enough horizontal space for a two-pane layout
    /// (list + detail). Per M3 this is Medium or wider.
    pub fn is_at_least_medium_width(&self) -> bool {
        self.width >= WidthClass::Medium
    }
}

/// Compute a [`WindowSizeClass`] from a window size in physical pixels and
/// the current dp->px density scale (`Density.scale * UiScale.0`).
pub fn calculate_window_size_class(
    width_px: u32,
    height_px: u32,
    density_scale: f32,
) -> WindowSizeClass {
    let density = density_scale.max(0.0001);
    let width_dp = (width_px as f32) / density;
    let height_dp = (height_px as f32) / density;

    let width = if width_dp < 600.0 {
        WidthClass::Compact
    } else if width_dp < 840.0 {
        WidthClass::Medium
    } else if width_dp < 1200.0 {
        WidthClass::Expanded
    } else if width_dp < 1600.0 {
        WidthClass::Large
    } else {
        WidthClass::ExtraLarge
    };
    let height = if height_dp < 480.0 {
        HeightClass::Compact
    } else if height_dp < 900.0 {
        HeightClass::Medium
    } else {
        HeightClass::Expanded
    };

    WindowSizeClass {
        width,
        height,
        ..Default::default()
    }
}

/// Set the global default window size class used when no local is active.
/// Called by the `LayoutEngine` on resize.
pub fn set_window_size_class_default(class: WindowSizeClass) {
    let changed = {
        let mut defaults = defaults().write();
        let changed = defaults.window_size_class != class;
        defaults.window_size_class = class;
        changed
    };
    if changed {
        crate::request_frame();
    }
}

/// Override the window size class for a subtree of the composition.
pub fn with_window_size_class<R>(class: WindowSizeClass, f: impl FnOnce() -> R) -> R {
    with_locals_frame(|| {
        set_local_boxed(TypeId::of::<WindowSizeClass>(), Box::new(class));
        f()
    })
}

/// Query current window size class. Returns a default-initialized
/// `WindowSizeClass` (Compact/Compact) if nothing has been set yet.
pub fn window_size_class() -> WindowSizeClass {
    let value =
        get_local::<WindowSizeClass>().unwrap_or_else(|| defaults().read().window_size_class);
    record_local(
        LocalId::WindowSizeClass,
        &value,
        fingerprint_window_size_class,
    );
    value
}

pub fn theme() -> Theme {
    let value = get_local::<Theme>().unwrap_or_else(|| defaults().read().theme);
    record_local(LocalId::Theme, &value, fingerprint_theme);
    value
}

pub fn theme_fingerprint() -> u64 {
    fingerprint_theme(&theme())
}

/// Same as [`theme_fingerprint`], but reuses a [`Theme`] the caller already
/// read. Fingerprinting formats the whole theme, so caching code should take
/// this overload rather than reading the local twice.
pub fn theme_fingerprint_of(theme: &Theme) -> u64 {
    fingerprint_theme(theme)
}

pub fn density() -> Density {
    let value = get_local::<Density>().unwrap_or_else(|| defaults().read().density);
    record_local(LocalId::Density, &value, |value| {
        fingerprint_f32(value.scale)
    });
    value
}

pub fn ui_scale() -> UiScale {
    let value = get_local::<UiScale>().unwrap_or_else(|| defaults().read().ui_scale);
    record_local(LocalId::UiScale, &value, |value| fingerprint_f32(value.0));
    value
}

pub fn text_scale() -> TextScale {
    let value = get_local::<TextScale>().unwrap_or_else(|| defaults().read().text_scale);
    record_local(LocalId::TextScale, &value, |value| fingerprint_f32(value.0));
    value
}

pub fn text_direction() -> TextDirection {
    let value = get_local::<TextDirection>().unwrap_or_else(|| defaults().read().text_direction);
    record_local(LocalId::TextDirection, &value, fingerprint_text_direction);
    value
}

pub fn minimum_interactive_component_size() -> MinimumInteractiveComponentSize {
    let value = get_local::<MinimumInteractiveComponentSize>()
        .unwrap_or_else(|| defaults().read().minimum_interactive_component_size);
    record_local(LocalId::MinimumInteractiveComponentSize, &value, |value| {
        fingerprint_f32(value.0.width.0) ^ fingerprint_f32(value.0.height.0)
    });
    value
}

pub fn locale() -> LocaleTag {
    let value = get_local_cloned::<LocaleTag>().unwrap_or_else(|| LocaleTag(locale_default()));
    record_local(LocalId::Locale, &value, fingerprint_locale);
    value
}

pub(crate) fn local_fingerprint(id: usize) -> u64 {
    match id {
        id if id == LocalId::Theme.index() => {
            fingerprint_theme(&get_local::<Theme>().unwrap_or_else(|| defaults().read().theme))
        }
        id if id == LocalId::Density.index() => fingerprint_f32(
            get_local::<Density>()
                .unwrap_or_else(|| defaults().read().density)
                .scale,
        ),
        id if id == LocalId::UiScale.index() => fingerprint_f32(
            get_local::<UiScale>()
                .unwrap_or_else(|| defaults().read().ui_scale)
                .0,
        ),
        id if id == LocalId::TextScale.index() => fingerprint_f32(
            get_local::<TextScale>()
                .unwrap_or_else(|| defaults().read().text_scale)
                .0,
        ),
        id if id == LocalId::TextDirection.index() => fingerprint_text_direction(
            &get_local::<TextDirection>().unwrap_or_else(|| defaults().read().text_direction),
        ),
        id if id == LocalId::WindowInsets.index() => fingerprint_window_insets(
            &get_local::<WindowInsets>().unwrap_or_else(|| defaults().read().window_insets),
        ),
        id if id == LocalId::WindowSizeClass.index() => fingerprint_window_size_class(
            &get_local::<WindowSizeClass>().unwrap_or_else(|| defaults().read().window_size_class),
        ),
        id if id == LocalId::ContainerWidth.index() => fingerprint_f32(container_size().0),
        id if id == LocalId::ContainerHeight.index() => fingerprint_f32(container_size().1),
        id if id == LocalId::ContentColor.index() => fingerprint_color(
            &get_local::<ContentColor>()
                .map(|value| value.0)
                .unwrap_or_else(|| {
                    get_local::<Theme>()
                        .unwrap_or_else(|| defaults().read().theme)
                        .on_surface
                }),
        ),
        id if id == LocalId::TextSize.index() => {
            fingerprint_text_size(get_local::<TextSize>().map(|value| value.0))
        }
        id if id == LocalId::AbsoluteTonalElevation.index() => fingerprint_f32(
            get_local::<AbsoluteTonalElevation>()
                .map(|value| value.0.0)
                .unwrap_or(0.0),
        ),
        id if id == LocalId::RippleConfiguration.index() => {
            let v = get_local::<RippleConfiguration>().unwrap_or(RippleConfiguration {
                color: None,
                ripple_alpha: None,
                enabled: true,
            });
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            format!("{v:?}").hash(&mut hasher);
            hasher.finish()
        }
        id if id == LocalId::AccessibilityTimeout.index() => get_local::<AccessibilityTimeout>()
            .and_then(|v| v.0)
            .unwrap_or(0),
        id if id == LocalId::MinimumInteractiveComponentSize.index() => {
            let v = get_local::<MinimumInteractiveComponentSize>()
                .unwrap_or_else(|| defaults().read().minimum_interactive_component_size);
            fingerprint_f32(v.0.width.0) ^ fingerprint_f32(v.0.height.0)
        }
        id if id == LocalId::TonalElevationEnabled.index() => fingerprint_f32(
            if get_local::<TonalElevationEnabled>()
                .map(|v| v.0)
                .unwrap_or(true)
            {
                1.0
            } else {
                0.0
            },
        ),
        id if id == LocalId::TextSelectionColors.index() => {
            let v = get_local::<TextSelectionColors>().unwrap_or_default();
            fingerprint_color(&v.handle) ^ fingerprint_color(&v.background).rotate_left(17)
        }
        id if id == LocalId::Indication.index() => fingerprint_indication(&raw_local_indication()),
        id if id == LocalId::InputMode.index() => {
            fingerprint_input_mode(crate::input::input_mode())
        }
        id if id == LocalId::TextStyle.index() => fingerprint_text_style(&raw_text_style()),
        id if id == LocalId::Locale.index() => fingerprint_locale(
            &get_local_cloned::<LocaleTag>().unwrap_or_else(|| LocaleTag(locale_default())),
        ),
        _ => 0,
    }
}

pub fn locals_stamp() -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for id in 0..LOCAL_COUNT {
        id.hash(&mut hasher);
        local_fingerprint(id).hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {

    #[test]
    fn window_inset_sides_select_and_combine() {
        let insets = WindowInsets {
            top: 10.0,
            bottom: 20.0,
            left: 30.0,
            right: 40.0,
            ime_bottom: 5.0,
            corner_radius: 1.0,
        };
        let horizontal = insets.only(WindowInsetsSides::HORIZONTAL);
        assert_eq!((horizontal.left, horizontal.right), (30.0, 40.0));
        assert_eq!((horizontal.top, horizontal.bottom), (0.0, 0.0));
        let vertical = insets.only(WindowInsetsSides::TOP | WindowInsetsSides::BOTTOM);
        assert_eq!(
            (vertical.top, vertical.bottom, vertical.ime_bottom),
            (10.0, 20.0, 5.0)
        );
        let union = WindowInsets {
            top: 15.0,
            ..Default::default()
        }
        .union(insets);
        assert_eq!(union.top, 15.0);
        assert_eq!(union.right, 40.0);
        let excluded = insets.exclude(WindowInsets {
            top: 4.0,
            left: 50.0,
            ..Default::default()
        });
        assert_eq!((excluded.top, excluded.left), (6.0, 0.0));
        assert_eq!(excluded.corner_radius, 1.0);
    }

    #[test]
    fn consumed_window_insets_hide_those_sides_from_descendants() {
        let ambient = WindowInsets {
            top: 24.0,
            bottom: 30.0,
            left: 4.0,
            right: 8.0,
            ime_bottom: 300.0,
            corner_radius: 2.0,
        };
        with_window_insets(ambient, || {
            let seen = consume_window_insets(
                WindowInsets {
                    top: 10.0,
                    bottom: 12.0,
                    ..Default::default()
                },
                window_insets,
            );
            assert_eq!(seen.top, 14.0);
            assert_eq!(seen.bottom, 18.0);
            assert_eq!((seen.left, seen.right), (4.0, 8.0));
            assert_eq!(seen.ime_bottom, 300.0);
            assert_eq!(seen.corner_radius, 2.0);
            assert_eq!(window_insets(), ambient);
        });
    }
    use super::*;

    #[test]
    fn width_class_thresholds_match_m3() {
        // Density 1.0 (1 dp = 1 px) for clarity.
        assert_eq!(
            calculate_window_size_class(100, 100, 1.0).width,
            WidthClass::Compact
        );
        assert_eq!(
            calculate_window_size_class(599, 100, 1.0).width,
            WidthClass::Compact
        );
        assert_eq!(
            calculate_window_size_class(600, 100, 1.0).width,
            WidthClass::Medium
        );
        assert_eq!(
            calculate_window_size_class(839, 100, 1.0).width,
            WidthClass::Medium
        );
        assert_eq!(
            calculate_window_size_class(840, 100, 1.0).width,
            WidthClass::Expanded
        );
        assert_eq!(
            calculate_window_size_class(1199, 100, 1.0).width,
            WidthClass::Expanded
        );
        assert_eq!(
            calculate_window_size_class(1200, 100, 1.0).width,
            WidthClass::Large
        );
        assert_eq!(
            calculate_window_size_class(1599, 100, 1.0).width,
            WidthClass::Large
        );
        assert_eq!(
            calculate_window_size_class(1600, 100, 1.0).width,
            WidthClass::ExtraLarge
        );
        assert_eq!(
            calculate_window_size_class(2000, 100, 1.0).width,
            WidthClass::ExtraLarge
        );
    }

    #[test]
    fn height_class_thresholds_match_m3() {
        assert_eq!(
            calculate_window_size_class(100, 100, 1.0).height,
            HeightClass::Compact
        );
        assert_eq!(
            calculate_window_size_class(100, 479, 1.0).height,
            HeightClass::Compact
        );
        assert_eq!(
            calculate_window_size_class(100, 480, 1.0).height,
            HeightClass::Medium
        );
        assert_eq!(
            calculate_window_size_class(100, 899, 1.0).height,
            HeightClass::Medium
        );
        assert_eq!(
            calculate_window_size_class(100, 900, 1.0).height,
            HeightClass::Expanded
        );
    }

    #[test]
    fn density_scales_thresholds() {
        // 2.0x density: 600 dp = 1200 px.
        let c = calculate_window_size_class(1199, 100, 2.0);
        assert_eq!(c.width, WidthClass::Compact);
        let c = calculate_window_size_class(1200, 100, 2.0);
        assert_eq!(c.width, WidthClass::Medium);
        let c = calculate_window_size_class(1700, 100, 2.0);
        assert_eq!(c.width, WidthClass::Expanded);
        let c = calculate_window_size_class(2500, 100, 2.0);
        assert_eq!(c.width, WidthClass::Large);
        let c = calculate_window_size_class(3300, 100, 2.0);
        assert_eq!(c.width, WidthClass::ExtraLarge);
        let c = WindowSizeClass {
            width: WidthClass::ExtraLarge,
            height: HeightClass::Compact,
            ..Default::default()
        };
        assert!(c.is_expanded_width(), "wider classes are still expanded");
        assert!(c.is_at_least_medium_width());
    }

    #[test]
    fn is_at_least_medium_width() {
        let c = WindowSizeClass {
            width: WidthClass::Compact,
            height: HeightClass::Compact,
            ..Default::default()
        };
        assert!(!c.is_at_least_medium_width());
        let c = WindowSizeClass {
            width: WidthClass::Medium,
            height: HeightClass::Compact,
            ..Default::default()
        };
        assert!(c.is_at_least_medium_width());
        let c = WindowSizeClass {
            width: WidthClass::Expanded,
            height: HeightClass::Compact,
            ..Default::default()
        };
        assert!(c.is_at_least_medium_width());
    }
}
