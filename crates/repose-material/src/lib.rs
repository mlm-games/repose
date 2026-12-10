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
#[allow(non_snake_case)]
pub fn Icon(symbol: Symbol) -> View {
    Text(symbol.codepoint.to_string())
        .font_family(if symbol.filled {
            "Material Symbols Filled"
        } else {
            "Material Symbols Outlined"
        })
        .size(Sp(24.0))
}
