//! Карточка результата: чем подтверждён отмеченный ответ и кто его принял.
//!
//! Пока карточку не приняли, показатели не меняются и следующий Процесс не начинает.
//! Решение описано в `docs/DECISIONS/ADR-024-result-acceptance.md`.

use std::collections::BTreeMap;

use egui::{RichText, Ui, Vec2};
use serde::{Deserialize, Serialize};

use super::{
    sessions::SessionStatus,
    state::{ChatAction, ChatActionKind, ChatWidget, SidebarMessage, SidebarState},
    style,
};
use crate::app::acceptance::link;
use crate::app::controls::{main_button, plain_button};

/// Показатель в карточке: сколько было, сколько стало и сколько нужно.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct CardLine {
    pub title: String,
    pub was: String,
    pub now: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub goal: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct ResultCard {
    /// Кто сдал; пусто — ответ отметил сам пользователь.
    pub by: String,
    pub at: String,
    /// Важность отметки: исполнитель, руководитель, человек.
    pub rank: u8,
    /// Введённые значения: факт считается в момент приёма.
    pub values: BTreeMap<String, String>,
    pub lines: Vec<CardLine>,
    /// Файл, ссылка или сервис; пусто — подтвердить нечем.
    pub basis: String,
    pub accepted_by: String,
    pub accepted_at: String,
    pub returned: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CardState {
    NoProof,
    Waiting,
    Accepted,
    Returned,
}

impl ResultCard {
    pub fn state(&self) -> CardState {
        if !self.accepted_by.is_empty() {
            CardState::Accepted
        } else if self.returned {
            CardState::Returned
        } else if self.basis.is_empty() {
            CardState::NoProof
        } else {
            CardState::Waiting
        }
    }

    /// «Идеи: 5 из 5»
    pub fn summary(&self) -> String {
        self.lines
            .iter()
            .map(|line| format!("{}: {}", line.title, line.reached()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Имя файла вместо полного пути; ссылка и сервис остаются как есть.
    pub fn basis_name(&self) -> &str {
        if self.basis.starts_with("http") {
            return &self.basis;
        }
        self.basis.rsplit(['\\', '/']).next().unwrap_or_default()
    }
}

impl CardLine {
    pub fn reached(&self) -> String {
        if self.goal.is_empty() {
            self.now.clone()
        } else {
            format!("{} из {}", self.now, self.goal)
        }
    }
}

impl SidebarState {
    /// Карточки узла, которым нужен человек: принять или приложить доказательство.
    pub fn open_cards<'a>(
        &'a self,
        owner: &'a str,
    ) -> impl Iterator<Item = (usize, &'a SidebarMessage, &'a ResultCard)> + 'a {
        self.chats
            .get(owner)
            .into_iter()
            .flatten()
            .enumerate()
            .filter_map(move |(index, message)| {
                let card = message.result.as_deref()?;
                let needs = match card.state() {
                    CardState::Waiting => true,
                    // Пока агент ищет доказательство, человека не отвлекают.
                    CardState::NoProof => {
                        let session = message
                            .session_id
                            .as_deref()
                            .and_then(|id| self.session(owner, id));
                        session.is_none_or(|session| session.status != SessionStatus::Running)
                    }
                    CardState::Accepted | CardState::Returned => false,
                };
                needs.then_some((index, message, card))
            })
    }
}

/// Строки прежнего вида остаются для агентов; человек видит то же самое в карточке.
pub(super) fn repeats_card(widget: &ChatWidget) -> bool {
    matches!(widget, ChatWidget::Status { text } if text.starts_with("Отмечено результатом") || text.starts_with("Результат · "))
}

fn muted(ui: &mut Ui, text: impl Into<String>) {
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(style::regular(12.0))
                .color(style::TEXT_MUTED),
        )
        .wrap(),
    );
}

fn line(ui: &mut Ui) {
    ui.add_space(8.0);
    let (rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 0.0, style::CHIP_BORDER);
    ui.add_space(8.0);
}

/// Показатели над текстом ответа.
pub(super) fn render_head(ui: &mut Ui, card: &ResultCard) {
    for metric in &card.lines {
        ui.add(
            egui::Label::new(
                RichText::new(metric.reached())
                    .font(style::semibold(26.0))
                    .color(style::TEXT),
            )
            .wrap(),
        );
        muted(ui, format!("{} · было {}", metric.title, metric.was));
        ui.add_space(4.0);
    }
    line(ui);
}

/// Доказательство, кто сдал, кто принял и что делать дальше.
pub(super) fn render_foot(
    ui: &mut Ui,
    target_id: &str,
    index: usize,
    card: &ResultCard,
    actions: &mut Vec<ChatAction>,
) {
    let mut press = |label: &str, kind| {
        actions.push(ChatAction {
            id: format!("card:{target_id}:{index}:{label}"),
            label: label.to_owned(),
            kind,
        })
    };
    let process_id = || target_id.to_owned();
    line(ui);
    let state = card.state();
    if !card.basis.is_empty() {
        muted(ui, format!("Доказательство: {}", card.basis_name()));
    }
    let by = if card.by.is_empty() { "Вы" } else { &card.by };
    muted(ui, format!("Сдал: {by}, {}", card.at));
    match state {
        CardState::Accepted => muted(
            ui,
            format!("Принял: {}, {}", card.accepted_by, card.accepted_at),
        ),
        CardState::Returned => muted(ui, "Возвращено с замечанием. Число не изменилось."),
        CardState::Waiting => {
            muted(ui, "Принял: ещё никто");
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if main_button(ui, "Принять", true) {
                    press(
                        "Принять",
                        ChatActionKind::AcceptResult {
                            process_id: process_id(),
                            message_index: index,
                        },
                    );
                }
                if plain_button(ui, "Вернуть с замечанием") {
                    press(
                        "Вернуть",
                        ChatActionKind::ReturnResult {
                            process_id: process_id(),
                            message_index: index,
                        },
                    );
                }
            });
        }
        CardState::NoProof => {
            ui.add_space(8.0);
            let text = "Файл не прикреплён, результат пока не засчитан. Приложите доказательство: файл или ссылку.";
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .font(style::medium(14.0))
                        .color(style::TEXT),
                )
                .wrap(),
            );
            ui.add_space(8.0);
            let id = egui::Id::new(("card_link", target_id, index));
            let mut typed = ui
                .data(|data| data.get_temp::<String>(id))
                .unwrap_or_default();
            let mut attach = false;
            ui.horizontal_wrapped(|ui| {
                if main_button(ui, "Прикрепить файл", true) {
                    press(
                        "Прикрепить файл",
                        ChatActionKind::AttachProof {
                            process_id: process_id(),
                            message_index: index,
                            link: None,
                        },
                    );
                }
                let field = ui.add(
                    crate::app::controls::field(&mut typed)
                        .hint_text("или вставьте ссылку")
                        .desired_width(220.0)
                        .min_size(Vec2::new(0.0, 28.0)),
                );
                attach =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                if !typed.trim().is_empty() {
                    attach |= plain_button(ui, "Приложить ссылку");
                }
            });
            let found = link(&typed);
            if attach && found.is_some() {
                typed.clear();
                press(
                    "Приложить ссылку",
                    ChatActionKind::AttachProof {
                        process_id: process_id(),
                        message_index: index,
                        link: found,
                    },
                );
            } else if !typed.trim().is_empty() && found.is_none() {
                muted(ui, "Нужен полный адрес, например https://polygram.id");
            }
            ui.data_mut(|data| data.insert_temp(id, typed));
        }
    }
}
