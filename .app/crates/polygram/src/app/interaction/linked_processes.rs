//! Список Процессов, связанных линиями с нажатым показателем.

use polygram_canvas::default_icon_for;
use polygram_core::{runtime::Published, Direction, Geometry, NodeKind, ObjectGeom};

use crate::app::{design, PolygramApp};

/// Промежуток между строкой показателя и списком.
const GAP: f32 = 4.0;

#[derive(Clone, Debug, PartialEq, Eq)]
struct LinkedProcess {
    id: String,
    name: String,
    icon: String,
}

/// Открытый список: строка показателя на экране и связанные Процессы.
pub struct LinkedProcesses {
    anchor: egui::Rect,
    processes: Vec<LinkedProcess>,
    just_opened: bool,
}

fn entries(object: &ObjectGeom, direction: Direction) -> &[polygram_core::EntryGeom] {
    match direction {
        Direction::Request => &object.requests,
        Direction::Result => &object.results,
    }
}

/// Процессы на другом конце линий показателя: каждый один раз, без своего Процесса.
fn linked(
    geometry: &Geometry,
    object_id: &str,
    direction: Direction,
    entry_id: &str,
) -> Vec<LinkedProcess> {
    let entry = geometry
        .objects
        .iter()
        .find(|object| object.id == object_id)
        .and_then(|object| {
            entries(object, direction)
                .iter()
                .find(|entry| entry.name == entry_id)
        });
    let Some(entry) = entry else {
        return Vec::new();
    };
    let owns = |object: &ObjectGeom, ix: u32| {
        object
            .requests
            .iter()
            .chain(&object.results)
            .any(|entry| entry.ix == ix)
    };
    let mut processes: Vec<LinkedProcess> = Vec::new();
    for edge in &geometry.edges {
        let other = match entry.ix {
            ix if ix == edge.from => edge.to,
            ix if ix == edge.to => edge.from,
            _ => continue,
        };
        let process = geometry.objects.iter().find(|object| {
            object.kind == NodeKind::Process && owns(object, other) && !owns(object, entry.ix)
        });
        if let Some(process) = process {
            if !processes.iter().any(|known| known.id == process.id) {
                processes.push(LinkedProcess {
                    id: process.id.clone(),
                    name: process.name.clone(),
                    icon: process.icon.clone(),
                });
            }
        }
    }
    processes
}

/// Открыть список у нажатого показателя. Без связей список не появляется.
pub fn open(
    app: &mut PolygramApp,
    published: &Published,
    object_id: &str,
    direction: Direction,
    entry_id: &str,
    anchor: egui::Rect,
) {
    let processes = linked(&published.geometry, object_id, direction, entry_id);
    app.menu.linked = (!processes.is_empty()).then_some(LinkedProcesses {
        anchor,
        processes,
        just_opened: true,
    });
}

/// Показать список; выбранный Процесс выделяется и попадает в центр камеры.
pub fn render(app: &mut PolygramApp, ctx: &egui::Context) {
    let Some(list) = app.menu.linked.take() else {
        return;
    };
    let theme = app.canvas.theme;
    let style = ctx.style_of(egui::Theme::Dark);
    let font_id = egui::TextStyle::Button.resolve(&style);
    let padding = crate::app::design::MENU_PADDING;
    let text_width = ctx.fonts_mut(|fonts| {
        list.processes
            .iter()
            .map(|process| {
                fonts
                    .layout_no_wrap(process.name.clone(), font_id.clone(), egui::Color32::WHITE)
                    .size()
                    .x
            })
            .fold(0.0, f32::max)
    });
    let width = 16.0 + 8.0 + text_width + 2.0 * padding.x;
    let item_height = (font_id.size + 2.0 * padding.y) * 1.5;
    let screen = ctx.viewport_rect();
    let margin = theme.menu_frame_margin;
    let full_width = width + margin.left as f32 + margin.right as f32;
    // Список закрывает не больше половины экрана, остальное прокручивается.
    let list_height = (item_height * list.processes.len() as f32).min(screen.height() / 2.0);
    let full_height = list_height + margin.top as f32 + margin.bottom as f32;
    // Строка показателя остаётся видимой: по ней ещё можно нажать дважды.
    let below = list.anchor.bottom() + GAP;
    let top = if below + full_height <= screen.bottom() {
        below
    } else {
        (list.anchor.top() - GAP - full_height).max(screen.top())
    };
    let left = list.anchor.left().clamp(
        screen.left(),
        (screen.right() - full_width).max(screen.left()),
    );

    let mut chosen = None;
    let window = egui::Window::new("linked_processes")
        .id(egui::Id::new("linked_processes"))
        .title_bar(false)
        .fixed_pos(egui::pos2(left, top))
        .movable(false)
        .resizable(false)
        .collapsible(false)
        .frame(
            egui::Frame::new()
                .fill(theme.menu_frame_fill)
                .stroke(egui::Stroke::new(
                    theme.menu_frame_stroke_width,
                    theme.menu_frame_stroke_color,
                ))
                .corner_radius(theme.menu_frame_rounding)
                .inner_margin(theme.menu_frame_margin)
                .shadow(theme.shadow),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .show(ui, |ui| {
                    for process in &list.processes {
                        let icon = default_icon_for(NodeKind::Process, &process.icon);
                        // Одинаковые названия не должны делить один пункт.
                        ui.push_id(&process.id, |ui| {
                            let name = &process.name;
                            if design::context_menu_item(ui, &theme, name, icon, width, item_height)
                                .clicked()
                            {
                                chosen = Some(process.id.clone());
                            }
                        });
                    }
                });
        });
    if let Some(process_id) = chosen {
        app.focus_object(process_id);
        return;
    }
    // Любое действие мимо списка его закрывает: карта под ним может сдвинуться.
    let rect = window.map_or(egui::Rect::NOTHING, |window| window.response.rect);
    let left_list = ctx.input(|input| {
        let outside = !input
            .pointer
            .hover_pos()
            .is_some_and(|pos| rect.contains(pos));
        let key = input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::Key { pressed: true, .. }));
        key || (outside
            && (input.pointer.any_pressed() || input.smooth_scroll_delta() != egui::Vec2::ZERO))
    });
    if list.just_opened || !left_list {
        app.menu.linked = Some(LinkedProcesses {
            just_opened: false,
            ..list
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::{run_ui, test_app};
    use polygram_core::{Command, MetricKind, MetricValue, Scope};

    fn process(id: &str, at: [i32; 2]) -> Command {
        Command::AddObject {
            id: Some(id.to_owned()),
            name: format!("Процесс {id}"),
            kind: NodeKind::Process,
            author: None,
            at: Some(at),
            parent: None,
            direction: None,
            icon: None,
            description: None,
        }
    }

    fn metric(object: &str, dir: Direction, id: &str) -> Command {
        Command::AddMetricEntry {
            object: object.to_owned(),
            dir,
            id: Some(id.to_owned()),
            metric_def: "views".to_owned(),
            name: id.to_owned(),
            value: MetricValue::Null,
            required: MetricValue::Null,
            max: None,
            fact: MetricValue::Null,
        }
    }

    fn connect(from: (&str, &str), to: (&str, &str)) -> Command {
        Command::Connect {
            from_object: from.0.to_owned(),
            from_entry: from.1.to_owned(),
            to_object: to.0.to_owned(),
            to_entry: to.1.to_owned(),
            throughput: 1.0,
        }
    }

    fn linked_app(name: &str) -> (PolygramApp, std::path::PathBuf) {
        let (mut app, directory) = test_app(name);
        app.engine
            .apply_batch(
                Scope::Root,
                vec![
                    Command::AddMetricDef {
                        id: Some("views".to_owned()),
                        name: "Просмотры".to_owned(),
                        kind: MetricKind::Number,
                        unit: String::new(),
                        api: None,
                    },
                    process("001", [0, 0]),
                    process("002", [60, 0]),
                    process("003", [120, 0]),
                    metric("001", Direction::Result, "out"),
                    metric("001", Direction::Result, "alone"),
                    metric("002", Direction::Request, "out"),
                    metric("003", Direction::Request, "out"),
                    connect(("001", "out"), ("002", "out")),
                    connect(("001", "out"), ("003", "out")),
                ],
            )
            .expect("linked map");
        app.sync_canvas_from_engine();
        (app, directory)
    }

    fn ids(processes: &[LinkedProcess]) -> Vec<&str> {
        processes
            .iter()
            .map(|process| process.id.as_str())
            .collect()
    }

    #[test]
    fn list_follows_the_lines_of_the_metric_in_both_directions() {
        let (app, directory) = linked_app("linked_directions");
        let geometry = app.published().geometry.clone();
        let from = linked(&geometry, "001", Direction::Result, "out");
        assert_eq!(ids(&from), ["002", "003"]);
        let back = linked(&geometry, "002", Direction::Request, "out");
        assert_eq!(ids(&back), ["001"]);
        assert!(linked(&geometry, "001", Direction::Result, "alone").is_empty());
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn choosing_a_process_centers_it_and_a_click_outside_closes_the_list() {
        let (mut app, directory) = linked_app("linked_choice");
        let published = app.published().clone();
        let anchor = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(200.0, 24.0));
        let context = egui::Context::default();
        let mut frame = |app: &mut PolygramApp, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 800.0),
                )),
                events,
                ..Default::default()
            };
            run_ui(&context, input, |ctx| render(app, ctx));
            context.memory(|memory| memory.area_rect(egui::Id::new("linked_processes")))
        };
        let press = |pos: egui::Pos2, pressed: bool| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };

        open(
            &mut app,
            &published,
            "001",
            Direction::Result,
            "alone",
            anchor,
        );
        assert!(app.menu.linked.is_none());

        open(
            &mut app,
            &published,
            "001",
            Direction::Result,
            "out",
            anchor,
        );
        frame(&mut app, Vec::new());
        let rect = frame(&mut app, Vec::new()).expect("list area");
        assert!(
            rect.top() >= anchor.bottom(),
            "список закрыл показатель: {rect:?}"
        );

        // Второй пункт — Процесс 003.
        let item = egui::pos2(rect.center().x, rect.bottom() - rect.height() / 4.0);
        frame(&mut app, press(item, true));
        assert!(app.menu.linked.is_some());
        frame(&mut app, press(item, false));
        assert!(app.menu.linked.is_none());
        assert_eq!(app.selected_objects, ["003"]);

        open(
            &mut app,
            &published,
            "001",
            Direction::Result,
            "out",
            anchor,
        );
        frame(&mut app, Vec::new());
        frame(&mut app, press(egui::pos2(900.0, 700.0), true));
        assert!(app.menu.linked.is_none());
        assert_eq!(app.selected_objects, ["003"]);
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
