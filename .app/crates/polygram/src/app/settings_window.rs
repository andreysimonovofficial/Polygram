//! Окно «Настройки»: разделы слева, содержимое выбранного раздела справа.
//!
//! Здесь только оболочка и короткие разделы. Содержимое остальных рисуют их модули.

use egui::{Align, Color32, CornerRadius, Layout, Rect, Sense, Stroke, Ui, UiBuilder, Vec2};
use egui_lucide::Lucide;
use polygram_canvas::Theme;

use super::{
    accounts, autostart, backups_window, claude, design, history, keys, map_settings, mcp, sidebar,
    sources, spending, updates, PolygramApp,
};
use crate::app::guide;

const SIZE: Vec2 = Vec2::new(832.0, 624.0);
const SCREEN_MARGIN: f32 = 24.0;
const NAVIGATION_WIDTH: f32 = 208.0;

/// Раздел настроек.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Section {
    Accounts,
    Connections,
    Keys,
    Devices,
    Agents,
    Poly,
    Map,
    History,
    Backups,
    Program,
}

impl Section {
    const ALL: [Self; 10] = [
        Self::Accounts,
        Self::Connections,
        Self::Keys,
        Self::Devices,
        Self::Agents,
        Self::Poly,
        Self::Map,
        Self::History,
        Self::Backups,
        Self::Program,
    ];

    /// Пустые «Подключения» и «Ключи» не отвлекают нового человека.
    fn visible(self, app: &PolygramApp, current: Self) -> bool {
        self == current
            || match self {
                Self::Connections => !app.sources.registry().sources().is_empty(),
                Self::Keys => app.has_keys(),
                _ => true,
            }
    }

    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Accounts => "Аккаунты",
            Self::Connections => "Подключения",
            Self::Keys => "Ключи",
            Self::Devices => "Устройства",
            Self::Agents => "Агенты",
            Self::Poly => "Поли",
            Self::Map => "Карта",
            Self::History => "История",
            Self::Backups => "Резервные копии",
            Self::Program => "Программа",
        }
    }

    fn icon(self) -> Lucide {
        match self {
            Self::Accounts => Lucide::CircleUser,
            Self::Connections => Lucide::Database,
            Self::Keys => Lucide::KeyRound,
            Self::Devices => Lucide::MonitorSmartphone,
            Self::Agents => Lucide::Bot,
            Self::Poly => Lucide::AudioLines,
            Self::Map => Lucide::Palette,
            Self::History => Lucide::ClockArrowLeft,
            Self::Backups => Lucide::ArchiveRestore,
            Self::Program => Lucide::Info,
        }
    }
}

#[derive(Default)]
pub(crate) struct SettingsWindow {
    /// Открытый раздел; `None` — окно закрыто.
    section: Option<Section>,
    /// Раздел, на котором окно закрыли: с него оно откроется снова.
    last: Option<Section>,
    /// Открывается ли Polygram вместе с Windows; `None` — запуск из репозитория.
    autostart: Option<bool>,
    notice: String,
}

impl SettingsWindow {
    pub(crate) fn shows(&self, section: Section) -> bool {
        self.section == Some(section)
    }

    pub(crate) fn is_open(&self) -> bool {
        self.section.is_some()
    }
}

impl PolygramApp {
    /// Открывает окно настроек там, где его закрыли в прошлый раз.
    pub(crate) fn open_last_settings(&mut self) {
        self.open_settings(self.settings_window.last.unwrap_or(Section::Accounts));
    }

    /// Открывает раздел настроек со свежими сведениями.
    pub(crate) fn open_settings(&mut self, section: Section) {
        self.settings_window.section = Some(section);
        self.settings_window.last = Some(section);
        self.settings_window.notice.clear();
        match section {
            Section::Devices => self.claude.refresh_devices(),
            Section::Accounts => {
                self.accounts.show();
                self.claude.refresh_login();
                self.claude.refresh_devices();
            }
            Section::Connections => self.sources.ui = sources::SourcesUiState::default(),
            Section::Keys => self.refresh_keys(),
            Section::Backups => self.refresh_backups(),
            Section::Program => {
                self.settings_window.autostart = autostart::available().then(autostart::enabled);
            }
            Section::History => self.history.message.clear(),
            Section::Agents | Section::Poly | Section::Map => {}
        }
    }

    pub(crate) fn close_settings(&mut self) {
        self.settings_window.section = None;
        self.claude.forget_typed_secrets();
        self.voice.forget_typed_keys();
        self.keys = keys::Keys::default();
        self.sources.ui = sources::SourcesUiState::default();
        self.voice.stop_choosing_hotkey();
    }
}

pub(super) fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(section) = app.settings_window.section else {
        return;
    };
    let theme = app.canvas.theme;
    let size = SIZE
        .min(ctx.viewport_rect().size() - Vec2::splat(2.0 * SCREEN_MARGIN))
        .max(Vec2::splat(1.0));
    // Карта не затемняется, пока выбирают её вид: иначе цвет фона не увидеть.
    let backdrop = if section == Section::Map {
        Color32::TRANSPARENT
    } else {
        Color32::from_black_alpha(polygram_canvas::modal::MODAL_OVERLAY_ALPHA)
    };
    // Щелчок мимо открытого списка закрывает список, а не всё окно.
    let popup_open = egui::Popup::is_any_open(ctx);
    let (mut chosen, mut close) = (None, false);
    let modal = egui::Modal::new(egui::Id::new("settings_window"))
        .backdrop_color(backdrop)
        .frame(design::window_frame(&theme))
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            guide::mark(ui, "window", rect);
            let (left, right) = rect.split_left_right_at_x(rect.left() + NAVIGATION_WIDTH);
            ui.painter().vline(
                left.right(),
                rect.y_range(),
                Stroke::new(1.0, theme.card_border),
            );
            ui.scope_builder(UiBuilder::new().max_rect(left.shrink(12.0)), |ui| {
                chosen = navigation(ui, &theme, app, section);
            });
            ui.scope_builder(
                UiBuilder::new().max_rect(right.shrink2(Vec2::new(24.0, 16.0))),
                |ui| {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 32.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            design::window_title(ui, &theme, section.title());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let button = crate::app::controls::icon(ui, Lucide::X, "Закрыть");
                                guide::mark_response(ui, "close", &button);
                                close = button.clicked();
                            });
                        },
                    );
                    ui.add_space(12.0);
                    // Список ключей прокручивается сам: он рисует только видимые строки.
                    egui::ScrollArea::new([false, section != Section::Keys || app.keys.has_page()])
                        .id_salt(("settings_section", section as u8))
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            // Место справа, чтобы полоса прокрутки не ложилась на поля.
                            ui.set_max_width(ui.available_width() - 12.0);
                            contents(app, ui, section);
                        });
                },
            );
        });
    if modal.is_top_modal && !popup_open {
        close |= modal.backdrop_response.clicked()
            || ctx.input(|input| input.key_pressed(egui::Key::Escape));
    }
    if let Some(section) = chosen {
        app.open_settings(section);
    }
    if close {
        app.close_settings();
    }
}

fn navigation(ui: &mut Ui, theme: &Theme, app: &PolygramApp, current: Section) -> Option<Section> {
    let mut chosen = None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space(8.0);
        design::section_title(ui, theme, "Настройки");
    });
    ui.add_space(8.0);
    ui.spacing_mut().item_spacing.y = 4.0;
    for section in Section::ALL
        .into_iter()
        .filter(|section| section.visible(app, current))
    {
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::click());
        guide::mark(ui, &format!("section:{}", section.title()), rect);
        let selected = section == current;
        if selected || response.hovered() {
            let fill = if selected {
                theme.selected_bg
            } else {
                theme.hover_bg
            };
            ui.painter().rect_filled(rect, CornerRadius::same(4), fill);
        }
        let color = if selected {
            theme.accent
        } else {
            theme.text_secondary
        };
        let icon = Rect::from_center_size(
            egui::pos2(rect.left() + 18.0, rect.center().y),
            Vec2::splat(16.0),
        );
        design::paint_icon(ui, icon, section.icon(), color);
        ui.painter().text(
            egui::pos2(rect.left() + 36.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            section.title(),
            egui::FontId::proportional(14.0),
            color,
        );
        if response.clicked() && !selected {
            chosen = Some(section);
        }
    }
    chosen
}

fn contents(app: &mut PolygramApp, ui: &mut Ui, section: Section) {
    let theme = app.canvas.theme;
    match section {
        Section::Accounts => accounts::render(app, ui),
        Section::Connections => sources::window::section(app, ui),
        Section::Keys => keys::render(app, ui),
        Section::Devices => {
            let top = ui.next_widget_position();
            claude::render_devices(app, ui);
            let bottom = ui.next_widget_position().y;
            guide::mark(
                ui,
                "devices",
                Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), bottom)),
            );
        }
        Section::Agents => {
            spending::render(app, ui);
            ui.add_space(24.0);
            mcp::agent::render(ui, &mut app.agent_access, &theme);
        }
        Section::Poly => sidebar::render_poly_settings(ui, app),
        Section::Map => map_settings::render(app, ui),
        Section::History => history::window::render(app, ui),
        Section::Backups => backups_window::render(app, ui),
        Section::Program => render_program(app, ui),
    }
}

fn render_program(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    updates::window::render(app, ui);
    if let Some(mut enabled) = app.settings_window.autostart {
        ui.add_space(8.0);
        let choice = crate::app::controls::checkbox(ui, &mut enabled, "Открывать вместе с Windows");
        guide::mark_response(ui, "setting:autostart", &choice);
        if choice.changed() {
            app.settings_window.notice = autostart::set(enabled).err().unwrap_or_default();
            app.settings_window.autostart = Some(autostart::enabled());
            app.forget_autostart();
        }
        design::muted(
            ui,
            &theme,
            "После перезагрузки компьютер сам выйдет на связь с Вашими устройствами.",
        );
    }
    if !app.settings_window.notice.is_empty() {
        design::label(ui, &theme, &app.settings_window.notice);
    }
    ui.add_space(24.0);
    design::section_title(ui, &theme, "Журнал");
    design::muted(
        ui,
        &theme,
        "Что происходило в Polygram. Пригодится, если что-то пошло не так.",
    );
    ui.add_space(8.0);
    if crate::app::controls::plain(ui, "Открыть журнал").clicked() {
        app.close_settings();
        app.open_log_panel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app, viewport_input};

    fn frame(
        app: &mut PolygramApp,
        context: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Pos2)> {
        let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
        input.events = events;
        let output = run_ui(context, input, |ctx| render(app, ctx));
        let texts = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some((
                    text.galley.text().to_owned(),
                    text.pos + text.galley.size() * 0.5,
                )),
                _ => None,
            });
        texts.collect()
    }

    fn click(position: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(position),
            egui::Event::PointerButton {
                pos: position,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn every_section_opens_by_click_and_the_window_returns_to_the_last_one() {
        let (mut app, directory) = test_app("settings_window");
        app.voice.key_for_tests();
        app.sources
            .registry_mut()
            .add_source(sources::model::SourceConfig::new());
        app.open_last_settings();
        let context = egui::Context::default();
        for section in Section::ALL.into_iter().rev() {
            let mut texts = Vec::new();
            for _ in 0..3 {
                texts = frame(&mut app, &context, Vec::new());
            }
            // Название раздела слева; у открытого есть ещё и заголовок справа.
            let position = texts
                .iter()
                .find(|(text, _)| text == section.title())
                .expect("section is listed")
                .1;
            frame(&mut app, &context, click(position, true));
            frame(&mut app, &context, click(position, false));
            assert_eq!(app.settings_window.section, Some(section));
            let texts = frame(&mut app, &context, Vec::new());
            assert_eq!(
                texts
                    .iter()
                    .filter(|(text, _)| text == section.title())
                    .count(),
                2
            );
        }
        app.open_settings(Section::Map);
        app.close_settings();
        assert!(!app.settings_window.is_open());
        app.open_last_settings();
        assert_eq!(app.settings_window.section, Some(Section::Map));
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove settings directory");
    }

    #[test]
    fn escape_and_click_outside_close_the_window() {
        let (mut app, directory) = test_app("settings_window_close");
        let context = egui::Context::default();
        let escape = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let outside = egui::pos2(10.0, 10.0);
        for events in [
            vec![vec![escape]],
            vec![click(outside, true), click(outside, false)],
        ] {
            app.open_settings(Section::Map);
            for _ in 0..3 {
                frame(&mut app, &context, Vec::new());
            }
            assert!(app.settings_window.is_open());
            for events in events {
                frame(&mut app, &context, events);
            }
            assert!(!app.settings_window.is_open());
        }
        drop(app);
        std::fs::remove_dir_all(directory).expect("remove settings directory");
    }
}
