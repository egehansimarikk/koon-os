// SPDX-License-Identifier: GPL-3.0-or-later

include!("../../../koon-theme/compile_ui.rs");

fn main() {
    compile_ui_with("ui/app.slint", |config| {
        config
            .with_default_translation_context(slint_build::DefaultTranslationContext::None)
            .with_bundled_translations("lang")
    });
}
