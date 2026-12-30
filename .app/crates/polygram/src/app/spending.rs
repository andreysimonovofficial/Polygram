//! Счётчик и пределы расходов Claude Code.
//!
//! Стоимость называет сам Claude Code в итоге каждой работы. По подписке деньги не списываются,
//! но оценка по ценам API показывает, кто расходует её лимит.

use std::collections::BTreeMap;

use egui::Ui;
use serde::{Deserialize, Serialize};

use super::usage::{today, Usage};
use super::{design, persistence, PolygramApp};

/// Миллионные доли доллара: целые числа не теряют копейки при сложении.
const DOLLAR: u64 = 1_000_000;
/// Дольше двух месяцев подробности не хранятся.
const KEPT_DAYS: i64 = 62;

pub(crate) const REACHED: &str =
    "Дневной предел расходов исчерпан. Работа начнётся завтра, если написать снова, \
    или сразу, если поднять предел в «Настройки → Агенты» либо в настройках этого чата.";

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct Spending {
    /// Предел всей компании на день; `None` — предела нет.
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u64>,
    /// День → «компьютер/узел» → потрачено. Свой ключ у каждого компьютера, чтобы суммы не затирали друг друга.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    days: BTreeMap<String, BTreeMap<String, u64>>,
    /// Из этого по подписке: те же ключи, а цена здесь только для предела.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    plan: BTreeMap<String, BTreeMap<String, Usage>>,
}

/// Расход за сегодня.
#[derive(Default)]
pub(crate) struct Day {
    /// Деньги верхних узлов, больше потратившие первыми.
    pub(crate) nodes: Vec<(String, u64)>,
    pub(crate) plan_tokens: u64,
    /// Сумма вместе с подпиской: с ней сравнивается предел.
    pub(crate) counted: u64,
    pub(crate) limit: Option<u64>,
}

impl Day {
    pub(crate) fn money(&self) -> u64 {
        self.nodes.iter().map(|(_, amount)| amount).sum()
    }
}

pub(crate) fn from_dollars(dollars: f64) -> u64 {
    // Отрицательное и бесконечное превращаются в ноль и в наибольшее число.
    (dollars * DOLLAR as f64).round() as u64
}

pub(crate) fn dollars(amount: u64) -> String {
    let cents = (amount + DOLLAR / 200) / (DOLLAR / 100);
    format!("{},{:02} $", cents / 100, cents % 100)
}

/// Аргумент Claude Code: точка вместо запятой.
pub(crate) fn argument(amount: u64) -> String {
    format!("{}.{:06}", amount / DOLLAR, amount % DOLLAR)
}

impl Spending {
    fn add(&mut self, node: &str, usage: Usage, plan: bool) {
        let key = format!(
            "{}/{node}",
            std::env::var("COMPUTERNAME").unwrap_or_default()
        );
        if plan {
            self.plan
                .entry(today())
                .or_default()
                .entry(key.clone())
                .or_default()
                .add(usage);
        }
        *self
            .days
            .entry(today())
            .or_default()
            .entry(key)
            .or_default() += usage.cost;
        let oldest = (chrono::Local::now() - chrono::Duration::days(KEPT_DAYS))
            .format("%Y-%m-%d")
            .to_string();
        self.days.retain(|day, _| *day >= oldest);
        self.plan.retain(|day, _| *day >= oldest);
    }

    /// Сегодня по подписке: токены и цена каждого узла.
    fn plan_today(&self) -> BTreeMap<&str, Usage> {
        let mut nodes: BTreeMap<&str, Usage> = BTreeMap::new();
        for (key, usage) in self.plan.get(&today()).into_iter().flatten() {
            nodes
                .entry(key.split_once('/').map_or(key.as_str(), |(_, node)| node))
                .or_default()
                .add(*usage);
        }
        nodes
    }

    /// Потрачено сегодня каждым узлом на всех компьютерах.
    fn today(&self) -> BTreeMap<String, u64> {
        let mut nodes = BTreeMap::new();
        for (key, amount) in self.days.get(&today()).into_iter().flatten() {
            let node = key.split_once('/').map_or(key.as_str(), |(_, node)| node);
            *nodes.entry(node.to_owned()).or_default() += amount;
        }
        nodes
    }
}

impl PolygramApp {
    pub(crate) fn spend(&mut self, node: &str, usage: Usage, plan: bool) {
        if usage.cost > 0 || plan {
            self.runs.spending_mut().add(node, usage, plan);
        }
    }

    /// Потрачено сегодня этим узлом и всеми внутри него.
    pub(crate) fn spent_by(&self, node: &str) -> u64 {
        self.runs
            .spending()
            .today()
            .iter()
            .filter(|(id, _)| self.lines_up(id).any(|above| above == node))
            .map(|(_, amount)| amount)
            .sum()
    }

    fn lines_up<'a>(&'a self, node: &'a str) -> impl Iterator<Item = &'a str> {
        let parent = |id: &&str| {
            self.canvas
                .objects
                .iter()
                .find(|object| object.id == **id)
                .and_then(|object| object.parent.as_deref())
        };
        std::iter::successors(Some(node), parent).take(self.canvas.objects.len() + 1)
    }

    pub(crate) fn spent_today(&self) -> Day {
        let spending = self.runs.spending();
        let (all, plan) = (spending.today(), spending.plan_today());
        let counted = all.values().sum();
        let mut tops: BTreeMap<String, u64> = BTreeMap::new();
        for (id, amount) in all {
            let amount = amount.saturating_sub(plan.get(id.as_str()).map_or(0, |usage| usage.cost));
            if amount == 0 {
                continue;
            }
            let top = self.lines_up(&id).last().unwrap_or(&id).to_owned();
            *tops.entry(top).or_default() += amount;
        }
        let mut tops: Vec<(String, u64)> = tops.into_iter().collect();
        tops.sort_by(|one, other| other.1.cmp(&one.1));
        Day {
            nodes: tops,
            plan_tokens: plan.values().map(Usage::tokens).sum(),
            counted,
            limit: spending.limit,
        }
    }

    /// Сколько ещё можно потратить сегодня: действует самый тесный предел — узла, отделов над ним или компании.
    pub(crate) fn budget(&self, node: &str) -> Option<u64> {
        let company = self
            .runs
            .spending()
            .limit
            .map(|limit| limit.saturating_sub(self.runs.spending().today().values().sum()));
        let own = self
            .lines_up(node)
            .filter_map(|id| {
                Some(
                    self.sidebar
                        .node_config(id)
                        .claude
                        .daily_limit?
                        .saturating_sub(self.spent_by(id)),
                )
            })
            .min();
        company.into_iter().chain(own).min()
    }
}

/// Поле предела в долларах; пустое — предела нет.
pub(crate) fn limit_field(ui: &mut Ui, id: &str, limit: &mut Option<u64>) -> bool {
    let key = egui::Id::new(("daily_limit", id));
    let shown = limit
        .map(|limit| {
            dollars(limit)
                .trim_end_matches(" $")
                .trim_end_matches(",00")
                .to_owned()
        })
        .unwrap_or_default();
    let mut text = ui
        .data(|data| data.get_temp::<String>(key))
        .unwrap_or_else(|| shown.clone());
    let field = ui.add(
        crate::app::controls::field(&mut text)
            .hint_text("Без предела")
            .desired_width(110.0),
    );
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(key, text));
        return false;
    }
    ui.data_mut(|data| data.remove_temp::<String>(key));
    if !field.lost_focus() || text == shown {
        return false;
    }
    let new = match text
        .trim()
        .trim_end_matches('$')
        .trim()
        .replace(',', ".")
        .parse::<f64>()
    {
        Ok(number) if number.is_finite() && number >= 0.0 => Some(from_dollars(number)),
        _ if text.trim().is_empty() => None,
        // Непонятный ввод прежний предел не снимает.
        _ => return false,
    };
    let changed = *limit != new;
    *limit = new;
    changed
}

/// Раздел в «Настройки → Агенты».
pub(crate) fn render(app: &mut PolygramApp, ui: &mut Ui) {
    let theme = app.canvas.theme;
    design::section_title(ui, &theme, "Расходы сегодня по ценам API");
    ui.add_space(8.0);
    let mut nodes: Vec<(String, u64)> = app.runs.spending().today().into_iter().collect();
    nodes.sort_by(|one, other| other.1.cmp(&one.1));
    design::label(
        ui,
        &theme,
        dollars(nodes.iter().map(|(_, amount)| amount).sum()),
    );
    for (id, amount) in nodes {
        let name = app
            .person_name(&id)
            .unwrap_or_else(|| "Удалённый узел".to_owned());
        design::muted(ui, &theme, format!("{name}: {}", dollars(amount)));
    }
    ui.add_space(8.0);
    let mut limit = app.runs.spending().limit;
    ui.horizontal(|ui| {
        design::label(ui, &theme, "Предел на день, $");
        if limit_field(ui, "company", &mut limit) {
            app.runs.spending_mut().limit = limit;
            let what = limit.map_or_else(
                || "Предел расходов компании снят".to_owned(),
                |limit| format!("Предел расходов компании: {} в день", dollars(limit)),
            );
            app.note_user(what, "");
            persistence::save_now(app);
        }
    });
    ui.add_space(4.0);
    design::muted(ui, &theme, "Когда предел исчерпан, новые работы не начинаются, а идущая останавливается. Предел отдела или процесса задаётся в его настройках.");
    design::muted(ui, &theme, "Это оценка Claude Code по ценам API. По подписке Claude деньги за работу не списываются. Gemini свои расходы показывает в кабинете Google.");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::test_app;
    use polygram_core::{Command, NodeKind};

    fn cost(dollars: f64) -> Usage {
        Usage {
            read: 1000,
            cost: from_dollars(dollars),
            ..Default::default()
        }
    }

    #[test]
    fn the_tightest_limit_above_the_node_works() {
        let (mut app, directory) = test_app("spending");
        for (id, kind, parent) in [
            ("d", NodeKind::Department, None),
            ("p", NodeKind::Process, Some("d")),
            ("q", NodeKind::Process, None),
        ] {
            app.apply_cmd(Command::AddObject {
                id: Some(id.to_owned()),
                name: id.to_owned(),
                kind,
                author: None,
                at: None,
                parent: parent.map(str::to_owned),
                icon: None,
                description: None,
                direction: None,
            });
        }
        app.spend("p", cost(1.25), false);
        app.spend("q", cost(2.0), false);
        assert_eq!(
            (app.budget("p"), app.spent_by("d")),
            (None, from_dollars(1.25))
        );
        app.runs.spending_mut().limit = Some(from_dollars(10.0));
        let mut config = app.sidebar.node_config("d");
        config.claude.daily_limit = Some(from_dollars(1.5));
        app.sidebar.set_node_config("d", config);
        assert_eq!(
            (app.budget("p"), app.budget("q")),
            (Some(from_dollars(0.25)), Some(from_dollars(6.75)))
        );
        app.spend("p", cost(5.0), true);
        // Работа по подписке денег не стоит, но предел её останавливает.
        let day = app.spent_today();
        assert_eq!(
            (day.money(), day.plan_tokens, day.counted),
            (from_dollars(3.25), 1000, from_dollars(8.25))
        );
        assert_eq!(app.budget("p"), Some(0));
        assert_eq!(
            (dollars(from_dollars(3.2)), argument(from_dollars(0.25))),
            ("3,20 $".to_owned(), "0.250000".to_owned())
        );
        assert_eq!((from_dollars(-1.0), from_dollars(f64::NAN)), (0, 0));
        drop(app);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
