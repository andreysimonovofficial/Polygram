//! Список за знаком «@» в тексте заметки: отделы, процессы и показатели.

use std::ops::Range;

use egui::{
    Align2, CornerRadius, CursorIcon, Frame, Id, Key, Margin, Modifiers, Rect, RichText,
    ScrollArea, Sense, Stroke, Ui, Vec2,
};

use super::{
    catalog::{Catalog, Target, TargetKind},
    note_dates::{self, Offer},
    note_orders, style, text,
};

const COLUMN: f32 = 250.0;
const HEIGHT: f32 = 330.0;
const ROW: f32 = 32.0;
const METRIC_ROW: f32 = 48.0;
/// Длиннее не бывает название, которое ищут.
const QUERY: usize = 40;
/// Остальное находят набором.
const SHOWN: usize = 60;

#[derive(Clone, Default)]
struct Menu {
    picked: usize,
    query: String,
    /// Место «@», список которого закрыли клавишей Esc.
    closed: Option<usize>,
    /// Где список был в прошлом кадре: нажатие по нему забирает курсор из текста.
    rect: Option<Rect>,
    moved: bool,
}

/// «@» перед курсором и набранное после него.
fn typed(text: &str, at: usize) -> Option<(usize, &str)> {
    let before = &text[..at];
    let start = before.rfind('@')?;
    let query = &before[start + 1..];
    let fits = query.chars().count() <= QUERY
        && !query.contains(['\n', '[', ']'])
        && !query.starts_with(char::is_whitespace);
    let word = before[..start]
        .chars()
        .next_back()
        .is_none_or(|sign| sign.is_whitespace() || "(,«\"".contains(sign));
    (fits && word).then_some((start, query))
}

/// Группы списка по порядку колонок.
fn groups<'a>(catalog: &'a Catalog, query: &str) -> [(&'static str, usize, Vec<&'a Target>); 4] {
    let kinds = [
        ("Отделы", TargetKind::Department),
        ("Поли и Вы", TargetKind::Person),
        ("Процессы", TargetKind::Process),
        ("Показатели", TargetKind::Metric),
    ];
    kinds.map(|(title, kind)| {
        let mut found = catalog.find(query, kind);
        let count = found.len();
        found.truncate(SHOWN);
        (title, count, found)
    })
}

fn today() -> chrono::NaiveDate {
    chrono::Local::now().date_naive()
}

/// Ставит выбранную дату, а для «Выбрать дату» открывает её календарь.
fn put_date(
    ctx: &egui::Context,
    id: Id,
    text: &mut String,
    place: Range<usize>,
    offer: &Offer,
) -> usize {
    if offer.pick {
        note_dates::open(ctx, id, place.start);
    }
    put(text, place, &note_dates::mark(offer.dates, today()))
}

/// Клавиши открытого списка. Вызывается до поля текста, иначе Enter начал бы новую строку. Возвращает новое место курсора.
pub(super) fn keys(
    ui: &Ui,
    id: Id,
    text: &mut String,
    cursor: &Range<usize>,
    catalog: &Catalog,
) -> Option<usize> {
    let (start, query) = typed(text, cursor.start).filter(|_| cursor.is_empty())?;
    let menu_id = id.with("mention");
    let mut menu: Menu = ui.data(|data| data.get_temp(menu_id)).unwrap_or_default();
    if menu.closed == Some(start) {
        return None;
    }
    let groups = groups(catalog, query);
    let items: Vec<&Target> = groups
        .iter()
        .flat_map(|(_, _, found)| found.iter().copied())
        .collect();
    let offers = note_dates::offers(query, today());
    let count = offers.len() + items.len();
    if count == 0 {
        return None;
    }
    if menu.query != query {
        menu = Menu {
            query: query.to_owned(),
            rect: menu.rect,
            ..Menu::default()
        };
    }
    let pressed = |key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
    let mut chosen = None;
    if pressed(Key::Escape) {
        menu.closed = Some(start);
    } else if pressed(Key::ArrowDown) {
        menu.picked = (menu.picked + 1) % count;
        menu.moved = true;
    } else if pressed(Key::ArrowUp) {
        menu.picked = (menu.picked + count - 1) % count;
        menu.moved = true;
    } else if pressed(Key::Tab) {
        let mut at = offers.len();
        let mut starts = Vec::from_iter((at > 0).then_some(0));
        for (_, _, found) in &groups {
            starts.extend((!found.is_empty()).then_some(at));
            at += found.len();
        }
        menu.picked = starts
            .into_iter()
            .find(|start| *start > menu.picked)
            .unwrap_or(0);
        menu.moved = true;
    } else if pressed(Key::Enter) {
        if let Some(offer) = offers.get(menu.picked) {
            let place = start..cursor.start;
            return Some(put_date(ui.ctx(), id, text, place, offer));
        }
        chosen = items
            .get(menu.picked - offers.len())
            .map(|target| note_orders::mark(&target.id, &target.name));
    }
    ui.data_mut(|data| data.insert_temp(menu_id, menu));
    chosen.map(|mark| put(text, start..cursor.start, &mark))
}

fn put(text: &mut String, place: Range<usize>, mark: &str) -> usize {
    let space = !text[place.end..]
        .starts_with(|sign: char| sign.is_whitespace() || ",.;:!?)".contains(sign));
    let new = if space {
        format!("{mark} ")
    } else {
        mark.to_owned()
    };
    text.replace_range(place.clone(), &new);
    // Курсор встаёт за пробел: дальше пишут саму мысль.
    place.start
        + new.len()
        + usize::from(!space && text[place.start + new.len()..].starts_with(' '))
}

/// Ставит «@» в текст; список откроется сам.
pub(super) fn begin(text: &mut String, at: usize) -> usize {
    let space = text[..at]
        .chars()
        .next_back()
        .is_some_and(|sign| !sign.is_whitespace());
    let sign = if space { " @" } else { "@" };
    text.insert_str(at, sign);
    at + sign.len()
}

fn row(ui: &mut Ui, catalog: &Catalog, target: &Target, picked: bool) -> egui::Response {
    let metric = target.kind == TargetKind::Metric;
    let (rect, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), if metric { METRIC_ROW } else { ROW }),
        Sense::click(),
    );
    if picked || response.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::BORDER);
    }
    let top = rect.with_max_y(rect.top() + ROW);
    let icon = Rect::from_center_size(
        egui::pos2(rect.left() + 15.0, top.center().y),
        Vec2::splat(14.0),
    );
    crate::app::icons::paint_lucide_image(ui, icon, target.icon, style::TEXT_SECONDARY);
    let mut right = rect.right() - 8.0;
    if !target.code().is_empty() {
        let code = ui.painter().text(
            egui::pos2(right, top.center().y),
            Align2::RIGHT_CENTER,
            target.code(),
            style::regular(12.0),
            style::TEXT_MUTED,
        );
        right = code.left() - 8.0;
    }
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(rect.left() + 30.0, top.top()),
            egui::pos2(right, top.bottom()),
        ),
        &target.name,
        style::regular(14.0),
        style::TEXT,
    );
    if metric {
        let place = Rect::from_min_max(
            egui::pos2(rect.left() + 30.0, top.bottom() - 6.0),
            rect.max - Vec2::new(8.0, 5.0),
        );
        text::paint_single_line(
            ui,
            place,
            catalog.place(target),
            style::regular(12.0),
            style::TEXT_MUTED,
        );
    }
    let name = target.label();
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, &name));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if metric {
        response.on_hover_text(catalog.place(target))
    } else {
        response
    }
}

/// Рисует список у курсора. Возвращает новое место курсора, если отметку выбрали мышью.
pub(super) fn show(
    ui: &Ui,
    id: Id,
    text: &mut String,
    cursor: Option<&Range<usize>>,
    focused: bool,
    caret: Rect,
    catalog: &Catalog,
) -> Option<usize> {
    let menu_id = id.with("mention");
    let mut menu: Menu = ui.data(|data| data.get_temp(menu_id)).unwrap_or_default();
    let found = cursor
        .filter(|range| range.is_empty())
        .and_then(|range| Some((typed(text, range.start)?, range.start)));
    let Some(((start, query), at)) = found else {
        ui.data_mut(|data| data.remove::<Menu>(menu_id));
        return None;
    };
    let over = menu.rect.is_some_and(|rect| {
        ui.input(|input| input.pointer.interact_pos())
            .is_some_and(|pos| rect.contains(pos))
    });
    if menu.closed == Some(start) || !focused && !over {
        return None;
    }
    let groups = groups(catalog, query);
    let offers = note_dates::offers(query, today());
    let found = groups.iter().any(|(_, _, found)| !found.is_empty());
    if !found && offers.is_empty() {
        return None;
    }
    if menu.query != query {
        menu = Menu {
            query: query.to_owned(),
            rect: menu.rect,
            ..Menu::default()
        };
    }
    let screen = ui.ctx().content_rect();
    let wide = screen.width() >= 3.0 * COLUMN + 40.0;
    let columns = if wide && found { 3.0 } else { 1.0 };
    let size = Vec2::new(
        columns * COLUMN + 24.0,
        if found { HEIGHT + 90.0 } else { 56.0 },
    );
    let under = caret.bottom() + 8.0 + size.y <= screen.bottom();
    let pos = egui::pos2(
        caret.left().min(screen.right() - size.x - 8.0).max(8.0),
        if under {
            caret.bottom() + 8.0
        } else {
            (caret.top() - 8.0 - size.y).max(8.0)
        },
    );
    let moved = std::mem::take(&mut menu.moved);
    let mut chosen = None;
    let mut dated = None;
    let area = egui::Area::new(menu_id)
        .order(egui::Order::Foreground)
        .fixed_pos(pos)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(style::PAUSE_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.set_width(columns * COLUMN + 6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (index, offer) in offers.iter().enumerate() {
                            if crate::app::controls::tab(ui, &offer.label, menu.picked == index) {
                                dated = Some(offer.clone());
                            }
                        }
                    });
                    if !found {
                        return;
                    }
                    let mut offset = offers.len();
                    let mut starts = [0; 4];
                    for (index, (_, _, found)) in groups.iter().enumerate() {
                        starts[index] = offset;
                        offset += found.len();
                    }
                    let mut column = |ui: &mut Ui, shown: &[usize], salt: usize| {
                        ScrollArea::vertical()
                            .id_salt(("mention", salt))
                            .max_height(HEIGHT)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for group in shown {
                                    let (title, count, found) = &groups[*group];
                                    if found.is_empty() && (*group == 1 || !wide) {
                                        continue;
                                    }
                                    ui.add_space(8.0);
                                    ui.label(
                                        RichText::new(format!("{title}  {count}"))
                                            .font(style::medium(12.0))
                                            .color(style::TEXT_MUTED),
                                    );
                                    ui.add_space(4.0);
                                    if found.is_empty() {
                                        ui.label(
                                            RichText::new("Ничего не найдено")
                                                .font(style::regular(12.0))
                                                .color(style::TEXT_DIM),
                                        );
                                    }
                                    for (index, target) in found.iter().enumerate() {
                                        let picked = starts[*group] + index == menu.picked;
                                        let response = row(ui, catalog, target, picked);
                                        if picked && moved {
                                            response.scroll_to_me(None);
                                        }
                                        if response.clicked() {
                                            chosen =
                                                Some(note_orders::mark(&target.id, &target.name));
                                        }
                                    }
                                    if found.len() < *count {
                                        ui.label(
                                            RichText::new("Остальные найдутся по названию или ID")
                                                .font(style::regular(12.0))
                                                .color(style::TEXT_DIM),
                                        );
                                    }
                                }
                            });
                    };
                    if wide {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for (salt, shown) in [&[0, 1][..], &[2], &[3]].into_iter().enumerate() {
                                ui.allocate_ui(Vec2::new(COLUMN - 4.0, HEIGHT), |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(COLUMN - 4.0);
                                        column(ui, shown, salt);
                                    });
                                });
                            }
                        });
                    } else {
                        column(ui, &[0, 1, 2, 3], 0);
                    }
                    ui.add_space(8.0);
                    let hint = if wide {
                        "Введите название или ID. Enter выбирает, Tab переходит к следующей группе."
                    } else {
                        "Введите название или ID"
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(hint)
                                .font(style::regular(12.0))
                                .color(style::TEXT_DIM),
                        )
                        .truncate(),
                    );
                });
        });
    menu.rect = Some(area.response.rect);
    ui.data_mut(|data| data.insert_temp(menu_id, menu));
    if dated.is_some() || chosen.is_some() {
        ui.data_mut(|data| data.remove::<Menu>(menu_id));
    }
    if let Some(offer) = dated {
        return Some(put_date(ui.ctx(), id, text, start..at, &offer));
    }
    let mark = chosen?;
    Some(put(text, start..at, &mark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_starts_a_search_only_at_a_word() {
        assert_eq!(
            typed("дело @Мар", "дело @Мар".len()),
            Some(("дело ".len(), "Мар"))
        );
        assert_eq!(typed("(@", 2), Some((1, "")));
        for text in ["почта a@b", "@ слово", "@два\nстроки", "[@Имя](polygram:1)"]
        {
            assert_eq!(typed(text, text.len()), None, "{text}");
        }
        let mut text = "раз @Мар дальше".to_owned();
        let end = "раз @Мар".len();
        let at = put(&mut text, "раз ".len()..end, "[@Маркетинг](polygram:370)");
        assert_eq!(text, "раз [@Маркетинг](polygram:370) дальше");
        assert_eq!(&text[at..], "дальше");
        let mut text = "раз".to_owned();
        assert_eq!(begin(&mut text, 6), 8);
        assert_eq!(text, "раз @");
    }
}
