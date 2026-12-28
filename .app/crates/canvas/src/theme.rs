//! Единая тёмная тема холста Polygram.
//! Источник истины для цветов и геометрии холста.

use egui::{
    epaint::Shadow,
    style::{ScrollStyle, WidgetVisuals, Widgets},
    Color32, CornerRadius, CursorIcon, FontFamily, FontId, Margin, Stroke, TextStyle, Visuals,
};
use polygram_core::types::{Direction, StatusCode};

/// Тёмная тема холста Polygram.
/// Содержит цвета и размеры, используемые при отрисовке фона и точечной сетки.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    /// Фон холста.
    pub bg: Color32,
    /// Цвет точек сетки.
    pub grid_color: Color32,
    /// Размер одной клетки в мировых координатах.
    pub cell_size: f32,
    /// Радиус точки сетки в долях от размера клетки.
    pub dot_radius_world: f32,
    /// Тень окон и контекстных меню. По умолчанию без тени.
    pub shadow: Shadow,
    /// Скругление углов внешней рамки контекстного меню.
    pub menu_frame_rounding: CornerRadius,
    /// Скругление углов пунктов (кнопок) контекстного меню.
    pub menu_item_rounding: CornerRadius,
    /// Отступ внешней рамки контекстного меню от пунктов внутри.
    pub menu_frame_margin: Margin,
    /// Фон внешней рамки контекстного меню.
    pub menu_frame_fill: Color32,
    /// Цвет контура внешней рамки контекстного меню.
    pub menu_frame_stroke_color: Color32,
    /// Толщина контура внешней рамки контекстного меню.
    pub menu_frame_stroke_width: f32,
    /// Фон пунктов контекстного меню.
    pub menu_item_bg_fill: Color32,

    // ========== Поверхности и элементы управления Stitch ==========
    /// Основной фон окон.
    pub window_bg: Color32,
    /// Фон вложенных панелей.
    pub panel_bg: Color32,
    /// Фон полей ввода и вторичных кнопок.
    pub input_bg: Color32,
    /// Фон элементов при наведении.
    pub hover_bg: Color32,
    /// Фон нажатых или сфокусированных элементов.
    pub active_bg: Color32,
    /// Фон выбранных элементов.
    pub selected_bg: Color32,
    /// Контур элементов при наведении.
    pub border_hover: Color32,
    /// Контур сфокусированных и открытых элементов.
    pub border_focus: Color32,
    /// Вторичный текст элементов управления.
    pub text_secondary: Color32,
    /// Приглушённый текст и подсказки полей ввода.
    pub text_dim: Color32,
    /// Цвет белого акцента при наведении.
    pub accent_hover: Color32,
    /// Текст на белой акцентной поверхности.
    pub on_accent: Color32,

    // ========== Объекты холста (процессы, отделы) ==========
    /// Заливка фона карточки процесса.
    pub card_bg: Color32,
    /// Граница карточки процесса.
    pub card_border: Color32,
    /// Заливка фона отдела.
    pub object_bg: Color32,
    /// Граница отдела.
    pub object_border: Color32,
    /// Акцентный цвет (рамка выделения, активные элементы).
    pub accent: Color32,
    /// Вторичный акцентный цвет.
    pub accent_secondary: Color32,
    /// Скругление углов отдела (в клетках).
    pub object_corner_radius: f32,
    /// Толщина границы отдела (в клетках).
    pub object_border_width: f32,
    /// Толщина границы отдела при наведении или выделении (в клетках).
    pub object_border_hover_width: f32,
    /// Высота шапки отдела (в клетках).
    pub object_header_height_cells: f32,
    /// Размер текста отдела.
    pub text_size: f32,
    /// Цвет основного текста отдела.
    pub text: Color32,
    /// Цвет приглушённого текста отдела (id).
    pub text_muted: Color32,
    /// Радиус порта точки сцепления.
    pub port_radius: f32,
    /// Толщина линии связи (пиксели при zoom = 1).
    pub edge_width: f32,
    /// Радиус скругления углов линии связи (пиксели при zoom = 1); 0 — острые углы.
    /// По умолчанию 6 px; на коротких коленах адаптируется под размер ступеньки.
    pub line_corner_radius: f32,

    // ========== Статусы ==========
    /// Цвет точки статуса «Ок» (зелёный).
    pub status_ok: Color32,
    /// Цвет точки статуса «Избыток» (жёлтый).
    pub status_warning: Color32,
    /// Цвет точки статуса «В процессе / Ожидается» (красный).
    pub status_deficit: Color32,
    /// Единственный голубой: идёт работа (запущенная сессия).
    pub status_running: Color32,

    // ========== Заливка фона отдела по агрегированному статусу ==========
    /// Заливка фона отдела со статусом «Ок».
    pub status_fill_ok: Color32,
    /// Заливка фона отдела со статусом «Избыток».
    pub status_fill_surplus: Color32,
    /// Заливка фона отдела со статусом «В процессе».
    pub status_fill_inprogress: Color32,
    /// Заливка фона отдела со статусом «Ожидается».
    pub status_fill_expected: Color32,
}

impl Theme {
    /// Создаёт тёмную тему по умолчанию.
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(6, 6, 6),
            grid_color: Color32::from_rgb(49, 49, 58),
            cell_size: 16.0,
            dot_radius_world: 0.04,
            shadow: Shadow::NONE,
            menu_frame_rounding: CornerRadius::same(8),
            menu_item_rounding: CornerRadius::same(2),
            menu_frame_margin: Margin::same(4),
            menu_frame_fill: Color32::from_rgb(30, 30, 30),
            menu_frame_stroke_color: Color32::from_rgb(56, 56, 56),
            menu_frame_stroke_width: 0.5,
            menu_item_bg_fill: Color32::from_rgb(30, 30, 30),

            window_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            panel_bg: Color32::from_rgb(0x22, 0x22, 0x22),
            input_bg: Color32::from_rgb(0x25, 0x25, 0x25),
            hover_bg: Color32::from_rgb(0x34, 0x34, 0x34),
            active_bg: Color32::from_rgb(0x2A, 0x2A, 0x2A),
            selected_bg: Color32::from_rgb(0x2C, 0x2C, 0x2C),
            border_hover: Color32::from_rgb(0x4A, 0x4B, 0x4D),
            border_focus: Color32::from_rgb(0x5A, 0x5B, 0x5E),
            text_secondary: Color32::from_rgb(0xD4, 0xD4, 0xD8),
            text_dim: Color32::from_rgb(0x71, 0x71, 0x7A),
            accent_hover: Color32::from_rgb(0xE5, 0xE5, 0xE5),
            on_accent: Color32::from_rgb(0x1E, 0x1E, 0x1E),

            object_bg: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            object_border: Color32::from_rgb(0x37, 0x38, 0x39),
            card_bg: Color32::from_rgb(0x22, 0x22, 0x22),
            card_border: Color32::from_rgb(0x37, 0x38, 0x39),
            accent: Color32::from_rgb(255, 255, 255),
            accent_secondary: Color32::from_rgb(240, 240, 240),
            object_corner_radius: 2.0,
            object_border_width: 1.0,
            object_border_hover_width: 2.0,
            object_header_height_cells: 1.0,
            text_size: 14.0,
            text: Color32::WHITE,
            text_muted: Color32::from_rgb(0xA1, 0xA1, 0xAA),
            port_radius: 3.0,
            edge_width: 1.5,
            line_corner_radius: 6.0,

            status_ok: Color32::from_rgb(76, 175, 80),
            status_warning: Color32::from_rgb(0xFB, 0xBF, 0x24),
            status_deficit: Color32::from_rgb(0xF8, 0x71, 0x71),
            status_running: Color32::from_rgb(0x38, 0xBD, 0xF8),

            status_fill_ok: Color32::from_rgb(15, 80, 25),
            status_fill_surplus: Color32::from_rgb(90, 70, 0),
            status_fill_inprogress: Color32::from_rgb(100, 45, 0),
            status_fill_expected: Color32::from_rgb(90, 15, 15),
        }
    }

    /// Устанавливает глобальный тёмный стиль egui по референсу Stitch.
    ///
    /// Изменяет только оформление стандартных окон, виджетов, текста и полос
    /// прокрутки. Геометрия и поведение холста остаются без изменений.
    pub fn apply_egui_style(&self, ctx: &egui::Context) {
        let border = Color32::from_rgb(0x37, 0x38, 0x39);
        let widget = |bg_fill, weak_bg_fill, border_color, text_color| WidgetVisuals {
            bg_fill,
            weak_bg_fill,
            bg_stroke: Stroke::new(1.0, border_color),
            corner_radius: CornerRadius::same(4),
            fg_stroke: Stroke::new(1.0, text_color),
            expansion: 0.0,
        };

        let mut visuals = Visuals::dark();
        visuals.widgets = Widgets {
            noninteractive: widget(self.panel_bg, self.panel_bg, border, self.accent),
            inactive: widget(self.input_bg, self.input_bg, border, self.text_secondary),
            hovered: widget(self.hover_bg, self.hover_bg, self.border_hover, self.accent),
            active: widget(
                self.active_bg,
                self.active_bg,
                self.border_focus,
                self.accent,
            ),
            open: widget(
                self.selected_bg,
                self.selected_bg,
                self.border_focus,
                self.accent,
            ),
        };
        visuals.override_text_color = None;
        visuals.weak_text_color = Some(self.text_dim);
        visuals.selection.bg_fill = self.selected_bg;
        visuals.selection.stroke = Stroke::new(1.0, self.accent);
        visuals.hyperlink_color = self.accent;
        visuals.faint_bg_color = self.panel_bg;
        visuals.extreme_bg_color = self.input_bg;
        visuals.text_edit_bg_color = Some(self.input_bg);
        visuals.code_bg_color = self.input_bg;
        visuals.warn_fg_color = self.status_warning;
        visuals.error_fg_color = self.status_deficit;
        visuals.window_corner_radius = CornerRadius::same(8);
        visuals.window_shadow = Shadow::NONE;
        visuals.window_fill = self.window_bg;
        visuals.window_stroke = Stroke::new(1.0, border);
        visuals.window_highlight_topmost = false;
        visuals.menu_corner_radius = CornerRadius::same(6);
        visuals.panel_fill = self.panel_bg;
        visuals.popup_shadow = Shadow::NONE;
        visuals.text_cursor.stroke = Stroke::new(1.0, self.accent);
        visuals.interact_cursor = Some(CursorIcon::PointingHand);
        visuals.disabled_alpha = 0.45;

        let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
        style.visuals = visuals;
        // Кнопка, поле и список одной высоты: 28 px.
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.spacing.scroll = ScrollStyle {
            floating: true,
            bar_width: 8.0,
            floating_width: 4.0,
            floating_allocated_width: 0.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            dormant_handle_opacity: 0.35,
            active_background_opacity: 0.6,
            active_handle_opacity: 0.65,
            interact_background_opacity: 0.75,
            interact_handle_opacity: 1.0,
            ..ScrollStyle::thin()
        };
        style.text_styles.insert(
            TextStyle::Small,
            FontId::new(11.0, FontFamily::Name("inter_medium".into())),
        );
        style
            .text_styles
            .insert(TextStyle::Body, FontId::new(13.0, FontFamily::Proportional));
        style.text_styles.insert(
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        );
        style.text_styles.insert(
            TextStyle::Button,
            FontId::new(13.0, FontFamily::Name("inter_medium".into())),
        );
        style.text_styles.insert(
            TextStyle::Heading,
            FontId::new(14.0, FontFamily::Name("inter_semibold".into())),
        );
        ctx.set_style_of(egui::Theme::Dark, style);
        ctx.set_theme(egui::Theme::Dark);
    }

    /// Заливка фона отдела по агрегированному статусу.
    pub fn status_fill_color(&self, status: StatusCode) -> Color32 {
        match status {
            StatusCode::Ok => self.status_fill_ok,
            StatusCode::Surplus => self.status_fill_surplus,
            StatusCode::InProgress => self.status_fill_inprogress,
            StatusCode::Expected => self.status_fill_expected,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}

/// Цвет точки статуса и линии связи с учётом направления (Запрос / Результат).
pub fn status_dot_color(status: StatusCode, dir: Direction, theme: &Theme) -> Color32 {
    use polygram_core::types::Direction;
    match status {
        StatusCode::Ok => theme.status_ok,
        StatusCode::Surplus => match dir {
            Direction::Request => theme.text_muted,
            Direction::Result => theme.status_warning,
        },
        StatusCode::InProgress | StatusCode::Expected => theme.status_deficit,
    }
}

/// Метка статуса по-русски с учётом направления (всегда верхний регистр).
pub fn status_label_ru(status: StatusCode, dir: Direction) -> &'static str {
    use polygram_core::types::Direction;
    match status {
        StatusCode::Ok => match dir {
            Direction::Request => "УДОВЛЕТВОРЁН",
            Direction::Result => "ОБЕСПЕЧЕН",
        },
        StatusCode::Surplus => "В ИЗБЫТКЕ",
        StatusCode::InProgress => "В ПРОЦЕССЕ",
        StatusCode::Expected => "ОЖИДАЕТСЯ",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_matches_dark_and_stitch_tokens() {
        let default = Theme::default();
        let dark = Theme::dark();

        macro_rules! assert_same_as_dark {
            ($($field:ident),+ $(,)?) => {
                $(assert_eq!(default.$field, dark.$field, stringify!($field));)+
            };
        }
        assert_same_as_dark!(
            bg,
            grid_color,
            cell_size,
            dot_radius_world,
            shadow,
            menu_frame_rounding,
            menu_item_rounding,
            menu_frame_margin,
            menu_frame_fill,
            menu_frame_stroke_color,
            menu_frame_stroke_width,
            menu_item_bg_fill,
            window_bg,
            panel_bg,
            input_bg,
            hover_bg,
            active_bg,
            selected_bg,
            border_hover,
            border_focus,
            text_secondary,
            text_dim,
            accent_hover,
            on_accent,
            card_bg,
            card_border,
            object_bg,
            object_border,
            accent,
            accent_secondary,
            object_corner_radius,
            object_border_width,
            object_border_hover_width,
            object_header_height_cells,
            text_size,
            text,
            text_muted,
            port_radius,
            edge_width,
            line_corner_radius,
            status_ok,
            status_warning,
            status_deficit,
            status_running,
            status_fill_ok,
            status_fill_surplus,
            status_fill_inprogress,
            status_fill_expected,
        );

        let expected_tokens = [
            (dark.window_bg, (0x1E, 0x1E, 0x1E)),
            (dark.panel_bg, (0x22, 0x22, 0x22)),
            (dark.input_bg, (0x25, 0x25, 0x25)),
            (dark.hover_bg, (0x34, 0x34, 0x34)),
            (dark.active_bg, (0x2A, 0x2A, 0x2A)),
            (dark.selected_bg, (0x2C, 0x2C, 0x2C)),
            (dark.border_hover, (0x4A, 0x4B, 0x4D)),
            (dark.border_focus, (0x5A, 0x5B, 0x5E)),
            (dark.text_secondary, (0xD4, 0xD4, 0xD8)),
            (dark.text_dim, (0x71, 0x71, 0x7A)),
            (dark.accent_hover, (0xE5, 0xE5, 0xE5)),
            (dark.on_accent, (0x1E, 0x1E, 0x1E)),
        ];
        for (actual, (r, g, b)) in expected_tokens {
            assert_eq!(actual, Color32::from_rgb(r, g, b));
        }
    }

    #[test]
    fn global_style_applies_stitch_visuals_and_inter_text_styles() {
        let ctx = egui::Context::default();
        let theme = Theme::dark();
        theme.apply_egui_style(&ctx);

        let style = ctx.global_style();
        {
            let visuals = &style.visuals;
            assert_eq!(visuals.window_fill, theme.window_bg);
            assert_eq!(visuals.panel_fill, theme.panel_bg);
            assert_eq!(visuals.text_edit_bg_color(), theme.input_bg);
            assert_eq!(visuals.widgets.inactive.weak_bg_fill, theme.input_bg);
            assert_eq!(
                visuals.widgets.inactive.fg_stroke.color,
                theme.text_secondary
            );
            assert_eq!(visuals.widgets.hovered.weak_bg_fill, theme.hover_bg);
            assert_eq!(visuals.widgets.hovered.bg_stroke.color, theme.border_hover);
            assert_eq!(visuals.widgets.active.weak_bg_fill, theme.active_bg);
            assert_eq!(visuals.widgets.active.bg_stroke.color, theme.border_focus);
            assert_eq!(visuals.widgets.open.weak_bg_fill, theme.selected_bg);
            assert_eq!(visuals.selection.bg_fill, theme.selected_bg);
            assert_eq!(visuals.weak_text_color(), theme.text_dim);
            assert_eq!(visuals.warn_fg_color, theme.status_warning);
            assert_eq!(visuals.error_fg_color, theme.status_deficit);
            assert_eq!(
                visuals.widgets.inactive.corner_radius,
                CornerRadius::same(4)
            );
            assert_eq!(visuals.window_corner_radius, CornerRadius::same(8));
            assert_eq!(visuals.menu_corner_radius, CornerRadius::same(6));
            assert_eq!(visuals.window_shadow, Shadow::NONE);
            assert_eq!(visuals.popup_shadow, Shadow::NONE);
            assert_eq!(visuals.disabled_alpha, 0.45);
            assert!(style.spacing.scroll.floating);
            assert!(style.spacing.scroll.foreground_color);
            assert_eq!(style.spacing.scroll.bar_width, 8.0);

            assert_eq!(
                TextStyle::Body.resolve(&style),
                FontId::new(13.0, FontFamily::Proportional)
            );
            assert_eq!(
                TextStyle::Button.resolve(&style),
                FontId::new(13.0, FontFamily::Name("inter_medium".into()))
            );
            assert_eq!(
                TextStyle::Heading.resolve(&style),
                FontId::new(14.0, FontFamily::Name("inter_semibold".into()))
            );
        }
    }
}
