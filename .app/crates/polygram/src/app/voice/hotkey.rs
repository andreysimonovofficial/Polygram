//! Клавиша быстрого звонка Поли: работает из любой программы.
//!
//! Windows сообщает о каждом нажатии, но здесь запоминаются только клавиши, которые удерживают
//! сейчас. Ни на диск, ни в журнал нажатия не попадают.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const FILE: &str = "hotkey.json";
/// Дольше этого клавишу удерживают ради сочетания, а не нажимают.
const TAP: Duration = Duration::from_millis(350);
/// Пауза между двумя нажатиями.
const GAP: Duration = Duration::from_millis(350);
const ESCAPE: u32 = 0x1B;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Win,
}

impl Modifier {
    const ALL: [Self; 4] = [Self::Ctrl, Self::Alt, Self::Shift, Self::Win];

    fn of(key: u32) -> Option<Self> {
        Some(match key {
            0x11 | 0xA2 | 0xA3 => Self::Ctrl,
            0x12 | 0xA4 | 0xA5 => Self::Alt,
            0x10 | 0xA0 | 0xA1 => Self::Shift,
            0x5B | 0x5C => Self::Win,
            _ => return None,
        })
    }

    fn key(self) -> u32 {
        match self {
            Self::Ctrl => 0x11,
            Self::Alt => 0x12,
            Self::Shift => 0x10,
            Self::Win => 0x5B,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Ctrl => "Ctrl",
            Self::Alt => "Alt",
            Self::Shift => "Shift",
            Self::Win => "Win",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Hotkey {
    /// До 0.1.15 клавиша выключалась сама, когда выбрать новую не получалось. Прежнее «off»
    /// поэтому не читается, и возвращается двойной Ctrl.
    #[serde(rename = "turned_off")]
    Off,
    Double(Modifier),
    Combination {
        modifiers: Vec<Modifier>,
        key: u32,
    },
}

impl Default for Hotkey {
    fn default() -> Self {
        Self::Double(Modifier::Ctrl)
    }
}

impl Hotkey {
    pub(crate) fn title(&self) -> String {
        match self {
            Self::Off => "Выключена".to_owned(),
            Self::Double(modifier) => format!("Двойной {}", modifier.title()),
            Self::Combination { modifiers, key } => {
                let held = modifiers.iter().map(|modifier| modifier.title().to_owned());
                held.chain(key_title(*key)).collect::<Vec<_>>().join(" + ")
            }
        }
    }

    fn load() -> Self {
        std::fs::read(FILE)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    fn save(&self) -> Result<(), String> {
        let data = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        std::fs::write(FILE, data).map_err(|error| format!("Клавиша не сохранена: {error}"))
    }
}

fn key_title(key: u32) -> Option<String> {
    match key {
        0x20 => Some("Пробел".to_owned()),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(key).map(String::from),
        0x70..=0x87 => Some(format!("F{}", key - 0x6F)),
        _ => None,
    }
}

/// Код Windows клавиши, которую видит окно. Остальные клавиши сочетанию не подходят.
fn window_key(key: egui::Key) -> Option<u32> {
    let name = key.name();
    if let Some(number) = name
        .strip_prefix('F')
        .and_then(|number| number.parse::<u32>().ok())
    {
        return Some(0x6F + number).filter(|key| *key <= 0x87);
    }
    match key {
        egui::Key::Escape => Some(ESCAPE),
        egui::Key::Space => Some(0x20),
        _ => name
            .bytes()
            .next()
            .filter(|sign| name.len() == 1 && sign.is_ascii_alphanumeric())
            .map(u32::from),
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Heard {
    Pressed,
    Chosen(Hotkey),
    Cancelled,
}

/// Узнаёт клавишу по потоку нажатий и отпусканий.
#[derive(Default)]
struct Detector {
    hotkey: Option<Hotkey>,
    choosing: bool,
    held: Vec<Modifier>,
    /// Нажатая сейчас клавиша-модификатор, если с ней не нажали ничего другого.
    alone: Option<(Modifier, Instant)>,
    /// Первое из двух нажатий.
    first: Option<(Modifier, Instant)>,
    /// Клавиша сработавшего сочетания: её повторы и отпускание другим программам не нужны.
    swallowed: Option<u32>,
}

impl Detector {
    /// Второе значение — забрать ли нажатие у других программ.
    fn feed(&mut self, key: u32, down: bool, now: Instant) -> (Option<Heard>, bool) {
        let Some(modifier) = Modifier::of(key) else {
            return self.ordinary(key, down);
        };
        if !down {
            self.held.retain(|held| *held != modifier);
            let tapped = self
                .alone
                .take()
                .is_some_and(|(held, since)| held == modifier && now - since <= TAP);
            if !tapped {
                self.first = None;
                return (None, false);
            }
            let second = self
                .first
                .take()
                .is_some_and(|(first, at)| first == modifier && now - at <= GAP + TAP);
            if !second {
                self.first = Some((modifier, now));
                return (None, false);
            }
            if self.choosing {
                return (Some(self.choose(Hotkey::Double(modifier))), false);
            }
            return (
                (self.hotkey == Some(Hotkey::Double(modifier))).then_some(Heard::Pressed),
                false,
            );
        }
        // Удерживаемая клавиша повторяется сама.
        if !self.held.contains(&modifier) {
            self.alone = self.held.is_empty().then_some((modifier, now));
            if self
                .first
                .is_some_and(|(first, at)| first != modifier || now - at > GAP)
            {
                self.first = None;
            }
            self.held.push(modifier);
        }
        (None, false)
    }

    fn ordinary(&mut self, key: u32, down: bool) -> (Option<Heard>, bool) {
        if self.swallowed == Some(key) {
            if !down {
                self.swallowed = None;
            }
            return (None, true);
        }
        if !down {
            return (None, false);
        }
        self.alone = None;
        self.first = None;
        if self.choosing && key == ESCAPE {
            self.choosing = false;
            self.swallowed = Some(key);
            return (Some(Heard::Cancelled), true);
        }
        let modifiers: Vec<Modifier> = Modifier::ALL
            .into_iter()
            .filter(|modifier| self.held.contains(modifier))
            .collect();
        let pressed = Hotkey::Combination { modifiers, key };
        if self.choosing && suitable(&pressed) {
            self.swallowed = Some(key);
            return (Some(self.choose(pressed)), true);
        }
        if !self.choosing && self.hotkey.as_ref() == Some(&pressed) {
            self.swallowed = Some(key);
            return (Some(Heard::Pressed), true);
        }
        (None, false)
    }

    fn choose(&mut self, hotkey: Hotkey) -> Heard {
        self.choosing = false;
        self.hotkey = Some(hotkey.clone());
        Heard::Chosen(hotkey)
    }
}

/// Буква без Ctrl, Alt или Win мешала бы печатать.
fn suitable(hotkey: &Hotkey) -> bool {
    let Hotkey::Combination { modifiers, key } = hotkey else {
        return true;
    };
    let function = (0x70..=0x87).contains(key);
    key_title(*key).is_some()
        && (function
            || modifiers
                .iter()
                .any(|modifier| *modifier != Modifier::Shift))
}

/// Клавиша быстрого звонка этого компьютера.
#[derive(Default)]
pub(crate) struct QuickCall {
    pub(crate) hotkey: Hotkey,
    pub(crate) choosing: bool,
    pub(crate) notice: String,
    heard: Option<Receiver<Heard>>,
    window: Option<egui::Context>,
    /// Клавиши-модификаторы, которые видело окно в прошлом кадре.
    seen: Vec<Modifier>,
}

impl QuickCall {
    /// Включается только в настоящем окне: проверки клавиатуру не слушают.
    pub(super) fn start(&mut self, ctx: &egui::Context) {
        self.hotkey = Hotkey::load();
        let (sender, heard) = channel();
        match keyboard::listen(self.hotkey.clone(), sender, ctx.clone()) {
            Ok(()) => (self.heard, self.window) = (Some(heard), Some(ctx.clone())),
            Err(error) => self.notice = error,
        }
    }

    /// Клавиша работает, поэтому Поли стоит держать загруженной.
    pub(super) fn ready(&self) -> bool {
        self.heard.is_some() && self.hotkey != Hotkey::Off
    }

    pub(crate) fn choose(&mut self, choosing: bool) {
        self.choosing = choosing;
        self.notice.clear();
        keyboard::choose(choosing);
    }

    /// Возвращает двойной Ctrl.
    pub(crate) fn reset(&mut self) {
        self.change(Hotkey::default());
    }

    pub(crate) fn turn_off(&mut self) {
        self.change(Hotkey::Off);
    }

    pub(crate) fn change(&mut self, hotkey: Hotkey) {
        self.choose(false);
        self.set(hotkey.clone());
        keyboard::set(hotkey);
    }

    fn set(&mut self, hotkey: Hotkey) {
        self.hotkey = hotkey;
        self.notice = self.hotkey.save().err().unwrap_or_default();
    }

    /// Нажатия, которые получило само окно Polygram: они нужны, если Windows их не сообщила.
    fn hear_window(&mut self, ctx: &egui::Context) {
        let (now, keys) = ctx.input(|input| {
            let held = [
                (input.modifiers.ctrl, Modifier::Ctrl),
                (input.modifiers.alt, Modifier::Alt),
                (input.modifiers.shift, Modifier::Shift),
            ];
            let now: Vec<Modifier> = held
                .into_iter()
                .filter_map(|(held, modifier)| held.then_some(modifier))
                .collect();
            let keys: Vec<(u32, bool)> = input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key { key, pressed, .. } => Some((window_key(*key)?, *pressed)),
                    _ => None,
                })
                .collect();
            (now, keys)
        });
        let before = std::mem::replace(&mut self.seen, now.clone());
        let pressed = now
            .iter()
            .filter(|modifier| !before.contains(modifier))
            .map(|modifier| (modifier.key(), true));
        let released = before
            .iter()
            .filter(|modifier| !now.contains(modifier))
            .map(|modifier| (modifier.key(), false));
        for (key, down) in pressed.chain(keys).chain(released) {
            keyboard::from_window(key, down);
        }
    }

    /// `true` — человек нажал клавишу звонка.
    pub(super) fn pressed(&mut self) -> bool {
        if let Some(ctx) = self.window.clone() {
            self.hear_window(&ctx);
        }
        let heard: Vec<Heard> = self
            .heard
            .iter()
            .flat_map(|heard| heard.try_iter())
            .collect();
        let mut pressed = false;
        for event in heard {
            match event {
                Heard::Pressed => pressed = true,
                Heard::Cancelled => self.choosing = false,
                Heard::Chosen(hotkey) => {
                    self.choosing = false;
                    self.set(hotkey);
                }
            }
        }
        pressed
    }
}

static KEYBOARD: Mutex<Option<Listener>> = Mutex::new(None);

struct Listener {
    detector: Detector,
    /// Когда Windows в последний раз сообщила о нажатии: тогда окно не повторяет его.
    #[cfg(windows)]
    heard_at: Option<Instant>,
    sender: Sender<Heard>,
    ctx: egui::Context,
}

#[cfg(windows)]
mod keyboard {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use super::{Detector, Heard, Hotkey, Listener, Sender, KEYBOARD};

    const WH_KEYBOARD_LL: i32 = 13;
    const KEY_UP: u32 = 0x80;
    /// Нажатие создала программа, а не человек.
    const INJECTED: u32 = 0x10;
    /// Столько нажатие идёт от Windows до кадра окна даже при медленной отрисовке.
    const SAME_PRESS: Duration = Duration::from_millis(700);

    #[repr(C)]
    struct RawDevice {
        page: u16,
        usage: u16,
        flags: u32,
        target: *mut c_void,
    }

    #[repr(C)]
    struct KeyEvent {
        key: u32,
        scan: u32,
        flags: u32,
        time: u32,
        extra: usize,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Message {
        window: usize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        point: [i32; 2],
        private: u32,
    }

    type Hook = unsafe extern "system" fn(i32, usize, isize) -> isize;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowsHookExW(
            kind: i32,
            call: Hook,
            module: *mut c_void,
            thread: u32,
        ) -> *mut c_void;
        fn CallNextHookEx(hook: *mut c_void, code: i32, wparam: usize, lparam: isize) -> isize;
        fn RegisterRawInputDevices(devices: *const RawDevice, count: u32, size: u32) -> i32;
        fn GetMessageW(message: *mut Message, window: *mut c_void, first: u32, last: u32) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    pub(super) fn listen(
        hotkey: Hotkey,
        sender: Sender<Heard>,
        ctx: egui::Context,
    ) -> Result<(), String> {
        *lock() = Some(Listener {
            detector: Detector {
                hotkey: Some(hotkey),
                ..Default::default()
            },
            heard_at: None,
            sender,
            ctx,
        });
        // Окно подписано на «сырую» клавиатуру, и Windows, пока оно открыто поверх других, не вызывает
        // обработчик своей же программы. Набору текста подписка не нужна.
        let raw = RawDevice {
            page: 1,
            usage: 6,
            flags: 1,
            target: std::ptr::null_mut(),
        };
        // SAFETY: одна запись верного размера; отказ означает, что подписки не было.
        unsafe { RegisterRawInputDevices(&raw, 1, std::mem::size_of::<RawDevice>() as u32) };
        let (started, result) = std::sync::mpsc::channel();
        // Windows вызывает обработчик в потоке, который его поставил, поэтому поток отдельный:
        // занятое окно не задержит клавиатуру.
        std::thread::spawn(move || {
            // SAFETY: обработчик статический, поток живёт до закрытия программы и читает сообщения.
            unsafe {
                let hook =
                    SetWindowsHookExW(WH_KEYBOARD_LL, heard, GetModuleHandleW(std::ptr::null()), 0);
                let _ = started.send(!hook.is_null());
                let mut message = Message::default();
                while !hook.is_null() && GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                }
            }
        });
        match result.recv() {
            Ok(true) => Ok(()),
            _ => Err("Windows не разрешила клавишу быстрого звонка.".to_owned()),
        }
    }

    fn lock() -> std::sync::MutexGuard<'static, Option<Listener>> {
        KEYBOARD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn choose(choosing: bool) {
        if let Some(listener) = lock().as_mut() {
            listener.detector.choosing = choosing;
        }
    }

    pub(super) fn set(hotkey: Hotkey) {
        if let Some(listener) = lock().as_mut() {
            listener.detector.hotkey = Some(hotkey);
        }
    }

    unsafe extern "system" fn heard(code: i32, wparam: usize, lparam: isize) -> isize {
        if code == 0 && lparam != 0 {
            // SAFETY: при нулевом коде Windows передаёт структуру KBDLLHOOKSTRUCT.
            let event = &*(lparam as *const KeyEvent);
            if event.flags & INJECTED == 0 && take(event.key, event.flags & KEY_UP == 0) {
                return 1;
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    pub(super) fn from_window(key: u32, down: bool) {
        feed(key, down, false);
    }

    fn take(key: u32, down: bool) -> bool {
        feed(key, down, true)
    }

    fn feed(key: u32, down: bool, from_windows: bool) -> bool {
        let mut listener = lock();
        let Some(listener) = listener.as_mut() else {
            return false;
        };
        if from_windows {
            listener.heard_at = Some(Instant::now());
        } else if listener
            .heard_at
            .is_some_and(|at| at.elapsed() < SAME_PRESS)
        {
            return false;
        }
        let (event, taken) = listener.detector.feed(key, down, Instant::now());
        if let Some(event) = event {
            let _ = listener.sender.send(event);
            listener.ctx.request_repaint();
        }
        taken
    }
}

#[cfg(not(windows))]
mod keyboard {
    use super::{Heard, Hotkey, Sender};

    pub(super) fn listen(_: Hotkey, _: Sender<Heard>, _: egui::Context) -> Result<(), String> {
        Err("Клавиша быстрого звонка пока работает только в Windows.".to_owned())
    }

    pub(super) fn choose(_: bool) {}

    pub(super) fn from_window(_: u32, _: bool) {}

    pub(super) fn set(_: Hotkey) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT_CTRL: u32 = 0xA2;
    const LEFT_ALT: u32 = 0xA4;
    const C: u32 = 0x43;

    struct Keys {
        detector: Detector,
        now: Instant,
    }

    impl Keys {
        fn new(hotkey: Hotkey) -> Self {
            Self {
                detector: Detector {
                    hotkey: Some(hotkey),
                    ..Default::default()
                },
                now: Instant::now(),
            }
        }

        fn press(&mut self, after: u64, key: u32, down: bool) -> (Option<Heard>, bool) {
            self.now += Duration::from_millis(after);
            self.detector.feed(key, down, self.now)
        }

        fn tap(&mut self, after: u64, key: u32) -> Option<Heard> {
            assert_eq!(self.press(after, key, true).0, None);
            self.press(60, key, false).0
        }
    }

    #[test]
    fn two_quick_taps_call_and_ordinary_work_with_ctrl_does_not() {
        let mut keys = Keys::new(Hotkey::default());
        assert_eq!(keys.tap(0, LEFT_CTRL), None);
        assert_eq!(keys.tap(100, LEFT_CTRL), Some(Heard::Pressed));
        // Третье нажатие подряд начинает счёт заново.
        assert_eq!(keys.tap(100, LEFT_CTRL), None);

        // Медленно.
        assert_eq!(keys.tap(2000, LEFT_CTRL), None);
        assert_eq!(keys.tap(900, LEFT_CTRL), None);

        // Ctrl+C дважды, как при копировании.
        for _ in 0..2 {
            keys.press(1000, LEFT_CTRL, true);
            keys.press(20, C, true);
            keys.press(20, C, false);
            assert_eq!(keys.press(20, LEFT_CTRL, false).0, None);
        }
        // Долгое удержание с повторами.
        keys.press(1000, LEFT_CTRL, true);
        for _ in 0..20 {
            keys.press(30, LEFT_CTRL, true);
        }
        assert_eq!(keys.press(30, LEFT_CTRL, false).0, None);
        assert_eq!(keys.tap(50, LEFT_CTRL), None);
        // Буква между нажатиями.
        assert_eq!(keys.tap(2000, LEFT_CTRL), None);
        keys.press(20, C, true);
        keys.press(20, C, false);
        assert_eq!(keys.tap(20, LEFT_CTRL), None);
    }

    #[test]
    fn the_person_chooses_another_key() {
        let mut keys = Keys::new(Hotkey::default());
        keys.detector.choosing = true;
        // Одна буква не подходит и печатается как обычно.
        assert_eq!(keys.press(0, C, true), (None, false));
        keys.press(10, C, false);
        keys.press(10, LEFT_CTRL, true);
        keys.press(10, LEFT_ALT, true);
        let chosen = Hotkey::Combination {
            modifiers: vec![Modifier::Ctrl, Modifier::Alt],
            key: C,
        };
        assert_eq!(
            keys.press(10, C, true),
            (Some(Heard::Chosen(chosen.clone())), true)
        );
        assert_eq!(chosen.title(), "Ctrl + Alt + C");
        // Удержание не звонит много раз, буква в другую программу не попадает.
        assert_eq!(keys.press(30, C, true), (None, true));
        assert_eq!(keys.press(30, C, false), (None, true));
        assert_eq!(keys.press(30, C, true), (Some(Heard::Pressed), true));

        keys.detector.choosing = true;
        keys.press(10, C, false);
        assert_eq!(keys.press(10, ESCAPE, true), (Some(Heard::Cancelled), true));
        assert_eq!(keys.detector.hotkey, Some(chosen));
    }

    #[test]
    fn the_window_knows_the_same_keys() {
        for (key, code) in [
            (egui::Key::C, Some(C)),
            (egui::Key::Num7, Some(0x37)),
            (egui::Key::F8, Some(0x77)),
            (egui::Key::Escape, Some(ESCAPE)),
            (egui::Key::Space, Some(0x20)),
            (egui::Key::Enter, None),
        ] {
            assert_eq!(window_key(key), code, "{key:?}");
        }
        assert!(Modifier::ALL
            .into_iter()
            .all(|modifier| Modifier::of(modifier.key()) == Some(modifier)));
        assert!(
            serde_json::from_str::<Hotkey>("\"off\"").is_err(),
            "прежнее «выключена» возвращает двойной Ctrl"
        );
    }

    #[test]
    fn the_choice_is_readable_after_restart() {
        for hotkey in [
            Hotkey::Off,
            Hotkey::default(),
            Hotkey::Combination {
                modifiers: Vec::new(),
                key: 0x77,
            },
        ] {
            let saved = serde_json::to_string(&hotkey).unwrap();
            assert_eq!(serde_json::from_str::<Hotkey>(&saved).unwrap(), hotkey);
        }
        assert_eq!(
            Hotkey::Combination {
                modifiers: Vec::new(),
                key: 0x77
            }
            .title(),
            "F8"
        );
        assert_eq!(Hotkey::default().title(), "Двойной Ctrl");
    }
}
