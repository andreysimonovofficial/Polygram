use polygram_core::NodeKind;

use super::*;
use crate::app::test_support::test_app;

fn app(name: &str) -> (PolygramApp, std::path::PathBuf) {
    let (mut app, directory) = test_app(name);
    app.apply_cmd(Command::AddObject {
        id: Some("900".to_owned()),
        name: "YouTube".to_owned(),
        kind: NodeKind::Process,
        author: None,
        at: None,
        parent: None,
        direction: None,
        icon: None,
        description: None,
    });
    (app, directory)
}

fn add(
    app: &mut PolygramApp,
    direction: Direction,
    kind: MetricKind,
    value: MetricValue,
    name: &str,
    unit: &str,
) -> Result<String, String> {
    let mut draft = Draft::of(kind, &value, unit.to_owned());
    draft.name = name.to_owned();
    app.save_metric(&MetricDialog {
        object_id: "900".to_owned(),
        direction,
        entry_id: None,
        draft,
        error: None,
    })
}

fn shown(app: &PolygramApp, title: &str) -> (MetricValue, String) {
    let object = app
        .canvas
        .objects
        .iter()
        .find(|object| object.id == "900")
        .unwrap();
    let metric = object
        .results
        .iter()
        .find(|metric| metric.title == title)
        .unwrap();
    (metric.value.clone(), metric.unit.clone())
}

fn target(entry: &str) -> MetricTarget {
    MetricTarget {
        object_id: "900".to_owned(),
        direction: Direction::Result,
        entry_id: entry.to_owned(),
    }
}

#[test]
fn a_metric_is_added_edited_and_counted_by_a_formula() {
    let (mut app, directory) = app("metric_window");
    let number = |value| MetricValue::Number(value);
    let entry = add(
        &mut app,
        Direction::Result,
        MetricKind::Number,
        number(980.0),
        "Просмотры",
        "шт",
    )
    .unwrap();
    add(
        &mut app,
        Direction::Result,
        MetricKind::Number,
        number(49.0),
        "Комментарии",
        "",
    )
    .unwrap();
    assert!(add(
        &mut app,
        Direction::Result,
        MetricKind::Number,
        number(1.0),
        "Просмотры",
        ""
    )
    .is_err());
    assert!(add(
        &mut app,
        Direction::Result,
        MetricKind::Number,
        number(1.0),
        " ",
        ""
    )
    .is_err());
    assert_eq!(shown(&app, "Просмотры"), (number(980.0), "шт".to_owned()));

    let mut draft = Draft::new(MetricKind::Percentage);
    draft.name = "Отклик".to_owned();
    draft.from = From::Formula;
    draft.formula = "Комментарии / Просмотры * 100".to_owned();
    let new = MetricDialog {
        object_id: "900".to_owned(),
        direction: Direction::Result,
        entry_id: None,
        draft,
        error: None,
    };
    app.save_metric(&new).unwrap();
    assert_eq!(shown(&app, "Отклик").0, MetricValue::Percentage(5.0));

    // Новое название не ломает ни ID, ни формулу; нетронутое значение остаётся точным.
    app.open_metric(&target(&entry));
    let mut dialog = app.dialogs.metric.take().unwrap();
    assert_eq!(
        (dialog.draft.name.as_str(), dialog.draft.from),
        ("Просмотры", From::Me)
    );
    dialog.draft.name = "Просмотры видео".to_owned();
    dialog.draft.description = "Все видео канала".to_owned();
    assert_eq!(app.save_metric(&dialog).unwrap(), entry);
    assert_eq!(shown(&app, "Просмотры видео").0, number(980.0));
    app.open_metric(&target("Отклик"));
    let mut dialog = app.dialogs.metric.take().unwrap();
    assert_eq!(
        (dialog.draft.formula.as_str(), dialog.draft.from),
        ("Комментарии / Просмотры видео * 100", From::Formula)
    );
    dialog.draft.formula = "Продажи * 2".to_owned();
    assert!(app.save_metric(&dialog).unwrap_err().contains("Продажи"));
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn the_window_draws_every_kind_and_fits_a_small_screen() {
    let (mut app, directory) = app("metric_window_draw");
    let context = egui::Context::default();
    polygram_canvas::register_inter_fonts(&context);
    for kind in [
        MetricKind::Number,
        MetricKind::Percentage,
        MetricKind::Text,
        MetricKind::Binary,
        MetricKind::Date,
        MetricKind::Duration,
        MetricKind::Deadline,
        MetricKind::Repeat,
    ] {
        app.open_new_metric("900", Direction::Request);
        app.dialogs.metric.as_mut().unwrap().draft.kind = kind;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 600.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(input, |ui| render(&mut app, ui.ctx()));
            output.textures_delta.clear();
        }
        let window = context
            .memory(|memory| memory.area_rect(egui::Id::new(WINDOW)))
            .unwrap();
        assert!(
            window.height() <= 600.0 && window.top() >= 0.0,
            "{kind:?}: {window:?}"
        );
        assert!((window.width() - WIDTH).abs() < 3.0, "{kind:?}: {window:?}");
        assert!(app.dialogs.metric.is_some());
    }
    drop(app);
    std::fs::remove_dir_all(directory).unwrap();
}
