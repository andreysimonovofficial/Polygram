//! Ответы, которые Поли даёт без модели: готовые вопросы и спрятанный ключ.

use super::change::LIGHTER;
use super::{replies, reply, Ask, Change, Place, Setting, Stage, SAID};
use crate::app::id::unique_id;
use crate::app::sidebar::model::AGENT_ROOT_ID;
use crate::app::sidebar::sessions::SessionStatus;
use crate::app::sidebar::state::{ChatWidget, MessageRole};
use crate::app::{autostart, persistence, PolygramApp};

pub(super) const HELLO: &str =
    "Здравствуйте! Я Поли. Помогу освоиться: покажу нужную кнопку или поменяю настройку.";
const HIDDEN: &str = "Ключ скрыт";
/// Короче ключи не бывают.
const KEY_LENGTH: usize = 24;

const START: &str = "С чего начать?";
const PROCESS: &str = "Как создать процесс?";
const BACKUPS: &str = "Где резервные копии?";
const BACKGROUND: &str = "Сделайте фон карты светлее";
const WINDOWS: &str = "Открывайте Polygram вместе с Windows";
const AUTOPILOT: &str = "Включите автопилот отделу «";

enum Topic {
    Start,
    Process,
    Backups,
    Background,
    Windows,
    Autopilot,
    Undo,
    LightTheme,
    Delete,
}

/// Похоже ли слово на ключ доступа. Ссылки, пути и номера коммитов ключами не считаются.
fn is_key(word: &str) -> bool {
    let word = word.trim_matches(|sign: char| !sign.is_ascii_alphanumeric());
    if word.starts_with("AIza") || word.starts_with("sk-") && word.len() > 12 {
        return true;
    }
    let solid = word.len() >= KEY_LENGTH
        && word
            .bytes()
            .all(|sign| sign.is_ascii_alphanumeric() || sign == b'_' || sign == b'-');
    let mixed = word.bytes().any(|sign| sign.is_ascii_digit())
        && word.bytes().any(|sign| sign.is_ascii_alphabetic());
    let number = word
        .bytes()
        .all(|sign| sign.is_ascii_hexdigit() || sign == b'-')
        && matches!(word.len(), 36 | 40 | 64);
    solid && mixed && !number
}

/// Ключ Claude вставляют в другое поле, поэтому важно, чей он.
fn found_key(text: &str) -> Option<bool> {
    let words = text.split(|sign: char| {
        sign.is_whitespace() || matches!(sign, '=' | '"' | '\'' | ',' | ';' | '«' | '»')
    });
    let word = words
        .filter(|word| !word.contains("://") && !word.contains(['/', '\\']))
        .find(|word| is_key(word))?;
    Some(word.contains("sk-ant"))
}

fn topic(text: &str) -> Option<Topic> {
    let text = text.to_lowercase();
    let has = |part: &str| text.contains(part);
    Some(if has("удал") {
        Topic::Delete
    } else if has("верн") && !has("копи") {
        Topic::Undo
    } else if has("светл") && has("тем") {
        Topic::LightTheme
    } else if has("фон") && has("светл") {
        Topic::Background
    } else if has("автопилот") {
        Topic::Autopilot
    } else if has("копи") {
        Topic::Backups
    } else if has("процесс") && (has("созда") || has("добав") || has("сдела"))
    {
        Topic::Process
    } else if has("windows") || has("виндовс") {
        Topic::Windows
    } else if has("нача") || has("подключ") || has("ключ") {
        Topic::Start
    } else {
        return None;
    })
}

fn exact(text: &str) -> Option<Topic> {
    Some(match text {
        START => Topic::Start,
        PROCESS => Topic::Process,
        BACKUPS => Topic::Backups,
        BACKGROUND => Topic::Background,
        WINDOWS => Topic::Windows,
        _ if text.starts_with(AUTOPILOT) => Topic::Autopilot,
        _ => return None,
    })
}

fn agreed(text: &str) -> Option<bool> {
    let text = text.to_lowercase();
    match text.trim_matches(|sign: char| !sign.is_alphanumeric()) {
        "да" | "да, включить" | "включить" | "включай" | "включайте" | "давай" | "давайте" => {
            Some(true)
        }
        "нет" | "не надо" | "не нужно" => Some(false),
        _ => None,
    }
}

impl PolygramApp {
    /// Готовые вопросы над полем ввода и отметка, что вопрос уже задавали.
    pub(crate) fn guide_questions(&self) -> Vec<(String, bool)> {
        let poly = self
            .sidebar
            .chats
            .get(AGENT_ROOT_ID)
            .map_or(&[][..], Vec::as_slice);
        let shown = self
            .sidebar
            .shown_session(AGENT_ROOT_ID)
            .map(|session| &session.id);
        let last = poly
            .iter()
            .rfind(|message| message.session_id.as_ref() == shown);
        // В разговоре с моделью подсказки не мешают.
        if last.is_some_and(|message| {
            !message
                .event_id
                .as_deref()
                .is_some_and(|event| event.starts_with(SAID))
        }) {
            return Vec::new();
        }
        let mut questions: Vec<String> = [START, PROCESS, BACKUPS, BACKGROUND]
            .map(str::to_owned)
            .into();
        if autostart::available() {
            questions.push(WINDOWS.to_owned());
        }
        if let Some((_, name)) = self.first_department() {
            questions.push(format!("{AUTOPILOT}{name}»"));
        }
        let asked = |text: &String| {
            poly.iter()
                .any(|message| message.role == MessageRole::User && message.text == *text)
        };
        questions
            .into_iter()
            .map(|text| (asked(&text), text))
            .map(|(asked, text)| (text, asked))
            .collect()
    }

    /// Прячет ключ, попавший в сообщение: он не сохраняется и не уходит модели.
    pub(crate) fn hide_key(&mut self, text: &str) -> bool {
        let Some(claude) = found_key(text) else {
            return false;
        };
        self.put_question(HIDDEN);
        let show = vec![reply("Показать поле", Ask::Show(Place::Key { claude }))];
        self.say("Ключ в чат не отправляйте: Я Его скрыла и не сохранила. Для ключа есть отдельное поле.", replies(show));
        true
    }

    /// Отвечает без модели, если вопрос готовый или модели ещё нет.
    pub(crate) fn answer_here(&mut self, text: &str) -> bool {
        if let Some((change, yes)) = self.last_change(Stage::Asked).zip(agreed(text)) {
            self.put_question(text);
            let result = self.answer_change(&change.id, yes);
            self.settle(result);
            return true;
        }
        let topic = match exact(text) {
            Some(topic) => topic,
            None if self.poly_thinks() => return false,
            None => {
                self.put_question(text);
                match topic(text) {
                    Some(topic) => self.answer_topic(topic, text),
                    None => {
                        let show = vec![
                            reply("Показать", Ask::Show(Place::Start)),
                            reply(
                                "Позже",
                                Ask::Nothing("Хорошо, спросите, когда понадобится.".to_owned()),
                            ),
                        ];
                        self.say("Чтобы отвечать на любые вопросы, Мне нужно подключение. Показать, куда нажать?", replies(show));
                    }
                }
                return true;
            }
        };
        self.put_question(text);
        self.answer_topic(topic, text);
        true
    }

    /// Вопрос, который человек выбрал кнопкой.
    pub(super) fn ask_poly(&mut self, text: String) {
        self.answer_here(&text);
        persistence::save_now(self);
    }

    fn put_question(&mut self, text: &str) {
        let event = unique_id(SAID);
        self.sidebar.append_widget_message_once(
            AGENT_ROOT_ID,
            MessageRole::User,
            text.to_owned(),
            event,
            Vec::new(),
        );
        // Модель не отвечает, поэтому работа на этом и кончается, если другой в сессии нет.
        let quiet = self
            .sidebar
            .shown_session(AGENT_ROOT_ID)
            .filter(|session| session.open_cycles.is_empty())
            .map(|session| session.id.clone());
        if let Some(session) = quiet.filter(|_| !self.voice.active()) {
            self.sidebar
                .finish_session(AGENT_ROOT_ID, &session, SessionStatus::Done);
        }
    }

    /// Слова Поли в открытой сессии её чата: ответ стоит рядом с вопросом.
    pub(crate) fn say(&mut self, text: &str, widgets: Vec<ChatWidget>) {
        let Some(session) = self
            .sidebar
            .shown_session(AGENT_ROOT_ID)
            .map(|session| session.id.clone())
        else {
            self.append_agent_chat(AGENT_ROOT_ID, text, SAID, widgets);
            return;
        };
        self.sidebar.append_to_session(
            AGENT_ROOT_ID,
            &session,
            text.to_owned(),
            unique_id(SAID),
            widgets,
        );
        self.reveal_chat();
    }

    fn settle(&mut self, result: Result<(), String>) {
        if let Err(error) = result {
            self.say(&format!("Не получилось: {error}"), Vec::new());
        }
    }

    fn show_and_say(&mut self, text: &str, place: Place) {
        self.say(text, Vec::new());
        let result = self.begin_show(place);
        self.settle(result);
    }

    pub(super) fn tell_change(&mut self, setting: Setting, node: &str, change: Option<Change>) {
        if let Some(change) = change {
            return self.show_change(change);
        }
        let place = Place::Setting {
            setting,
            node: node.to_owned(),
        };
        self.say(
            "Так уже стоит, менять нечего.",
            replies(vec![reply("Показать, где", Ask::Show(place))]),
        );
    }

    fn answer_topic(&mut self, topic: Topic, text: &str) {
        let node = String::new();
        match topic {
            Topic::Start if self.poly_thinks() && self.executor_ready() => {
                let next = vec![reply("Показать", Ask::Show(Place::CreateProcess)), reply("Позже", Ask::Nothing("Хорошо, спросите, когда понадобится.".to_owned()))];
                self.say("Поли и исполнители уже подключены. Дальше создадим первый процесс?", replies(next));
            }
            Topic::Start => self.show_and_say("Начнём с двух подключений: Поли и исполнители. Показываю, куда нажать.", Place::Start),
            Topic::Process => self.show_and_say("Показываю, куда нажать.", Place::CreateProcess),
            Topic::Backups => {
                let ways = vec![reply("Открыть", Ask::Open(Place::Backups)), reply("Показать путь", Ask::Show(Place::Backups))];
                self.say("Резервные копии лежат в настройках, окно сейчас закрыто.", replies(ways));
            }
            Topic::Background if self.canvas.background().is_some_and(|color| color.iter().any(|part| *part > 6)) => {
                let show = reply("Показать, где", Ask::Show(Place::Setting { setting: Setting::MapBackground, node }));
                self.say("Фон уже светлее обычного. Другой цвет можно выбрать в настройках.", replies(vec![show]));
            }
            Topic::Background => {
                let result = self.guide_action(Ask::Change { setting: Setting::MapBackground, node, value: LIGHTER.to_owned() });
                self.settle(result);
            }
            Topic::Windows => match self.propose_change(Setting::Autostart, "", "on") {
                Ok(Some(change)) => self.show_change(change),
                Ok(None) => {
                    let show = reply("Показать, где", Ask::Show(Place::Setting { setting: Setting::Autostart, node }));
                    self.say("Уже включено: Polygram открывается вместе с Windows.", replies(vec![show]));
                }
                Err(error) => self.settle(Err(error)),
            },
            Topic::Autopilot => {
                let lower = text.to_lowercase();
                let named = self.canvas.objects.iter().find(|object| !object.name.is_empty() && lower.contains(&object.name.to_lowercase()));
                let Some(node) = named.map(|object| object.id.clone()).or(self.first_department().map(|(id, _)| id)) else {
                    return self.say("На карте пока нет отделов. Создайте отдел, и Я покажу автопилот.", Vec::new());
                };
                if self.sidebar.node_config(&node).claude.autopilot {
                    self.say("Автопилот у отдела уже включён.", Vec::new());
                } else {
                    self.show_and_say("Автопилот включаете только Вы: с Ним агент не спрашивает разрешений. Показываю, где Он.", Place::Autopilot { node });
                }
            }
            Topic::Undo => match self.last_change(Stage::Done) {
                Some(change) => {
                    let result = self.undo_change(&change.id);
                    self.settle(result);
                }
                None => self.say("Возвращать нечего: настройки не менялись.", Vec::new()),
            },
            Topic::LightTheme => {
                let lighter = Ask::Change { setting: Setting::MapBackground, node, value: LIGHTER.to_owned() };
                let ways = vec![reply("Сделать светлее", lighter), reply("Не надо", Ask::Nothing("Хорошо, ничего не меняю.".to_owned()))];
                self.say("Светлой темы в Polygram нет. Могу сделать светлее фон карты.", replies(ways));
            }
            Topic::Delete => self.say("Удаляете только Вы. На карте нажмите правой кнопкой мыши на карточке и выберите «Удалить».", Vec::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::found_key;

    #[test]
    fn keys_are_recognised_and_ordinary_words_are_not() {
        for text in [
            "AIzaSyExample",
            "вот sk-ant-api03-abc123def",
            "key=abcdefghij1234567890abcd",
            "«sk-proj-0123456789»",
        ] {
            assert!(found_key(text).is_some(), "{text}");
        }
        assert_eq!(found_key("sk-ant-api03-abc123def"), Some(true));
        for text in [
            "Как создать процесс?",
            "https://claude.ai/artifact/Ku7tsWWxh1D2SheySH1KUi1234",
            "8844250a8844250a8844250a8844250a8844250a",
            "810746b3-381a-4cb5-8e45-72ae6cc1b4c8",
            "достопримечательностями1234567890",
            r"C:\Users\name\project-with-a-very-long-name-2026",
            "очень_длинное_имя",
        ] {
            assert_eq!(found_key(text), None, "{text}");
        }
    }
}
