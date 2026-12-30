//! «Карта не открылась»: человек сам выбирает копию, до этого Polygram ничего не записывает.

use std::path::{Path, PathBuf};

use chrono::{Local, NaiveDateTime};
use egui_lucide::Lucide;
use polygram_core::NodeKind;

use crate::app::{backups::BackupKind, design, persistence, sidebar::day, PolygramApp};

/// Столько последних копий проверяется: чтение всех двухсот задержало бы экран.
const SHOWN: usize = 12;

struct Copy {
    path: PathBuf,
    time: NaiveDateTime,
    details: String,
}

pub(crate) struct LostMap {
    error: String,
    copies: Vec<Copy>,
    chosen: usize,
    message: String,
    /// Пустую карту просят второй раз: случайного нажатия мало.
    sure: bool,
}

impl PolygramApp {
    /// Останавливает запись и собирает копии, которые точно открываются.
    pub(super) fn lose_map(&mut self, error: String) {
        persistence::freeze(self);
        let previous = persistence::previous_copy(self);
        let time = std::fs::metadata(&previous)
            .and_then(|data| data.modified())
            .ok();
        let previous = time.map(|time| {
            (
                previous,
                chrono::DateTime::<Local>::from(time).naive_local(),
                "Перед последним сохранением",
            )
        });
        let list = self
            .persistence
            .backups
            .list()
            .into_iter()
            .map(|entry| (entry.path, entry.created, entry.kind.label()));
        let mut copies: Vec<Copy> = previous
            .into_iter()
            .chain(list)
            .filter_map(|(path, time, label)| {
                let count = persistence::processes_in(&path)?;
                Some(Copy {
                    path,
                    time,
                    details: format!("{label} · процессов: {count}"),
                })
            })
            .take(SHOWN)
            .collect();
        copies.sort_by(|one, other| other.time.cmp(&one.time));
        self.lost_map = Some(LostMap {
            error,
            copies,
            chosen: 0,
            message: String::new(),
            sure: false,
        });
    }

    fn open_copy(&mut self, ctx: &egui::Context, path: &Path) {
        if let Err(error) = self.restore_backup(ctx, path) {
            self.say_lost(error);
        }
    }

    fn say_lost(&mut self, message: String) {
        if let Some(lost) = &mut self.lost_map {
            lost.message = message;
        }
    }

    /// Повреждённый файл остаётся среди копий, поэтому и этот шаг обратим.
    fn start_empty(&mut self) {
        let path = persistence::map_file(self);
        match self.persistence.backups.capture(&path, BackupKind::BeforeRestore) {
            Ok(_) => {
                persistence::unfreeze(self);
                self.lost_map = None;
                persistence::save_now(self);
            }
            Err(error) => self.say_lost(format!("Повреждённый файл не удалось сохранить отдельно, поэтому пустая карта не создана: {error}")),
        }
    }

    /// Экран вместо карты. `true` — он показан, и больше ничего в кадре не работает.
    pub(super) fn render_lost_map(&mut self, ui: &mut egui::Ui) -> bool {
        if self.lost_map.is_none() {
            return false;
        }
        let theme = self.canvas.theme;
        // Пустая карта разошлась бы на остальные компьютеры вместо настоящей.
        let alone = !self.claude.shares_map();
        let (mut open, mut other, mut folder, mut empty) = (None, false, false, false);
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(lost) = &mut self.lost_map else { return };
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                let side = ((ui.available_width() - 620.0) / 2.0).max(16.0);
                ui.add_space(64.0);
                let column = egui::Rect::from_min_size(ui.cursor().min + egui::vec2(side, 0.0), egui::vec2(620.0, f32::INFINITY));
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    design::window_title(ui, &theme, "Карта не открылась");
                    ui.add_space(8.0);
                    let text = "Файл карты повреждён. Он сохранён отдельно, ничего не удалено. Пока Вы не выберете копию, Polygram ничего не записывает.";
                    design::label(ui, &theme, text);
                    design::muted(ui, &theme, format!("Для поддержки: {}", lost.error));
                    ui.add_space(24.0);
                    if lost.copies.is_empty() {
                        design::label(ui, &theme, "Исправных копий на этом компьютере нет. Копию карты можно выбрать файлом.");
                    }
                    for (index, copy) in lost.copies.iter().enumerate() {
                        if copy_card(ui, &theme, copy, lost.chosen == index) {
                            lost.chosen = index;
                        }
                        ui.add_space(8.0);
                    }
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        if !lost.copies.is_empty() && crate::app::controls::main(ui, "Открыть эту копию").clicked() {
                            open = lost.copies.get(lost.chosen).map(|copy| copy.path.clone());
                        }
                        other = crate::app::controls::plain(ui, "Выбрать другой файл").clicked();
                        folder = crate::app::controls::plain(ui, "Открыть папку копий").clicked();
                        if alone {
                            let label = if lost.sure { "Да, начать с пустой карты" } else { "Начать с пустой карты" };
                            if crate::app::controls::plain(ui, label).clicked() {
                                empty = lost.sure;
                                lost.sure = true;
                            }
                        }
                    });
                    if !lost.message.is_empty() {
                        ui.add_space(12.0);
                        design::label(ui, &theme, lost.message.clone());
                    }
                });
            });
        });
        if other {
            open = rfd::FileDialog::new()
                .add_filter("Карта Polygram", &["json"])
                .pick_file();
        }
        if let Some(path) = open {
            self.open_copy(ui.ctx(), &path);
        }
        if folder {
            let _ = std::process::Command::new("explorer")
                .arg(self.persistence.backups.dir())
                .spawn();
        }
        if empty {
            self.start_empty();
        }
        true
    }
}

/// Копия карточкой: выбирается нажатием в любом месте.
fn copy_card(ui: &mut egui::Ui, theme: &polygram_canvas::Theme, copy: &Copy, chosen: bool) -> bool {
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), egui::Sense::click());
    let title = format!(
        "{}, {}",
        day::day_line(copy.time.date(), Local::now().date_naive()),
        copy.time.format("%H:%M")
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, &title)
    });
    let border = if chosen {
        egui::Stroke::new(1.5, theme.text)
    } else {
        egui::Stroke::new(1.0, theme.card_border)
    };
    let fill = if response.hovered() || chosen {
        theme.hover_bg
    } else {
        theme.input_bg
    };
    ui.painter()
        .rect(rect, 8.0, fill, border, egui::StrokeKind::Inside);
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 26.0, rect.center().y),
        egui::Vec2::splat(18.0),
    );
    design::paint_icon(ui, icon, Lucide::Archive, theme.text_muted);
    let mut texts = ui.new_child(
        egui::UiBuilder::new().max_rect(
            rect.with_min_x(rect.left() + 52.0)
                .shrink2(egui::vec2(0.0, 10.0)),
        ),
    );
    texts.spacing_mut().item_spacing.y = 4.0;
    design::label(&mut texts, theme, title);
    design::muted(&mut texts, theme, copy.details.clone());
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

/// Сколько Процессов в копии; `None` — она не открывается.
pub(super) fn processes(commands: Vec<polygram_core::Command>) -> Option<usize> {
    let (engine, _) = polygram_core::Engine::from_command_journal_migrating(commands).ok()?;
    Some(
        engine
            .geometry()
            .objects
            .iter()
            .filter(|object| object.kind == NodeKind::Process)
            .count(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{test_app, viewport_input};

    #[test]
    fn a_damaged_map_waits_for_a_choice_and_writes_nothing() {
        let (mut app, directory) = test_app("lost_map");
        app.apply_cmd(polygram_core::Command::AddObject {
            id: Some("001".to_owned()),
            name: "Рубка".to_owned(),
            kind: NodeKind::Process,
            author: None,
            at: None,
            parent: None,
            icon: None,
            description: None,
            direction: None,
        });
        persistence::backup_now(&mut app, BackupKind::Manual).unwrap();
        let path = persistence::map_file(&app);
        std::fs::write(&path, "{ обрыв").unwrap();
        let error = persistence::read_snapshot(&path).unwrap_err();
        app.lose_map(error);
        persistence::save_now(&mut app);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "{ обрыв",
            "до выбора ничего не записано"
        );

        let context = egui::Context::default();
        let mut text = String::new();
        for _ in 0..2 {
            let mut input = viewport_input(false, false, [0.0, 0.0], [1200.0, 800.0]);
            input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            ));
            let mut output = context.run_ui(input, |ui| {
                assert!(app.render_lost_map(ui));
            });
            output.textures_delta.clear();
            text = output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Text(text) => Some(text.galley.text().to_owned() + "\n"),
                    _ => None,
                })
                .collect();
        }
        for expected in [
            "Карта не открылась",
            "процессов: 1",
            "Открыть эту копию",
            "Начать с пустой карты",
        ] {
            assert!(text.contains(expected), "нет «{expected}»: {text}");
        }
        let copy = app.lost_map.as_ref().unwrap().copies[0].path.clone();
        app.restore_backup_with(&context, &copy, || Ok(())).unwrap();
        assert_eq!(persistence::processes_in(&path), Some(1));
        let damaged = app
            .persistence
            .backups
            .list()
            .into_iter()
            .any(|entry| std::fs::read_to_string(entry.path).unwrap() == "{ обрыв");
        assert!(damaged, "повреждённый файл сохранён отдельно");
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
