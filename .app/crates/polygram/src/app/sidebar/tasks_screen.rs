//! Экран «Задачи»: все задачи карты по шагам, вместе с работой, которая идёт сама.

use chrono::Local;
use egui::{RichText, ScrollArea, Ui};

use super::{
    catalog::TargetKind,
    meeting::main_button,
    model::{TASKS_ID, USER_ROOT_ID},
    state::SidebarState,
    style,
    today::{page, press, render_items, section, waiting, working},
    todo::{render_column, text_field, Leave, Stage},
};
use crate::app::PolygramApp;

fn recipient(ui: &mut Ui, state: &mut SidebarState) {
    let catalog = state.catalog.clone();
    let now = state.task_owner.as_deref().and_then(|id| catalog.get(id));
    let name = now.map_or_else(|| "Мне".to_owned(), |target| if target.id == USER_ROOT_ID { "Мне".to_owned() } else { target.name.clone() });
    let button = egui::containers::menu::MenuButton::new(format!("Кому: {name}"))
        .config(egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside));
    button.ui(ui, |ui| {
        ui.set_min_width(260.0);
        ui.add(egui::TextEdit::singleline(&mut state.task_owner_query).hint_text("Название или ID").desired_width(f32::INFINITY));
        ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for kind in [TargetKind::Person, TargetKind::Department, TargetKind::Process] {
                for target in catalog.find(&state.task_owner_query, kind).into_iter().take(60) {
                    if ui.selectable_label(state.task_owner.as_ref() == Some(&target.id), target.label()).clicked() {
                        state.task_owner = Some(target.id.clone());
                        state.task_owner_query.clear();
                        ui.close();
                    }
                }
            }
        });
    });
}

fn new_task(ui: &mut Ui, state: &mut SidebarState) {
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 330.0).clamp(120.0, 640.0);
        let field = text_field(ui, &mut state.task_input, "Новая задача", width, 10);
        recipient(ui, state);
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let ready = !state.task_input.trim().is_empty();
        if (main_button(ui, "Добавить", ready) || entered) && ready {
            let owner = state.task_owner.clone().filter(|id| state.catalog.get(id).is_some()).unwrap_or_else(|| USER_ROOT_ID.to_owned());
            let title = std::mem::take(&mut state.task_input);
            state.record_todo(&owner, title.trim(), "", false, None);
            field.request_focus();
        }
    });
}

/// Рисует экран вместо карты. `false` — открыто что-то другое.
pub fn show(app: &mut PolygramApp, ui: &mut Ui) -> bool {
    if !app.sidebar.shows(TASKS_ID) {
        return false;
    }
    let mut pressed = None;
    let mut leave = None;
    page(app, ui, "Задачи", "Все задачи карты: Ваши, Поли, отделов и процессов.", |app, ui| {
        new_task(ui, &mut app.sidebar);
        ui.add_space(14.0);
        let now = Local::now().naive_local();
        let (waits, works) = (waiting(app), working(app, now));
        let titles = [format!("Ждут Вас: {}", waits.len()), format!("В работе: {}", works.len())];
        let state = &mut app.sidebar;
        let mut lists = [Some((waits, "Всё разобрано.")), Some((works, "Сейчас никто не работает."))];
        ScrollArea::vertical().id_salt("tasks_scroll").auto_shrink([false, false]).show(ui, |ui| {
            let columns = match ui.available_width() {
                width if width >= 1100.0 => 4,
                width if width >= 640.0 => 2,
                _ => 1,
            };
            ui.columns(columns, |columns| {
                let count = columns.len();
                for index in 0..4 {
                    let ui = &mut columns[index % count];
                    ui.push_id(index, |ui| {
                        if let Some((items, empty)) = lists.get_mut(index).and_then(Option::take) {
                            section(ui, &titles[index], |ui| render_items(ui, items, empty, &mut pressed));
                            return;
                        }
                        let stage = if index == 2 { Stage::Next } else { Stage::Done };
                        section(ui, &format!("{}: {}", stage.title(), state.stage_count(stage)), |ui| {
                            leave = leave.take().or(render_column(ui, state, stage));
                            let frozen = state.stage_count(Stage::Frozen);
                            if index == 2 && frozen > 0 {
                                ui.add_space(8.0);
                                let text = format!("Заморожено: {frozen}. {}", if state.frozen_open { "Скрыть" } else { "Показать" });
                                let text = RichText::new(text).font(style::semibold(12.5)).color(style::TEXT_MUTED);
                                if ui.add(egui::Button::new(text).frame(false)).clicked() {
                                    state.frozen_open = !state.frozen_open;
                                }
                                if state.frozen_open {
                                    leave = leave.take().or(render_column(ui, state, Stage::Frozen));
                                }
                            }
                        });
                    });
                }
            });
        });
    });
    // Минуты работы меняются сами.
    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
    match leave {
        Some(Leave::Note(id)) => app.open_note(&id),
        Some(Leave::Chat(link)) => app.open_session(&link),
        None => {}
    }
    if let Some(pressed) = pressed {
        press(app, pressed);
    }
    true
}
