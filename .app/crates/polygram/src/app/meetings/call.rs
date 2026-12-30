//! Общий звонок Совещания. Слова участников готовит быстрая модель, а в звонке один на один — Claude. Голоса, микрофон
//! и распознавание речи — помощник `meeting_call.py`: один процесс на весь звонок.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, ChildStdin};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::json;

use super::{talk, LineKind, Part, Round, Turn};
use crate::app::sidebar::model::AGENT_ROOT_ID;
use crate::app::voice::hang_up;
use crate::app::{id::unique_id, persistence, PolygramApp};

/// Одна реплика звучит, вторая готова. Больше вперёд не готовим: человек может перебить.
const AHEAD: usize = 2;
const READ: Duration = Duration::from_millis(80);
/// Тишина, после которой человеку говорят, что ответ готовится, и такая же перед вторым разом.
const SILENCE: Duration = Duration::from_secs(4);
const SILENCE_AGAIN: Duration = Duration::from_secs(10);
const HEARD: &str = "Слышу Вас, сейчас ответим.";
const WAITS: [&str; 2] = [
    "Готовим ответ, ещё несколько секунд.",
    "Ещё немного, ответ уже готовится.",
];
/// Claude думает дольше: о том, что он работает, говорят чаще.
const THINKS: [&str; 5] = [
    "Думаю над ответом.",
    "Ещё думаю, собираю данные.",
    "Работаю над ответом.",
    "Ещё немного.",
    "Ответ большой, договорю чуть позже.",
];
const SILENCE_LONG: Duration = Duration::from_secs(25);
const ALLOW: &str = "Нужно Ваше разрешение, кнопка на экране.";
const FAILED: &str = "Ответить не получилось, причина на экране.";
/// Начало реплики звучит, пока пишется остальное. Короче этого фраза ещё не кончилась.
const FIRST_PHRASE: usize = 30;

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Report {
    pub state: String,
    pub notice: String,
    /// Всё, что человек сказал за звонок.
    pub heard: Vec<String>,
    /// Реплика, которая звучит сейчас.
    pub speaking: String,
    pub done: Vec<String>,
    /// Человек говорит прямо сейчас.
    pub hearing: bool,
    pub level: f32,
    pub voice_level: f32,
}

pub(crate) struct Call {
    pub(crate) id: String,
    child: Option<Child>,
    input: Option<ChildStdin>,
    path: PathBuf,
    pub(crate) report: Report,
    heard: usize,
    /// Реплики, отправленные на озвучивание.
    queue: Vec<Spoken>,
    /// Начало реплики, которое прозвучало раньше остального: номер просьбы и слова.
    begun: Option<(String, String)>,
    /// С какого времени все молчат и сколько раз об ожидании уже сказано.
    silent: Option<Instant>,
    waits: usize,
    /// О разрешении, которого ждёт говорящий, уже сказано.
    asked_to_allow: bool,
    /// Звонок с одним собеседником на Claude.
    direct: bool,
    introduced: BTreeSet<String>,
    pub(crate) muted: bool,
    read: Option<Instant>,
    /// Когда прозвучал последний гудок приложения.
    rung: Option<Instant>,
}

struct Spoken {
    line: String,
    node: String,
    text: String,
    /// Целая реплика участника, а не её начало и не фраза ожидания.
    whole: bool,
}

impl Call {
    pub(super) fn new(
        id: &str,
        child: Option<Child>,
        input: Option<ChildStdin>,
        path: PathBuf,
    ) -> Self {
        Self {
            id: id.to_owned(),
            child,
            input,
            path,
            report: Report {
                state: "starting".to_owned(),
                ..Report::default()
            },
            heard: 0,
            queue: Vec::new(),
            begun: None,
            silent: None,
            waits: 0,
            asked_to_allow: false,
            direct: false,
            introduced: BTreeSet::new(),
            muted: false,
            read: None,
            rung: None,
        }
    }

    /// Пора ли гудеть приложению: пока помощник запускается, своих гудков у него ещё нет.
    pub(super) fn rings(&mut self) -> bool {
        let due = self.report.state == "starting"
            && self
                .rung
                .is_none_or(|rung| rung.elapsed() >= hang_up::RING_EVERY);
        if due {
            self.rung = Some(Instant::now());
        }
        due
    }

    fn send(&mut self, order: serde_json::Value) {
        // Закрытый поток заметит ближайшая проверка процесса.
        if let Some(input) = &mut self.input {
            let _ = writeln!(input, "{order}").and_then(|()| input.flush());
        }
    }

    /// Чей голос звучит и что он говорит.
    pub(crate) fn speaking(&self) -> Option<(&str, &str)> {
        let spoken = self
            .queue
            .iter()
            .find(|spoken| spoken.line == self.report.speaking)?;
        Some((&spoken.node, &spoken.text))
    }

    fn say(&mut self, line: &str, node: &str, voice: &str, text: &str, whole: bool, filler: bool) {
        self.queue.push(Spoken {
            line: line.to_owned(),
            node: node.to_owned(),
            text: text.to_owned(),
            whole,
        });
        self.send(json!({ "say": { "id": line, "voice": voice, "text": text, "filler": filler } }));
        self.silent = None;
    }

    /// Пора ли сказать, что ответ готовится. Больше двух раз за одно ожидание это не повторяется.
    fn wait_phrase(&mut self) -> Option<&'static str> {
        if self.report.state != "listening" || self.report.hearing || !self.queue.is_empty() {
            self.silent = None;
            return None;
        }
        let silent = *self.silent.get_or_insert_with(Instant::now);
        let patience = [SILENCE, SILENCE_AGAIN]
            .get(self.waits)
            .copied()
            .unwrap_or(SILENCE_LONG);
        let phrase = self
            .phrases()
            .get(self.waits)
            .filter(|_| silent.elapsed() >= patience)?;
        self.waits += 1;
        Some(phrase)
    }

    fn phrases(&self) -> &'static [&'static str] {
        if self.direct {
            &THINKS
        } else {
            &WAITS
        }
    }

    #[cfg(test)]
    pub(super) fn spoken(&self) -> Vec<(&str, &str)> {
        self.queue
            .iter()
            .map(|spoken| (spoken.node.as_str(), spoken.text.as_str()))
            .collect()
    }

    /// Проверка ожидания, как будто все молчат уже столько секунд.
    #[cfg(test)]
    pub(super) fn silent_for(&mut self, seconds: u64) -> Option<&'static str> {
        self.queue.clear();
        self.silent = Instant::now().checked_sub(Duration::from_secs(seconds));
        self.wait_phrase()
    }

    /// Как `silent_for`, и фраза считается сказанной; помощник уже слушает.
    #[cfg(test)]
    pub(super) fn say_after(&mut self, seconds: u64) -> Option<&'static str> {
        self.report.state = "listening".to_owned();
        self.silent_for(seconds)
    }

    #[cfg(test)]
    pub(super) fn begin(&mut self, asked: &str, text: &str) {
        self.begun = Some((asked.to_owned(), text.to_owned()));
    }

    fn hush(&mut self) {
        self.queue.clear();
        self.begun = None;
        self.send(json!({ "hush": true }));
    }

    fn poll(&mut self) -> Result<Vec<String>, String> {
        if self.read.is_some_and(|read| read.elapsed() < READ) {
            return Ok(Vec::new());
        }
        self.read = Some(Instant::now());
        // Файл может как раз заменяться: тогда он прочитается в следующий раз.
        if let Some(report) = std::fs::read(&self.path)
            .ok()
            .and_then(|data| serde_json::from_slice::<Report>(&data).ok())
        {
            self.report = report;
        }
        if self.report.state == "error" {
            return Err(self.report.notice.clone());
        }
        if self
            .child
            .as_mut()
            .is_some_and(|child| !matches!(child.try_wait(), Ok(None)))
        {
            return Err("Звонок прервался. Попробуйте ещё раз.".to_owned());
        }
        let done = &self.report.done;
        self.queue.retain(|spoken| !done.contains(&spoken.line));
        let said = self
            .report
            .heard
            .get(self.heard..)
            .unwrap_or_default()
            .to_vec();
        self.heard += said.len();
        Ok(said)
    }

    fn close(mut self) {
        self.input = None;
        if let Some(child) = &mut self.child {
            crate::app::voice::terminate_child(child);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Законченное начало ещё не дописанной реплики: дальше уже начата следующая фраза.
pub(super) fn beginning(partial: &str) -> Option<&str> {
    let ends = partial
        .char_indices()
        .enumerate()
        .filter(|(count, (_, sign))| *count + 1 >= FIRST_PHRASE && ".!?…".contains(*sign));
    let mut ends = ends.map(|(_, (at, sign))| at + sign.len_utf8());
    ends.find(|end| partial[*end..].starts_with(char::is_whitespace))
        .map(|end| &partial[..end])
}

/// Голос не читает знаки разметки.
fn spoken(text: &str) -> String {
    let plain = text
        .replace("**", "")
        .replace(['`', '#', '*'], "")
        .replace("[[", "")
        .replace("]]", "");
    let lines: Vec<&str> = plain
        .lines()
        .map(|line| line.trim().trim_start_matches("- "))
        .filter(|line| !line.is_empty())
        .collect();
    lines.join("\n")
}

impl PolygramApp {
    pub(crate) fn in_meeting_call(&self, id: &str) -> bool {
        self.meetings
            .call
            .as_ref()
            .is_some_and(|call| call.id == id)
    }

    /// Сессия говорит в идущем звонке.
    /// Участник общего звонка отвечает быстрой моделью: остальные не ждут запуска Claude Code.
    pub(crate) fn answers_fast_in_call(&self, node: &str, session: &str) -> bool {
        let call = self.meetings.call.as_ref();
        let meeting = call
            .and_then(|call| self.sidebar.meetings.get(&call.id))
            .filter(|meeting| !meeting.is_direct());
        meeting
            .and_then(|meeting| meeting.seats.get(node))
            .is_some_and(|seat| seat.session == session)
    }

    pub(super) fn introduces(&self, id: &str, node: &str) -> bool {
        self.meetings
            .call
            .as_ref()
            .is_some_and(|call| call.id == id && !call.introduced.contains(node))
    }

    pub(super) fn call_is_ahead(&self, id: &str) -> bool {
        self.meetings.call.as_ref().is_some_and(|call| {
            call.id == id
                && (call.queue.iter().filter(|spoken| spoken.whole).count() >= AHEAD
                    || call.report.hearing)
        })
    }

    pub(super) fn speak_line(&mut self, id: &str, node: &str, line: &str, text: &str) {
        if !self.in_meeting_call(id) {
            return;
        }
        let voice = self.voice_of(node);
        let text = spoken(text);
        if let Some(call) = self.meetings.call.as_mut().filter(|_| !text.is_empty()) {
            call.introduced.insert(node.to_owned());
            call.waits = 0;
            call.say(line, node, voice, &text, true, false);
        }
    }

    /// Первая фраза участника звучит сразу, пока он дописывает остальное.
    pub(super) fn speak_beginning(&mut self, id: &str, turn: &Turn) {
        let begun = |call: &Call| {
            call.begun
                .as_ref()
                .is_some_and(|(asked, _)| *asked == turn.asked)
        };
        if turn.part != Part::Speak
            || !self
                .meetings
                .call
                .as_ref()
                .is_some_and(|call| call.id == id && !call.report.hearing && !begun(call))
        {
            return;
        }
        let name = self.person_name(&turn.node).unwrap_or_default();
        let Some(partial) = self
            .meeting_progress(id)
            .1
            .map(|text| talk::without_name(&text, &name))
        else {
            return;
        };
        let Some(phrase) = beginning(&partial) else {
            return;
        };
        let (voice, text) = (self.voice_of(&turn.node), spoken(phrase));
        if let Some(call) = self.meetings.call.as_mut().filter(|_| !text.is_empty()) {
            call.begun = Some((turn.asked.clone(), phrase.to_owned()));
            call.waits = 0;
            call.say(
                &format!("{}:start", turn.asked),
                &turn.node,
                voice,
                &text,
                false,
                false,
            );
        }
    }

    /// Остаток реплики: её начало уже прозвучало.
    pub(super) fn unspoken<'a>(&self, asked: &str, text: &'a str) -> &'a str {
        let begun = self
            .meetings
            .call
            .as_ref()
            .and_then(|call| call.begun.as_ref())
            .filter(|(turn, _)| turn == asked);
        begun
            .and_then(|(_, start)| text.strip_prefix(start.as_str()))
            .unwrap_or(text)
    }

    /// Кто говорит об ожидании: Поли, без неё ведущий, а без ведущего первый агент.
    fn call_host(&self, id: &str) -> Option<String> {
        let meeting = self.sidebar.meetings.get(id)?;
        let agents: Vec<String> = meeting
            .people()
            .into_iter()
            .filter(|node| self.is_agent(node))
            .collect();
        let host = [AGENT_ROOT_ID, meeting.chair.as_str()]
            .into_iter()
            .find(|node| agents.iter().any(|agent| agent == node));
        host.map(str::to_owned).or_else(|| agents.first().cloned())
    }

    /// Фраза ожидания звучит, но в разговор не записывается.
    fn say_waiting(&mut self, id: &str, text: &str) {
        let Some(host) = self.call_host(id) else {
            return;
        };
        let voice = self.voice_of(&host);
        if let Some(call) = &mut self.meetings.call {
            call.say(&unique_id("wait"), &host, voice, text, false, true);
        }
    }

    /// Собеседник не ответил: в звонке об этом тоже говорят вслух.
    pub(super) fn explain_failure(&mut self, id: &str) {
        if self
            .meetings
            .call
            .as_ref()
            .is_some_and(|call| call.id == id && call.direct)
        {
            self.say_waiting(id, FAILED);
        }
    }

    pub(crate) fn start_meeting_call(&mut self, id: &str) {
        self.meetings.call_error = None;
        self.end_meeting_call();
        self.stop_round(id);
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.archived = false;
        }
        let started = self.voice.start_meeting_helper();
        match started {
            Ok((child, input, path)) => {
                self.voice.meeting_call = true;
                let mut call = Call::new(id, Some(child), Some(input), path);
                if call.rings() {
                    hang_up::ring();
                }
                self.open_meeting_call(id, call);
            }
            Err(error) => self.meetings.call_error = Some((id.to_owned(), error)),
        }
        persistence::save_now(self);
    }

    /// Ведущий открывает разговор сразу, пока остальные готовят представление.
    pub(super) fn open_meeting_call(&mut self, id: &str, mut call: Call) {
        let Some(meeting) = self.sidebar.meetings.get(id).cloned() else {
            return;
        };
        call.direct = meeting.is_direct();
        self.meetings.call = Some(call);
        // Голоса закрепляются все сразу: на экране они видны до первой реплики.
        for node in meeting
            .people()
            .iter()
            .filter(|node| self.is_agent(node))
            .cloned()
            .collect::<Vec<_>>()
        {
            self.voice_of(&node);
        }
        if let Some(voice) = self.call_host(id).map(|host| self.voice_of(&host)) {
            if let Some(call) = &mut self.meetings.call {
                let phrases: Vec<_> = [HEARD]
                    .iter()
                    .filter(|_| !call.direct)
                    .chain(call.phrases())
                    .map(|text| json!({ "voice": voice, "text": text }))
                    .collect();
                call.send(json!({ "prepare": phrases }));
            }
        }
        if let Some(node) = meeting.members.first().filter(|_| meeting.is_direct()) {
            self.greet_directly(id, node);
            return;
        }
        let left = self.agents_of(&meeting);
        if let Some(name) = self
            .person_name(&meeting.chair)
            .filter(|_| self.is_agent(&meeting.chair))
        {
            let text = format!(
                "{name}, веду Совещание «{}». Представьтесь, пожалуйста.",
                meeting.topic
            );
            let line = self.sidebar.meetings.get_mut(id).map(|meeting| {
                meeting.push(
                    &meeting.chair.clone(),
                    &name,
                    LineKind::Speech,
                    text.clone(),
                    Vec::new(),
                )
            });
            self.speak_line(id, &meeting.chair, &line.unwrap_or_default(), &text);
            if let Some(call) = self
                .meetings
                .call
                .as_mut()
                .filter(|_| left.contains(&meeting.chair))
            {
                // Ведущий-участник скажет и своё главное по теме.
                call.introduced.remove(&meeting.chair);
            }
        }
        if let Some(meeting) = self.sidebar.meetings.get_mut(id) {
            meeting.device.clear();
            meeting.round = (!left.is_empty()).then(|| Round {
                left,
                solo: true,
                ..Round::default()
            });
        }
    }

    pub(crate) fn end_meeting_call(&mut self) {
        self.voice.meeting_call = false;
        if let Some(call) = self.meetings.call.take() {
            let id = call.id.clone();
            call.close();
            hang_up::play();
            self.stop_round(&id);
            persistence::save_now(self);
        }
    }

    pub(crate) fn mute_meeting(&mut self) {
        if let Some(call) = &mut self.meetings.call {
            call.muted = !call.muted;
            let muted = call.muted;
            call.send(json!({ "mute": muted }));
        }
    }

    /// Голос замолкает, когда обсуждение остановлено или человек сказал новое.
    pub(super) fn hush_meeting(&mut self, id: &str) {
        if let Some(call) = self.meetings.call.as_mut().filter(|call| call.id == id) {
            call.hush();
        }
    }

    /// Кого назвали в начале фразы: «Продажи, сколько заявок?» спрашивает только их.
    fn addressed(&self, id: &str, said: &str) -> Option<String> {
        let said = said.to_lowercase();
        let meeting = self.sidebar.meetings.get(id)?;
        let named = meeting
            .people()
            .into_iter()
            .filter(|node| self.is_agent(node))
            .filter_map(|node| {
                let name = self.person_name(&node)?.to_lowercase();
                let rest = said.strip_prefix(&name)?;
                (!name.is_empty() && rest.starts_with([',', '.', '!', '?', ':']))
                    .then_some((name.len(), node))
            });
        named.max().map(|(_, node)| node)
    }

    pub(super) fn tick_meeting_call(&mut self) {
        let Some(call) = &mut self.meetings.call else {
            return;
        };
        let id = call.id.clone();
        let said = match call.poll() {
            Ok(said) => said,
            Err(error) => {
                self.meetings.call_error = Some((id, error));
                self.end_meeting_call();
                return;
            }
        };
        if !self.sidebar.meetings.contains_key(&id) {
            self.end_meeting_call();
            return;
        }
        if self.meetings.call.as_mut().is_some_and(Call::rings) {
            hang_up::ring();
        }
        // Следующий помощник загружается заранее, иначе между репликами была бы долгая пауза.
        self.voice.prepare_text_helper();
        let said = said
            .iter()
            .map(|text| text.trim())
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if !said.is_empty() {
            let to = self.addressed(&id, &said);
            self.say_in_meeting(&id, &said, to.as_deref());
            if self
                .sidebar
                .meetings
                .get(&id)
                .is_some_and(|meeting| meeting.round.is_some())
            {
                if let Some(call) = &mut self.meetings.call {
                    call.waits = 0;
                }
                if self.meetings.call.as_ref().is_some_and(|call| !call.direct) {
                    self.say_waiting(&id, HEARD);
                }
            }
        }
        let allow = self
            .sidebar
            .meetings
            .get(&id)
            .is_some_and(|meeting| self.sidebar.meeting_waits(meeting));
        if self
            .meetings
            .call
            .as_mut()
            .is_some_and(|call| allow && !std::mem::replace(&mut call.asked_to_allow, allow))
        {
            self.say_waiting(&id, ALLOW);
        }
        if let Some(call) = self.meetings.call.as_mut().filter(|_| !allow) {
            call.asked_to_allow = false;
        }
        // Пока ждут разрешения человека, обещать скорый ответ нельзя.
        let thinks =
            self.sidebar.meetings.get(&id).is_some_and(|meeting| {
                meeting.round.is_some() && !self.sidebar.meeting_waits(meeting)
            });
        let phrase = self
            .meetings
            .call
            .as_mut()
            .filter(|_| thinks)
            .and_then(Call::wait_phrase);
        if let Some(phrase) = phrase {
            self.say_waiting(&id, phrase);
        }
    }
}
