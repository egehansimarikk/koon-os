//! The look of all Kōon apps.
//!
//! * [`Palette`] holds the Material You 3 colour roles for a dark and a light
//!   theme, made from one [`Seed`] colour.
//! * [`ThemeFile`] is `~/.config/koon/theme.toml`, with the seed and the choice
//!   of light or dark. `koon-wall` writes the seed of the wallpaper there;
//!   [`watch::start`] keeps an open window up to date.
//! * [`fonts`] picks the fonts among the installed ones.
//! * `ui/koon-theme.slint` has the `Theme` global with the same roles and the
//!   shared controls. An app imports it as `@koon-theme`; its `build.rs` maps
//!   that name to the file, and [`theme_bindings!`] connects the two sides.

pub mod accent;
pub mod file;
pub mod fonts;
pub mod frame;
pub mod scheme;
#[cfg(feature = "testing")]
pub mod testing;
pub mod watch;

pub use accent::Accent;
pub use file::{Mode, ThemeFile};
pub use scheme::{Palette, Scheme, Seed, Style, contrast};

/// Connects a window to its colours. Use it once, next to
/// `slint::include_modules!()`, whose root file must export `Theme` and
/// `Scheme`.
#[macro_export]
macro_rules! theme_bindings {
    () => {
        impl From<$crate::Scheme> for Scheme {
            fn from(s: $crate::Scheme) -> Self {
                Self {
                    primary: s.primary,
                    on_primary: s.on_primary,
                    primary_container: s.primary_container,
                    on_primary_container: s.on_primary_container,
                    secondary: s.secondary,
                    on_secondary: s.on_secondary,
                    secondary_container: s.secondary_container,
                    on_secondary_container: s.on_secondary_container,
                    tertiary: s.tertiary,
                    on_tertiary: s.on_tertiary,
                    tertiary_container: s.tertiary_container,
                    on_tertiary_container: s.on_tertiary_container,
                    error: s.error,
                    on_error: s.on_error,
                    error_container: s.error_container,
                    on_error_container: s.on_error_container,
                    success: s.success,
                    on_success: s.on_success,
                    success_container: s.success_container,
                    on_success_container: s.on_success_container,
                    warning: s.warning,
                    on_warning: s.on_warning,
                    warning_container: s.warning_container,
                    on_warning_container: s.on_warning_container,
                    surface: s.surface,
                    surface_dim: s.surface_dim,
                    surface_bright: s.surface_bright,
                    surface_container_lowest: s.surface_container_lowest,
                    surface_container_low: s.surface_container_low,
                    surface_container: s.surface_container,
                    surface_container_high: s.surface_container_high,
                    surface_container_highest: s.surface_container_highest,
                    on_surface: s.on_surface,
                    on_surface_variant: s.on_surface_variant,
                    outline: s.outline,
                    outline_variant: s.outline_variant,
                    inverse_surface: s.inverse_surface,
                    inverse_on_surface: s.inverse_on_surface,
                    inverse_primary: s.inverse_primary,
                }
            }
        }

        /// Gives the window its colours, for [`koon_theme::watch::start`].
        pub fn apply_theme<W>(ui: &W, palette: &$crate::Palette, mode: $crate::Mode)
        where
            W: slint::ComponentHandle,
            for<'a> Theme<'a>: slint::Global<'a, W>,
        {
            let theme = ui.global::<Theme>();
            theme.set_dark_scheme(palette.dark.into());
            theme.set_light_scheme(palette.light.into());
            theme.set_appearance(mode.index());
            theme.set_mono($crate::fonts::mono());
            // Tests look the same on every desktop.
            theme.set_own_frame(!cfg!(test) && $crate::frame::is_ours());
            let [minimize, maximize, restore, close] = $crate::frame::labels();
            theme.set_minimize_label(minimize.into());
            theme.set_maximize_label(maximize.into());
            theme.set_restore_label(restore.into());
            theme.set_close_label(close.into());
        }
    };
}
