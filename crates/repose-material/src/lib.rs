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
        .semantics(repose_core::Semantics::new(repose_core::Role::Image).with_hidden(true))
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
        .semantics(
            repose_core::Semantics::new(repose_core::Role::Image).with_label(description.into()),
        )
}
