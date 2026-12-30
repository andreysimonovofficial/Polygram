//! Сколько токенов ушло на ответы: счёт одной сессии и основа для «Потрачено сегодня».

use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;

/// Токены и цена. Цена — миллионные доли доллара по оценке Claude Code.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Usage {
    /// Прочитано впервые.
    pub read: u64,
    /// Прочитано повторно: у новых моделей такие токены дешевле в двадцать раз.
    pub reread: u64,
    pub written: u64,
    #[serde(skip_serializing_if = "is_zero")]
    pub cost: u64,
}

fn is_zero(number: &u64) -> bool {
    *number == 0
}

impl Usage {
    pub(crate) fn tokens(&self) -> u64 {
        self.read
            .saturating_add(self.reread)
            .saturating_add(self.written)
    }

    pub(crate) fn add(&mut self, other: Self) {
        self.read = self.read.saturating_add(other.read);
        self.reread = self.reread.saturating_add(other.reread);
        self.written = self.written.saturating_add(other.written);
        self.cost = self.cost.saturating_add(other.cost);
    }

    fn minus(self, other: Self) -> Self {
        Self {
            read: self.read.saturating_sub(other.read),
            reread: self.reread.saturating_sub(other.reread),
            written: self.written.saturating_sub(other.written),
            cost: self.cost.saturating_sub(other.cost),
        }
    }

    /// Примерная доля цены: написанное дороже прочитанного впятеро, повторное дешевле в двадцать раз.
    fn weight(&self) -> f64 {
        self.read as f64 + self.reread as f64 * 0.05 + self.written as f64 * 5.0
    }

    /// Поля `usage` из ответа модели.
    pub(crate) fn of_answer(usage: &JsonValue) -> Self {
        let number = |name: &str| usage[name].as_u64().unwrap_or_default();
        Self {
            read: number("input_tokens") + number("cache_creation_input_tokens"),
            reread: number("cache_read_input_tokens"),
            written: number("output_tokens"),
            cost: 0,
        }
    }

    /// Итог Claude Code по всем моделям, включая помощников.
    pub(crate) fn of_models(models: &JsonValue) -> Self {
        let mut total = Self::default();
        for model in models
            .as_object()
            .into_iter()
            .flat_map(|models| models.values())
        {
            let number = |name: &str| model[name].as_u64().unwrap_or_default();
            total.add(Self {
                read: number("inputTokens") + number("cacheCreationInputTokens"),
                reread: number("cacheReadInputTokens"),
                written: number("outputTokens"),
                cost: 0,
            });
        }
        total
    }

    /// Расход одного запуска. Продолженная сессия Claude Code называет итог вместе с прежними
    /// ответами, поэтому известное раньше вычитается.
    ///
    /// `before` — итог сессии до запуска: `None` — сессия новая, ноль — она старше счётчика.
    /// `own` — токены главного агента только в этом запуске.
    pub(crate) fn of_run(total: Self, before: Option<Self>, own: Self) -> Self {
        match before {
            None => total,
            Some(before) if before == Self::default() => {
                if own.tokens() == 0 || own.tokens() >= total.tokens() {
                    return total;
                }
                Self {
                    cost: (total.cost as f64 * own.weight() / total.weight()).round() as u64,
                    ..own
                }
            }
            // Прежний расход в итог не вошёл: Claude Code начал счёт заново.
            Some(before)
                if total.tokens() < before.tokens() + own.tokens() || total.cost < before.cost =>
            {
                total
            }
            Some(before) => total.minus(before),
        }
    }
}

/// Счёт сессии чата.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct SessionUsage {
    pub total: Usage,
    /// Последний день работы и расход за него.
    pub day: String,
    pub today: Usage,
    /// Работа по подписке: цены нет.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
    /// Первые ответы сессии старше счётчика.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub partial: bool,
    /// Модель прислала примерное число: так бывает в звонке.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub about: bool,
}

impl SessionUsage {
    pub(crate) fn add(&mut self, usage: Usage, plan: bool, about: bool) {
        let day = today();
        if self.day != day {
            (self.day, self.today) = (day, Usage::default());
        }
        let usage = if plan {
            Usage { cost: 0, ..usage }
        } else {
            usage
        };
        self.total.add(usage);
        self.today.add(usage);
        self.plan = plan;
        self.about |= about;
    }

    /// Расход за сегодня, если сессия началась раньше.
    pub(crate) fn part_of_today(&self) -> Option<Usage> {
        let part = if self.day == today() {
            self.today
        } else {
            Usage::default()
        };
        (part != self.total).then_some(part)
    }
}

pub(crate) fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// «950», «128 тыс.», «2,4 млн».
pub(crate) fn short(tokens: u64) -> String {
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..999_500 => format!("{} тыс.", (tokens + 500) / 1_000),
        _ => {
            let hundredths = (tokens + 5_000) / 10_000;
            let text = format!("{},{:02}", hundredths / 100, hundredths % 100);
            format!("{} млн", text.trim_end_matches('0').trim_end_matches(','))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(read: u64, reread: u64, written: u64, cost: u64) -> Usage {
        Usage {
            read,
            reread,
            written,
            cost,
        }
    }

    /// Числа взяты из настоящих ответов Claude Code: три запуска одной сессии.
    #[test]
    fn continued_session_is_not_counted_twice() {
        let (first, second, third) = (
            usage(3193, 649, 4, 647),
            usage(3237, 4488, 9, 696),
            usage(3281, 8368, 13, 746),
        );
        let own = usage(44, 3880, 4, 0);
        let mut sum = Usage::of_run(first, None, first);
        sum.add(Usage::of_run(second, Some(first), usage(44, 3839, 5, 0)));
        sum.add(Usage::of_run(third, Some(second), own));
        assert_eq!(sum, third);
        // Счёт начат заново: итог и есть расход запуска.
        assert_eq!(
            Usage::of_run(usage(44, 3880, 4, 50), Some(second), own),
            usage(44, 3880, 4, 50)
        );
        // Сессия старше счётчика: прежние ответы в сегодняшний расход не попадают.
        let old = Usage::of_run(third, Some(Usage::default()), own);
        assert!(
            old.tokens() == own.tokens() && old.cost > 0 && old.cost < 100,
            "{old:?}"
        );
        // Прежняя версия на сервере присылает одну цену.
        assert_eq!(
            Usage::of_run(
                usage(0, 0, 0, 90),
                Some(usage(0, 0, 0, 40)),
                Usage::default()
            )
            .cost,
            50
        );
    }

    #[test]
    fn numbers_are_short_and_plan_has_no_price() {
        let shown: Vec<String> = [950, 128_400, 999_600, 2_400_000, 2_345_000]
            .into_iter()
            .map(short)
            .collect();
        assert_eq!(shown, ["950", "128 тыс.", "1 млн", "2,4 млн", "2,35 млн"]);
        let mut session = SessionUsage::default();
        session.add(usage(10, 0, 1, 500), false, false);
        assert_eq!((session.total.cost, session.part_of_today()), (500, None));
        session.add(usage(10, 0, 1, 500), true, false);
        assert_eq!(
            (session.total.cost, session.total.tokens(), session.plan),
            (500, 22, true)
        );
        session.day = "2026-01-01".to_owned();
        assert_eq!(session.part_of_today(), Some(Usage::default()));
        session.add(usage(5, 0, 0, 7), false, false);
        assert_eq!(session.part_of_today(), Some(usage(5, 0, 0, 7)));
    }
}
