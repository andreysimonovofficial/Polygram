//! Встроенные шрифты и их регистрация в egui.

/// Встроенные данные шрифта Inter Regular (400).
pub const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");
/// Встроенные данные шрифта Inter Medium (500).
pub const INTER_MEDIUM: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.ttf");
/// Встроенные данные шрифта Inter SemiBold (600).
pub const INTER_SEMIBOLD: &[u8] = include_bytes!("../assets/fonts/Inter-SemiBold.ttf");
/// Встроенные данные шрифта Inter Bold (700).
pub const INTER_BOLD: &[u8] = include_bytes!("../assets/fonts/Inter-Bold.ttf");
/// Встроенные данные шрифта JetBrains Mono Regular (400).
pub const JETBRAINS_MONO_REGULAR: &[u8] =
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
/// Встроенные данные шрифта JetBrains Mono Medium (500).
pub const JETBRAINS_MONO_MEDIUM: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Medium.ttf");

/// Регистрирует начертания Inter и JetBrains Mono в контексте egui.
/// Вызывать один раз при инициализации приложения.
pub fn register_inter_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let mut font_defs = egui::FontDefinitions::default();
    font_defs.font_data.insert(
        "inter_regular".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_REGULAR)),
    );
    font_defs.font_data.insert(
        "inter_medium".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_MEDIUM)),
    );
    font_defs.font_data.insert(
        "inter_semibold".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_SEMIBOLD)),
    );
    font_defs.font_data.insert(
        "inter_bold".to_owned(),
        Arc::new(egui::FontData::from_static(INTER_BOLD)),
    );
    font_defs.font_data.insert(
        "jetbrains_mono_regular".to_owned(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_REGULAR)),
    );
    font_defs.font_data.insert(
        "jetbrains_mono_medium".to_owned(),
        Arc::new(egui::FontData::from_static(JETBRAINS_MONO_MEDIUM)),
    );
    let proportional_fallbacks = font_defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    if let Some(proportional) = font_defs.families.get_mut(&egui::FontFamily::Proportional) {
        proportional.insert(0, "inter_regular".to_owned());
    }

    for font_name in ["inter_medium", "inter_semibold", "inter_bold"] {
        let mut family_fonts = vec![font_name.to_owned(), "inter_regular".to_owned()];
        family_fonts.extend(proportional_fallbacks.iter().cloned());
        font_defs
            .families
            .insert(egui::FontFamily::Name(font_name.into()), family_fonts);
    }

    let monospace_fallbacks = font_defs
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();
    for font_name in ["jetbrains_mono_regular", "jetbrains_mono_medium"] {
        let mut family_fonts = vec![font_name.to_owned()];
        family_fonts.extend(monospace_fallbacks.iter().cloned());
        font_defs
            .families
            .insert(egui::FontFamily::Name(font_name.into()), family_fonts);
    }

    ctx.set_fonts(font_defs);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{FontFamily, FontId};

    #[test]
    fn inter_named_families_resolve_and_preserve_default_families() {
        let defaults = egui::FontDefinitions::default();
        let default_proportional = defaults.families[&FontFamily::Proportional].clone();
        let default_monospace = defaults.families[&FontFamily::Monospace].clone();
        let ctx = egui::Context::default();

        let output = ctx.run_pass(egui::RawInput::default(), |ctx| {
            register_inter_fonts(ctx);

            ctx.fonts(|fonts| {
                let definitions = fonts.definitions();
                let proportional = &definitions.families[&FontFamily::Proportional];
                assert_eq!(proportional[0], "inter_regular");
                assert_eq!(&proportional[1..], default_proportional.as_slice());
                assert_eq!(
                    definitions.families[&FontFamily::Monospace],
                    default_monospace
                );

                for font_name in ["inter_medium", "inter_semibold", "inter_bold"] {
                    let family = &definitions.families[&FontFamily::Name(font_name.into())];
                    assert_eq!(family[0], font_name);
                    assert_eq!(family[1], "inter_regular");
                    assert_eq!(&family[2..], default_proportional.as_slice());
                }
            });

            ctx.fonts_mut(|fonts| {
                for font_name in [
                    "inter_medium",
                    "inter_semibold",
                    "inter_bold",
                    "jetbrains_mono_regular",
                    "jetbrains_mono_medium",
                ] {
                    let font_id = FontId::new(13.0, FontFamily::Name(font_name.into()));
                    assert!(
                        fonts.glyph_width(&font_id, 'A') > 0.0,
                        "{font_name} did not resolve to a usable font"
                    );
                }
            });
        });
        output.drop_without_applying_deltas();
    }
}
