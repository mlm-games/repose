pub mod material3;
pub mod ripple;
mod symbol;
pub use symbol::Symbol;

use repose_core::{Sp, View};
use repose_ui::{Text, TextStyle};

/// Register a font blob into the global FontSystem.
pub fn install_material_symbols_font(bytes: &[u8]) {
    repose_text::register_font_data(bytes);
}

/// Declare a set of Material Symbols by name.
#[macro_export]
macro_rules! material_symbols {
    ( $($name:ident : $ch:literal),* $(,)? ) => {
        pub struct Symbols;
        impl Symbols {
            $(
                pub const $name: $crate::Symbol =
                    $crate::Symbol::new(stringify!($name), $ch);
            )*
        }
    };
}

/// Declare filled variants of Material Symbols on an existing `Symbols`
/// struct declared by [`material_symbols!`].
#[macro_export]
macro_rules! material_symbols_filled {
    ( $($name:ident : $ch:literal),* $(,)? ) => {
        impl Symbols {
            $(
                pub const $name: $crate::Symbol =
                    $crate::Symbol::new_filled(stringify!($name), $ch);
            )*
        }
    };
}

/// A Material Symbol icon.
///
/// Icons are laid out in `dp`, not `sp`: Compose's `Icon` uses a 24.dp box, so
/// the glyph must not grow with the user's font scale. Screen readers get the
/// composable's own description, never the private-use glyph codepoint.
///
/// The built-in set is deliberately glyph-based: Material Symbols ship with
/// this crate as a font, so there is no per-path `ImageVector` data. Use
/// [`ImageIcon`] for painter-backed vector content.
#[allow(non_snake_case)]
pub fn Icon(symbol: Symbol) -> View {
    let scale = repose_core::locals::text_scale().0.max(0.01);
    Text(symbol.codepoint.to_string())
        .font_family(if symbol.filled {
            "Material Symbols Filled"
        } else {
            "Material Symbols Outlined"
        })
        .size(Sp(24.0 / scale))
        .letter_spacing(Sp::ZERO)
        .semantics(repose_core::Semantics::new(repose_core::Role::Image).with_hidden())
}

/// A Material Symbol that mirrors horizontally in RTL layouts when
/// `auto_mirror` is set (Compose `Icon`'s `autoMirror`).
#[allow(non_snake_case)]
pub fn IconAutoMirror(symbol: Symbol, auto_mirror: bool) -> View {
    let view = Icon(symbol);
    let rtl = repose_core::locals::text_direction() == repose_core::locals::TextDirection::Rtl;
    if auto_mirror && rtl {
        view.modifier(repose_core::Modifier::new().scale2(-1.0, 1.0))
    } else {
        view
    }
}

/// Image-based icon content with optional accessibility description and tint
/// (the Repose equivalent of Compose's painter-backed `Icon`).
#[allow(non_snake_case)]
pub fn ImageIcon(
    image: View,
    description: Option<String>,
    tint: Option<repose_core::Color>,
) -> View {
    // `None` is Compose's default: tint with the local content color.
    let tint = tint.unwrap_or_else(repose_core::locals::content_color);
    let image = if tint.3 == 0 {
        image
    } else {
        repose_ui::tint_content(image, tint)
    };
    match description {
        Some(description) => image.semantics(
            repose_core::Semantics::new(repose_core::Role::Image).with_label(description),
        ),
        None => {
            image.semantics(repose_core::Semantics::new(repose_core::Role::Image).with_hidden())
        }
    }
}

/// A Material Symbol whose screen-reader name is `description` (Compose
/// `Icon(painter, contentDescription, ...)`).
#[allow(non_snake_case)]
pub fn DescribedIcon(symbol: Symbol, description: impl Into<String>) -> View {
    let scale = repose_core::locals::text_scale().0.max(0.01);
    Text(symbol.codepoint.to_string())
        .font_family(if symbol.filled {
            "Material Symbols Filled"
        } else {
            "Material Symbols Outlined"
        })
        .size(Sp(24.0 / scale))
        .letter_spacing(Sp::ZERO)
        .semantics(
            repose_core::Semantics::new(repose_core::Role::Image).with_label(description.into()),
        )
}
