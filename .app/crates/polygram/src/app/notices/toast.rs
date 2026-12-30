//! Всплывающее уведомление Windows через значок в области уведомлений.
//!
//! Значок появляется только на время уведомления. Окно сообщений живёт в своём потоке:
//! нажатие доходит, даже когда главное окно свёрнуто.

use std::sync::{mpsc, Mutex, OnceLock};

use super::{Notice, Place};

pub(super) struct Toaster {
    clicks: mpsc::Receiver<()>,
    shown: Option<Place>,
}

impl Toaster {
    pub(super) fn start(ctx: egui::Context) -> Self {
        let (sender, clicks) = mpsc::channel();
        // Проверки приложения не показывают уведомлений на экране.
        if !cfg!(test) {
            windows::start(move || {
                let _ = sender.send(());
                ctx.request_repaint();
            });
        }
        Self {
            clicks,
            shown: None,
        }
    }

    pub(super) fn show(&mut self, notice: Notice) {
        self.shown = Some(notice.place);
        if !cfg!(test) {
            windows::show(notice.title, notice.text);
        }
    }

    /// Куда ведёт нажатое уведомление.
    pub(super) fn clicked(&mut self) -> Option<Place> {
        self.clicks.try_recv().ok().and_then(|()| self.shown.take())
    }
}

mod windows {
    use super::{Mutex, OnceLock};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    const CALLBACK: u32 = 0x8001;
    const SHOW: u32 = 0x8002;
    const ADD: u32 = 0;
    const MODIFY: u32 = 1;
    const DELETE: u32 = 2;

    type Handler = Box<dyn Fn() + Send>;
    type Procedure = unsafe extern "system" fn(*mut c_void, u32, usize, isize) -> isize;

    #[repr(C)]
    struct Icon {
        size: u32,
        window: *mut c_void,
        id: u32,
        flags: u32,
        callback: u32,
        icon: *mut c_void,
        tip: [u16; 128],
        state: u32,
        state_mask: u32,
        info: [u16; 256],
        version: u32,
        title: [u16; 64],
        info_flags: u32,
        guid: [u32; 4],
        balloon: *mut c_void,
    }

    #[repr(C)]
    struct Class {
        style: u32,
        procedure: Procedure,
        class_extra: i32,
        window_extra: i32,
        instance: *mut c_void,
        icon: *mut c_void,
        cursor: *mut c_void,
        background: *mut c_void,
        menu: *const u16,
        name: *const u16,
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

    #[link(name = "user32")]
    extern "system" {
        fn RegisterClassW(class: *const Class) -> u16;
        fn CreateWindowExW(
            ex: u32,
            class: *const u16,
            name: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: *mut c_void,
            menu: *mut c_void,
            instance: *mut c_void,
            data: *mut c_void,
        ) -> *mut c_void;
        fn DefWindowProcW(window: *mut c_void, message: u32, wparam: usize, lparam: isize)
            -> isize;
        fn GetMessageW(message: *mut Message, window: *mut c_void, first: u32, last: u32) -> i32;
        fn DispatchMessageW(message: *const Message) -> isize;
        fn PostMessageW(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> i32;
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(action: u32, data: *const Icon) -> i32;
        fn ExtractIconW(instance: *mut c_void, file: *const u16, index: u32) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    }

    struct Shared {
        clicked: Handler,
        window: usize,
        next: Option<(String, String)>,
        icon: usize,
        visible: bool,
    }

    static SHARED: OnceLock<Mutex<Shared>> = OnceLock::new();

    fn shared() -> Option<std::sync::MutexGuard<'static, Shared>> {
        SHARED.get().map(|shared| {
            shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        })
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Текст Windows ограничен размером поля и кончается нулём; буква из двух частей не разрывается.
    fn put<const N: usize>(text: &str) -> [u16; N] {
        let mut field = [0; N];
        let mut at = 0;
        for letter in text.chars() {
            let mut pair = [0; 2];
            let part = letter.encode_utf16(&mut pair);
            if at + part.len() >= N {
                break;
            }
            field[at..at + part.len()].copy_from_slice(part);
            at += part.len();
        }
        field
    }

    fn data(window: usize, icon: usize, title: &str, text: &str) -> Icon {
        Icon {
            size: std::mem::size_of::<Icon>() as u32,
            window: window as *mut c_void,
            id: 1,
            // Сообщения, значок, подсказка и текст уведомления.
            flags: 0x1 | 0x2 | 0x4 | 0x10,
            callback: CALLBACK,
            icon: icon as *mut c_void,
            tip: put("Polygram"),
            state: 0,
            state_mask: 0,
            info: put(text),
            version: 0,
            title: put(title),
            // Значок программы; режим «Не беспокоить» соблюдается.
            info_flags: 0x4 | 0x20 | 0x80,
            guid: [0; 4],
            balloon: icon as *mut c_void,
        }
    }

    pub(super) fn start(clicked: impl Fn() + Send + 'static) {
        let state = Shared {
            clicked: Box::new(clicked),
            window: 0,
            next: None,
            icon: 0,
            visible: false,
        };
        if SHARED.set(Mutex::new(state)).is_err() {
            return;
        }
        std::thread::spawn(|| {
            let class = wide("PolygramNotices");
            // SAFETY: строки и структура класса живут до конца вызовов, процедура окна статическая,
            // сообщения окна читает этот же поток.
            unsafe {
                let instance = GetModuleHandleW(null());
                let program = std::env::current_exe()
                    .map(|path| wide(&path.to_string_lossy()))
                    .unwrap_or_else(|_| wide(""));
                let icon = ExtractIconW(instance, program.as_ptr(), 0);
                let data = Class {
                    style: 0,
                    procedure,
                    class_extra: 0,
                    window_extra: 0,
                    instance,
                    icon: null_mut(),
                    cursor: null_mut(),
                    background: null_mut(),
                    menu: null(),
                    name: class.as_ptr(),
                };
                RegisterClassW(&data);
                // Родитель −3: окно только для сообщений, на экране его нет.
                let parent = -3_isize as *mut c_void;
                let window = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    parent,
                    null_mut(),
                    instance,
                    null_mut(),
                );
                if window.is_null() {
                    eprintln!("Окно уведомлений не создано");
                    return;
                }
                if let Some(mut shared) = shared() {
                    shared.window = window as usize;
                    // 1 означает файл без значка.
                    shared.icon = if icon as usize == 1 { 0 } else { icon as usize };
                }
                PostMessageW(window, SHOW, 0, 0);
                let mut message = Message::default();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&message);
                }
            }
        });
    }

    pub(super) fn show(title: String, text: String) {
        let Some(mut shared) = shared() else { return };
        // Пустой текст Windows не показывает.
        shared.next = Some((
            title,
            if text.is_empty() {
                " ".to_owned()
            } else {
                text
            },
        ));
        if shared.window != 0 {
            // SAFETY: окно существует до закрытия программы.
            unsafe { PostMessageW(shared.window as *mut c_void, SHOW, 0, 0) };
        }
    }

    unsafe extern "system" fn procedure(
        window: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
    ) -> isize {
        match message {
            SHOW => {
                let Some(mut shared) = shared() else { return 0 };
                let Some((title, text)) = shared.next.take() else {
                    return 0;
                };
                let data = data(shared.window, shared.icon, &title, &text);
                let action = if shared.visible { MODIFY } else { ADD };
                shared.visible = Shell_NotifyIconW(action, &data) != 0;
                if !shared.visible {
                    eprintln!("Windows не показала уведомление");
                }
                0
            }
            CALLBACK => {
                // Скрыто, истекло время или нажато.
                let event = lparam as u32;
                if [0x403, 0x404, 0x405].contains(&event) {
                    let Some(mut shared) = shared() else { return 0 };
                    // При смене текста Windows сообщает и о прежнем уведомлении: новое ещё ждёт.
                    if shared.next.is_none() && shared.visible {
                        Shell_NotifyIconW(DELETE, &data(shared.window, shared.icon, "", ""));
                        shared.visible = false;
                    }
                    if event == 0x405 {
                        (shared.clicked)();
                    }
                }
                0
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn long_text_is_cut_at_a_whole_letter() {
            let field: [u16; 4] = put("аб😀");
            assert_eq!(field, [0x430, 0x431, 0, 0]);
            assert_eq!(std::mem::size_of::<Icon>(), 976);
        }

        /// Показывает настоящее уведомление на несколько секунд: только вручную.
        #[test]
        #[ignore]
        fn real_notice_is_accepted_by_windows() {
            start(|| println!("нажато"));
            show(
                "Новый ответ: проверка".to_owned(),
                "Так выглядят уведомления Polygram".to_owned(),
            );
            std::thread::sleep(std::time::Duration::from_secs(4));
            let shared = shared().unwrap();
            assert!(shared.visible, "значок не принят");
            // SAFETY: убирает значок, который добавила эта же проверка.
            unsafe { Shell_NotifyIconW(DELETE, &data(shared.window, shared.icon, "", "")) };
        }
    }
}
