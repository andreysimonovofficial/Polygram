//! Раздел настроек «История»: поиск, возврат изменения и выгрузка в таблицу.

use egui::Ui;

use super::Entry;
use crate::app::{design, PolygramApp};

const SHOWN: usize = 300;

pub(crate) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::label(
        ui,
        &theme,
        "Кто, что и когда изменил. Изменение карты можно вернуть.",
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        let search = crate::app::controls::field(&mut app.history.search)
            .hint_text("Найти человека, агента или процесс");
        ui.add(search.desired_width((ui.available_width() - 160.0).max(120.0)));
        if crate::app::controls::plain(ui, "Сохранить в таблицу").clicked() {
            app.history.message = save_table(app);
        }
    });
    if !app.history.message.is_empty() {
        design::muted(ui, &theme, app.history.message.clone());
    }
    ui.add_space(8.0);
    let name = |id: &str| {
        app.canvas
            .objects
            .iter()
            .find(|object| object.id == id)
            .map(|object| object.name.clone())
            .unwrap_or_default()
    };
    let query = app.history.search.trim().to_lowercase();
    let fits = |entry: &&Entry| {
        query.is_empty()
            || [&entry.who, &entry.what, &entry.basis, &name(&entry.object)]
                .iter()
                .any(|text| text.to_lowercase().contains(&query))
    };
    let mut chosen = None;
    let mut found = false;
    for entry in app.history.entries.iter().rev().filter(fits).take(SHOWN) {
        found = true;
        ui.horizontal(|ui| {
            let can = !entry.undo.is_empty() && !entry.returned;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if can && crate::app::controls::plain(ui, "Вернуть").clicked() {
                    chosen = Some(entry.id.clone());
                }
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    design::label(ui, &theme, entry.what.clone());
                    let object = name(&entry.object);
                    let details = [
                        entry.time(),
                        entry.who.clone(),
                        object,
                        entry.basis.clone(),
                        if entry.returned {
                            "возвращено".to_owned()
                        } else {
                            String::new()
                        },
                    ];
                    design::muted(
                        ui,
                        &theme,
                        details
                            .iter()
                            .filter(|part| !part.is_empty())
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(" · "),
                    );
                });
            });
        });
        ui.separator();
    }
    if !found {
        design::muted(
            ui,
            &theme,
            if query.is_empty() {
                "Изменений пока нет."
            } else {
                "Ничего не найдено."
            },
        );
    }
    if let Some(id) = chosen {
        app.history.message = app
            .return_change(&id)
            .err()
            .unwrap_or_else(|| "Возвращено.".to_owned());
    }
}

fn save_table(app: &PolygramApp) -> String {
    let Some(path) = rfd::FileDialog::new()
        .set_file_name("История Polygram.csv")
        .add_filter("Таблица", &["csv"])
        .save_file()
    else {
        return String::new();
    };
    match std::fs::write(&path, table(app)) {
        Ok(()) => format!("Сохранено: {}", path.display()),
        Err(error) => format!("Не сохранено: {error}"),
    }
}

/// Вся история из файла, а не только последние дни.
fn table(app: &PolygramApp) -> String {
    let text = std::fs::read_to_string(app.history_file()).unwrap_or_default();
    // Excel узнаёт кодировку по метке, а запятую внутри числа не путает с точкой с запятой.
    let mut table = "\u{feff}Время;Кто;Что;Где;Основание;Компьютер\r\n".to_owned();
    for entry in text
        .lines()
        .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
    {
        let object = app
            .canvas
            .objects
            .iter()
            .find(|object| object.id == entry.object)
            .map_or_else(|| entry.object.clone(), |object| object.name.clone());
        let cells = [
            entry.time(),
            entry.who,
            entry.what,
            object,
            entry.basis,
            entry.device,
        ];
        table.push_str(&cells.map(|cell| cell_of(&cell)).join(";"));
        table.push_str("\r\n");
    }
    table
}

/// Ячейка, которая начинается как формула, в Excel осталась бы командой.
fn cell_of(text: &str) -> String {
    let guard = if text.starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{guard}{}\"", text.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cell_never_becomes_a_formula() {
        assert_eq!(super::cell_of("=СУММ(A1)"), "\"'=СУММ(A1)\"");
        assert_eq!(super::cell_of("a \"b\"; c"), "\"a \"\"b\"\"; c\"");
    }
}
