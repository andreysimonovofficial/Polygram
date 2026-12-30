//! Обращение к другому узлу через «@» в поле ввода: разбор текста и список получателей.
//! Кому можно писать, решает `PolygramApp::allowed_message_targets`.

use egui::{Align2, CornerRadius, CursorIcon, Frame, Id, Margin, Rect, Sense, Stroke, Ui, Vec2};

use super::{model::SidebarTarget, style, text};

const ROW_HEIGHT: f32 = 30.0;
const MAX_HEIGHT: f32 = 240.0;
const NO_TARGETS: &str = "Нет разрешённых получателей для этого узла.";

/// Незавершённое «@имя» перед курсором; позиции считаются в символах.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mention {
    pub start: usize,
    pub query: String,
}

impl Mention {
    /// «@» начинает обращение только в начале слова: адрес почты им не считается.
    pub fn find(text: &str, cursor: usize) -> Option<Self> {
        let before: Vec<char> = text.chars().take(cursor).collect();
        let start = before.iter().rposition(|character| *character == '@')?;
        if start > 0 && !before[start - 1].is_whitespace() {
            return None;
        }
        let query: String = before[start + 1..].iter().collect();
        (!query.contains('\n') && !query.starts_with(' ')).then_some(Self { start, query })
    }

    /// Длина обращения вместе с «@».
    pub fn length(&self) -> usize {
        self.query.chars().count() + 1
    }

    pub fn matches(&self, targets: &[SidebarTarget]) -> Vec<SidebarTarget> {
        let query = self.query.to_lowercase();
        targets
            .iter()
            .filter(|target| {
                let id = query.trim_start_matches('#');
                target.name.to_lowercase().contains(&query)
                    || !id.is_empty() && target.id.starts_with(id)
            })
            .cloned()
            .collect()
    }

    /// Имя дописано целиком без выбора из списка: «@Склад проверь остатки».
    /// Возвращает получателя и длину обращения. Одинаковые имена выбирают только в списке.
    pub fn completed(&self, targets: &[SidebarTarget]) -> Option<(String, usize)> {
        let query: Vec<char> = self.query.chars().collect();
        let lower = self.query.to_lowercase();
        if targets.iter().any(|target| {
            let name = target.name.to_lowercase();
            name.len() > lower.len() && name.starts_with(&lower)
        }) {
            return None;
        }
        let mut found: Vec<(&SidebarTarget, usize)> = targets
            .iter()
            .filter_map(|target| {
                let length = target.name.chars().count();
                let next = query.get(length)?;
                let typed: String = query[..length].iter().collect();
                (length > 0
                    && !next.is_alphanumeric()
                    && typed.to_lowercase() == target.name.to_lowercase())
                .then_some((target, length))
            })
            .collect();
        found.sort_by_key(|(_, length)| std::cmp::Reverse(*length));
        let (target, length) = *found.first()?;
        if found.get(1).is_some_and(|(_, other)| *other == length) {
            return None;
        }
        // Знаки после имени относятся к обращению: «@Склад, проверь» → «проверь».
        let tail = query[length..]
            .iter()
            .take_while(|character| character.is_whitespace() || ",:".contains(**character))
            .count();
        Some((target.id.clone(), length + 1 + tail))
    }
}

/// Вырезает `length` символов обращения, остальной текст не меняется.
pub fn cut(text: &str, start: usize, length: usize) -> String {
    text.chars()
        .take(start)
        .chain(text.chars().skip(start + length))
        .collect()
}

pub struct MenuResponse {
    pub picked: Option<String>,
    pub rect: Rect,
}

/// Список получателей над полем ввода.
pub fn show_menu(
    ui: &Ui,
    composer: Rect,
    targets: &[SidebarTarget],
    selected: usize,
    scroll_to_selected: bool,
) -> MenuResponse {
    let mut picked = None;
    let area = egui::Area::new(Id::new("composer_mention_menu"))
        .order(egui::Order::Foreground)
        .pivot(Align2::LEFT_BOTTOM)
        .fixed_pos(composer.left_top() - Vec2::new(0.0, 6.0))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(style::PAUSE_BG)
                .stroke(Stroke::new(1.0, style::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::same(4))
                .show(ui, |ui| {
                    ui.set_width((composer.width() - 10.0).max(0.0));
                    ui.spacing_mut().item_spacing.y = 0.0;
                    if targets.is_empty() {
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), ROW_HEIGHT),
                            Sense::hover(),
                        );
                        text::paint_single_line(
                            ui,
                            rect.shrink2(Vec2::new(10.0, 0.0)),
                            NO_TARGETS,
                            style::regular(12.0),
                            style::TEXT_DIM,
                        );
                        return;
                    }
                    egui::ScrollArea::vertical()
                        .max_height(MAX_HEIGHT)
                        .show(ui, |ui| {
                            for (index, target) in targets.iter().enumerate() {
                                let same_name = targets
                                    .iter()
                                    .filter(|other| other.name == target.name)
                                    .count()
                                    > 1;
                                let response = menu_row(ui, target, index == selected, same_name);
                                if index == selected && scroll_to_selected {
                                    response.scroll_to_me(None);
                                }
                                if response.clicked() {
                                    picked = Some(target.id.clone());
                                }
                            }
                        });
                });
        });
    MenuResponse {
        picked,
        rect: area.response.rect,
    }
}

fn menu_row(
    ui: &mut Ui,
    target: &SidebarTarget,
    selected: bool,
    same_name: bool,
) -> egui::Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_HEIGHT), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let active = selected || response.hovered();
    if active {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), style::BORDER);
    }
    let color = if active {
        style::TEXT
    } else {
        style::TEXT_SECONDARY
    };
    crate::app::icons::paint_lucide_image(
        ui,
        Rect::from_center_size(
            egui::pos2(rect.left() + 17.0, rect.center().y),
            Vec2::splat(14.0),
        ),
        target.icon,
        color,
    );
    // Номер нужен, только чтобы различить узлы с одинаковым именем.
    let name = match target.code() {
        Some(code) if same_name => format!("{} {code}", target.name),
        _ => target.name.clone(),
    };
    text::paint_single_line(
        ui,
        Rect::from_min_max(
            egui::pos2(rect.left() + 32.0, rect.top()),
            egui::pos2(rect.right() - 10.0, rect.bottom()),
        ),
        name,
        style::regular(12.0),
        color,
    );
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::sidebar::model::SidebarTargetKind;

    fn target(id: &str, name: &str) -> SidebarTarget {
        SidebarTarget {
            id: id.to_owned(),
            name: name.to_owned(),
            description: String::new(),
            kind: SidebarTargetKind::Process,
            icon: egui_lucide::Lucide::FileCheck,
            has_result: true,
        }
    }

    fn at_end(text: &str) -> Option<Mention> {
        Mention::find(text, text.chars().count())
    }

    #[test]
    fn mention_starts_a_word_and_ends_at_the_cursor() {
        assert_eq!(at_end("@").unwrap().query, "");
        let mention = at_end("Привет, @Вит").unwrap();
        assert_eq!((mention.start, mention.query.as_str()), (8, "Вит"));
        assert_eq!(Mention::find("@Склад потом", 4).unwrap().query, "Скл");
        for text in ["", "почта mail@example", "@ ", "@Склад\nдальше"] {
            assert_eq!(at_end(text), None, "{text:?}");
        }
    }

    #[test]
    fn list_is_filtered_by_any_part_of_the_name() {
        let targets = [target("1", "Витрина товаров"), target("2", "Склад")];
        let ids = |text: &str| -> Vec<String> {
            at_end(text)
                .unwrap()
                .matches(&targets)
                .into_iter()
                .map(|target| target.id)
                .collect()
        };
        assert_eq!(ids("@"), ["1", "2"]);
        assert_eq!(ids("@ТОВ"), ["1"]);
        assert_eq!(
            (ids("@2"), ids("@#2")),
            (vec!["2".to_owned()], vec!["2".to_owned()]),
            "по номеру"
        );
        assert!(ids("@нет такого").is_empty());
    }

    #[test]
    fn fully_typed_name_selects_the_target_without_the_list() {
        let targets = [
            target("1", "Склад"),
            target("2", "Склад тканей"),
            target("3", "Касса"),
            target("4", "Касса"),
        ];
        let completed = |text: &str| at_end(text).unwrap().completed(&targets);
        assert_eq!(completed("@Склад"), None, "имя ещё можно продолжить");
        assert_eq!(completed("@Склад "), None, "может быть «Склад тканей»");
        assert_eq!(completed("@склад проверь"), Some(("1".to_owned(), 7)));
        assert_eq!(completed("@Склад тканей, да"), Some(("2".to_owned(), 15)));
        assert_eq!(completed("@Складской учёт"), None);
        assert_eq!(completed("@Касса привет"), None, "одинаковые имена");
        assert_eq!(cut("Эй @склад проверь", 3, 7), "Эй проверь");
    }
}
