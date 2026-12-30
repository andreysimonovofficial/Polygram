//! Голосовой ввод: речь становится текстом в поле сообщения. Отправляет его человек.

use std::path::PathBuf;
use std::process::{Child, ChildStdin};
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::{
    config::{ModelProvider, DEFAULT_TEXT_MODEL},
    text_request::{terminate_child, Helper},
    VoiceState,
};

/// Распознавание длинной записи вместе с запасным способом.
const LIMIT: Duration = Duration::from_secs(150);

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DictationStep {
    #[default]
    Off,
    /// Микрофон ещё не включён: говорить рано.
    Starting,
    Listening,
    Writing,
    Completed,
    Error,
}

#[derive(Deserialize)]
struct Report {
    state: DictationStep,
    #[serde(default)]
    text: String,
    #[serde(default)]
    notice: String,
}

pub(super) struct Dictation {
    target_id: String,
    step: DictationStep,
    /// Слова, услышанные до этой секунды.
    words: String,
    child: Option<Child>,
    /// Закрытый ввод означает «Готово».
    input: Option<ChildStdin>,
    report: PathBuf,
    finished: Option<Instant>,
}

impl Dictation {
    fn poll(&mut self) -> Option<Report> {
        let exited = self
            .child
            .as_mut()
            .is_none_or(|child| !matches!(child.try_wait(), Ok(None)));
        let report = std::fs::read(&self.report)
            .ok()
            .and_then(|data| serde_json::from_slice::<Report>(&data).ok());
        if let Some(report) = report {
            if matches!(
                report.state,
                DictationStep::Completed | DictationStep::Error
            ) {
                return Some(report);
            }
            self.step = report.state;
            if !report.text.trim().is_empty() {
                self.words = report.text.trim().to_owned();
            }
            if self.step == DictationStep::Writing {
                self.finished.get_or_insert_with(Instant::now);
            }
        }
        let late = self.finished.is_some_and(|at| at.elapsed() > LIMIT);
        (exited || late).then(|| Report {
            state: DictationStep::Error,
            text: String::new(),
            notice: "Не удалось распознать речь. Попробуйте ещё раз.".to_owned(),
        })
    }

    pub(super) fn stop(mut self) {
        self.input = None;
        if let Some(child) = &mut self.child {
            terminate_child(child);
        }
        let _ = std::fs::remove_file(&self.report);
    }
}

impl VoiceState {
    /// Первое нажатие начинает запись, второе заканчивает.
    pub(crate) fn toggle_dictation(&mut self, target_id: &str) {
        self.dictation_notice = None;
        if let Some(dictation) = &mut self.dictation {
            // Запись для другого чата заканчивается, её слова придут туда, а здесь начнётся своя.
            self.next_dictation = (dictation.target_id != target_id).then(|| target_id.to_owned());
            dictation.input = None;
            dictation.finished.get_or_insert_with(Instant::now);
            return;
        }
        // Микрофон занят разговором.
        if self.active() || self.meeting_call {
            return;
        }
        if let Err(error) = self.start_dictation(target_id) {
            self.dictation_notice = Some((target_id.to_owned(), error));
        }
    }

    fn start_dictation(&mut self, target_id: &str) -> Result<(), String> {
        let report = self.requests_path.join("dictation.json");
        let _ = std::fs::remove_file(&report);
        let config = self.text_config();
        let model = if config.provider == ModelProvider::Gemini {
            config.model.as_str()
        } else {
            DEFAULT_TEXT_MODEL
        };
        let order = serde_json::json!({
            "dictation": report,
            "environment": { "GEMINI_API_KEY": self.gemini_key.trim(), "POLYGRAM_DICTATION_MODEL": model },
        });
        let helper = Helper::ready(self.helper.take(), &self.requests_path)?;
        let (child, input) = helper.assign_and_hold(&order)?;
        self.dictation = Some(Dictation {
            target_id: target_id.to_owned(),
            step: DictationStep::Starting,
            words: String::new(),
            child: Some(child),
            input: Some(input),
            report,
            finished: None,
        });
        Ok(())
    }

    /// Помощник общего звонка: микрофон и голоса. Звонок длится, пока открыт его ввод.
    pub(crate) fn start_meeting_helper(&mut self) -> Result<(Child, ChildStdin, PathBuf), String> {
        if self.gemini_key.trim().is_empty() {
            return Err("Для звонка введите ключ Gemini в настройках Поли.".to_owned());
        }
        if self.active() {
            self.stop();
        }
        if let Some(dictation) = self.dictation.take() {
            dictation.stop();
        }
        self.next_dictation = None;
        let report = self.requests_path.join("meeting.json");
        let _ = std::fs::remove_file(&report);
        let config = self.text_config();
        let model = if config.provider == ModelProvider::Gemini {
            config.model.as_str()
        } else {
            DEFAULT_TEXT_MODEL
        };
        let order = serde_json::json!({
            "meeting": report,
            "environment": {
                "GEMINI_API_KEY": self.gemini_key.trim(),
                "POLYGRAM_DICTATION_MODEL": model,
                "POLYGRAM_GEMINI_LIVE_MODEL": self.live_model(),
            },
        });
        let (child, input) =
            Helper::ready(self.helper.take(), &self.requests_path)?.assign_and_hold(&order)?;
        Ok((child, input, report))
    }

    pub(super) fn tick_dictation(&mut self) {
        let Some(report) = self.dictation.as_mut().and_then(Dictation::poll) else {
            return;
        };
        let Some(dictation) = self.dictation.take() else {
            return;
        };
        let target_id = dictation.target_id.clone();
        // Слова уже были на экране: неудачное уточнение их не стирает.
        let text = if report.text.trim().is_empty() {
            dictation.words.clone()
        } else {
            report.text.trim().to_owned()
        };
        dictation.stop();
        let notice = if text.is_empty() && report.notice.is_empty() {
            "Речи не слышно. Нажмите «Диктовать», дождитесь кнопки «Готово» и говорите.".to_owned()
        } else {
            report.notice
        };
        if !notice.is_empty() {
            self.dictation_notice = Some((target_id.clone(), notice));
        }
        if !text.is_empty() {
            self.dictated.push((target_id, text));
        }
        if let Some(next) = self.next_dictation.take() {
            self.toggle_dictation(&next);
        }
    }

    pub(crate) fn dictating(&self) -> bool {
        self.dictation.is_some()
    }

    pub(super) fn dictation_step(&self, target_id: &str) -> DictationStep {
        match &self.dictation {
            Some(dictation) if dictation.target_id == target_id => match dictation.finished {
                Some(_) => DictationStep::Writing,
                None => dictation.step,
            },
            _ if self.next_dictation.as_deref() == Some(target_id) => DictationStep::Starting,
            _ => DictationStep::Off,
        }
    }

    /// Уже услышанные слова идущей диктовки для этого чата.
    pub(crate) fn dictated_so_far(&self, target_id: &str) -> &str {
        self.dictation
            .as_ref()
            .filter(|dictation| dictation.target_id == target_id)
            .map_or("", |dictation| &dictation.words)
    }

    /// Готовый текст ждёт, пока открыт чат, для которого говорили.
    pub(crate) fn take_dictated(&mut self, target_id: &str) -> Option<String> {
        let index = self
            .dictated
            .iter()
            .position(|(target, _)| target == target_id)?;
        Some(self.dictated.remove(index).1)
    }

    pub(crate) fn close_dictation_notice(&mut self) {
        self.dictation_notice = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str) -> VoiceState {
        let folder =
            std::env::temp_dir().join(format!("polygram-dictation-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let report = folder.join("dictation.json");
        let _ = std::fs::remove_file(&report);
        let mut voice = VoiceState::default();
        voice.requests_path = folder;
        voice.dictation = Some(Dictation {
            target_id: "sales".to_owned(),
            step: DictationStep::Starting,
            words: String::new(),
            child: None,
            input: None,
            report,
            finished: None,
        });
        voice
    }

    fn report(voice: &VoiceState, text: &str) {
        std::fs::write(voice.requests_path.join("dictation.json"), text).unwrap();
    }

    #[test]
    fn text_waits_for_its_own_chat() {
        let mut voice = state("text");
        report(
            &voice,
            r#"{"state":"completed","text":" Проверь остатки. ","notice":""}"#,
        );
        voice.tick_dictation();
        assert!(!voice.dictating());
        assert_eq!(voice.take_dictated("other"), None);
        assert_eq!(
            voice.take_dictated("sales").as_deref(),
            Some("Проверь остатки.")
        );
        assert_eq!(voice.take_dictated("sales"), None);
        assert!(
            !voice.requests_path.join("dictation.json").exists(),
            "сказанное не остаётся на диске"
        );
    }

    #[test]
    fn words_are_seen_while_the_person_speaks() {
        let mut voice = state("words");
        report(&voice, r#"{"state":"listening","text":"проверь остатки"}"#);
        // Помощник жив: записи без процесса закончились бы ошибкой.
        voice.dictation.as_mut().unwrap().poll();
        assert_eq!(
            (
                voice.dictated_so_far("sales"),
                voice.dictated_so_far("other")
            ),
            ("проверь остатки", "")
        );
    }

    #[test]
    fn failure_is_shown_in_the_same_chat() {
        let mut voice = state("error");
        report(
            &voice,
            r#"{"state":"error","notice":"Микрофон недоступен"}"#,
        );
        voice.tick_dictation();
        assert_eq!(
            voice.panel_data("sales", false).dictation_notice,
            "Микрофон недоступен"
        );
        assert_eq!(voice.panel_data("other", false).dictation_notice, "");

        // Помощник закрылся молча: запись не должна висеть вечно.
        let mut voice = state("exit");
        voice.tick_dictation();
        assert!(!voice.dictating());
        assert!(voice
            .panel_data("sales", false)
            .dictation_notice
            .contains("Попробуйте ещё раз"));
    }

    #[test]
    fn no_press_ends_in_silence() {
        let mut voice = state("silence");
        report(&voice, r#"{"state":"completed","text":""}"#);
        voice.tick_dictation();
        assert!(voice
            .panel_data("sales", false)
            .dictation_notice
            .contains("Речи не слышно"));

        let mut voice = state("shown");
        report(&voice, r#"{"state":"listening","text":"проверь остатки"}"#);
        voice.tick_dictation();
        report(&voice, r#"{"state":"completed","text":""}"#);
        voice.tick_dictation();
        assert_eq!(
            voice.take_dictated("sales").as_deref(),
            Some("проверь остатки")
        );
    }

    #[test]
    fn second_press_finishes_and_another_chat_takes_its_turn() {
        let mut voice = state("press");
        assert!(
            !voice.panel_data("other", false).dictation_busy,
            "кнопка нажимается и в другом чате"
        );
        voice.toggle_dictation("other");
        assert_eq!(voice.dictation_step("sales"), DictationStep::Writing);
        assert_eq!(voice.dictation_step("other"), DictationStep::Starting);
        voice.toggle_dictation("sales");
        assert_eq!(voice.dictation_step("sales"), DictationStep::Writing);
        assert_eq!(
            voice.dictation_step("other"),
            DictationStep::Off,
            "передумали"
        );
    }
}
