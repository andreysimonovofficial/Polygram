//! Выбор графики: окно должно открыться без знаний о драйверах.
//!
//! Старый драйвер может не вернуть ошибку, а зависнуть навсегда. Поэтому за первым
//! кадром следит отдельный поток: если кадра нет, Polygram перезапускает сам себя со
//! следующим способом. Решение описано в `docs/DECISIONS/ADR-011-graphics-fallback.md`.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui_wgpu::WgpuSetup;
use eframe::wgpu;

/// Сколько ждать первых кадров, прежде чем сменить способ.
const FIRST_FRAME_TIMEOUT: Duration = Duration::from_secs(20);
/// Второй кадр начинается, только когда первый уже показан.
const FRAMES_TO_TRUST: u32 = 2;
const ARGUMENT: &str = "--graphics=";
const LOG: &str = "logs/graphics.log";
/// Способ, который сработал после сбоя: следующий запуск начинается сразу с него.
const CHOICE: &str = "logs/graphics.txt";

static FRAMES: AtomicU32 = AtomicU32::new(0);

/// Способ рисования окна, от самого совместимого к запасным.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    /// OpenGL: работает и там, где DirectX 12 и Vulkan зависают.
    OpenGl,
    /// DirectX 12 на энергосберегающей видеокарте.
    DirectX,
    /// DirectX 12 на процессоре, без драйвера видеокарты.
    Software,
}

impl Mode {
    const ALL: [Self; 3] = [Self::OpenGl, Self::DirectX, Self::Software];

    fn name(self) -> &'static str {
        match self {
            Self::OpenGl => "opengl",
            Self::DirectX => "directx",
            Self::Software => "software",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    fn next(self) -> Option<Self> {
        let index = Self::ALL.iter().position(|mode| *mode == self)?;
        Self::ALL.get(index + 1).copied()
    }

    fn apply(self, options: &mut eframe::NativeOptions) {
        let WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup else {
            return;
        };
        setup.instance_descriptor.backends = match self {
            Self::OpenGl => wgpu::Backends::GL,
            Self::DirectX | Self::Software => wgpu::Backends::DX12,
        };
        setup.power_preference = wgpu::PowerPreference::LowPower;
        if self == Self::Software {
            setup.native_adapter_selector = Some(Arc::new(|adapters, _| {
                adapters
                    .iter()
                    .find(|adapter| adapter.get_info().device_type == wgpu::DeviceType::Cpu)
                    .cloned()
                    .ok_or_else(|| "в Windows нет программной графики".to_owned())
            }));
        }
    }
}

/// Отмечает кадр окна. Вызывается в начале каждого кадра.
pub fn frame_started(ctx: &egui::Context) {
    if FRAMES.load(Ordering::Relaxed) < FRAMES_TO_TRUST {
        FRAMES.fetch_add(1, Ordering::Relaxed);
        ctx.request_repaint();
    }
}

fn window_works() -> bool {
    FRAMES.load(Ordering::Relaxed) >= FRAMES_TO_TRUST
}

/// Открывает окно и при сбое графики переходит к следующему способу.
pub fn run(
    mut options: eframe::NativeOptions,
    create: impl FnOnce(&eframe::CreationContext<'_>) -> Box<dyn eframe::App>,
) -> eframe::Result {
    // Явный выбор через переменную wgpu важнее: им пользуются для диагностики.
    let mode = if cfg!(windows) && std::env::var_os("WGPU_BACKEND").is_none() {
        Some(starting_mode())
    } else {
        None
    };
    if let Some(mode) = mode {
        mode.apply(&mut options);
        watch(mode);
    }
    // Библиотека графики о части сбоев сообщает паникой, а не ошибкой.
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        eframe::run_native(
            "Polygram",
            options,
            Box::new(|cc| {
                #[cfg(debug_assertions)]
                simulate_failure(mode);
                Ok(create(cc))
            }),
        )
    }));
    let reason = match &result {
        Ok(Ok(())) => return Ok(()),
        Ok(Err(error)) => error.to_string(),
        Err(_) => "внутренняя ошибка графики".to_owned(),
    };
    if !window_works() {
        if let Some(mode) = mode {
            fall_back(mode, &reason);
        }
    }
    match result {
        Ok(result) => result,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

fn starting_mode() -> Mode {
    argument(std::env::args()).or_else(|| saved(Path::new(CHOICE))).unwrap_or(Mode::OpenGl)
}

fn argument(arguments: impl Iterator<Item = String>) -> Option<Mode> {
    arguments.filter_map(|argument| Mode::parse(argument.strip_prefix(ARGUMENT)?)).last()
}

/// Выбор действует до смены версии: в новой способы проверяются заново.
fn saved(path: &Path) -> Option<Mode> {
    let text = std::fs::read_to_string(path).ok()?;
    let (version, name) = text.trim().split_once(' ')?;
    (version == env!("CARGO_PKG_VERSION")).then(|| Mode::parse(name))?
}

fn save(path: &Path, mode: Mode) {
    if saved(path).unwrap_or(Mode::OpenGl) != mode {
        let _ = std::fs::create_dir_all("logs");
        let _ = std::fs::write(path, format!("{} {}", env!("CARGO_PKG_VERSION"), mode.name()));
    }
}

fn watch(mode: Mode) {
    std::thread::spawn(move || {
        let started = Instant::now();
        while started.elapsed() < FIRST_FRAME_TIMEOUT {
            if window_works() {
                save(Path::new(CHOICE), mode);
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        fall_back(mode, "окно не появилось за 20 секунд");
    });
}

/// Запускает Polygram со следующим способом или объясняет, что способов не осталось.
fn fall_back(mode: Mode, reason: &str) {
    note(&format!("{}: {reason}", mode.name()));
    let Some(next) = mode.next() else {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Polygram")
            .set_description(format!(
                "Не удалось открыть окно: {reason}.\nПодробности: {}",
                std::path::absolute(LOG).unwrap_or_else(|_| LOG.into()).display()
            ))
            .show();
        stop();
    };
    let started = std::env::current_exe().and_then(|executable| {
        std::process::Command::new(executable)
            .args(std::env::args_os().skip(1))
            .arg(format!("{ARGUMENT}{}", next.name()))
            .spawn()
    });
    match started {
        Ok(_) => stop(),
        Err(error) => note(&format!("перезапуск не удался: {error}")),
    }
}

/// Завершает процесс сразу: обычный выход ждал бы зависший драйвер.
fn stop() -> ! {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
            fn TerminateProcess(process: *mut std::ffi::c_void, code: u32) -> i32;
        }
        // SAFETY: обе функции без условий, псевдодескриптор своего процесса всегда верен.
        unsafe {
            TerminateProcess(GetCurrentProcess(), 0);
        }
    }
    std::process::exit(0)
}

fn note(text: &str) {
    eprintln!("Графика: {text}");
    let _ = std::fs::create_dir_all("logs");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(LOG) {
        let _ = writeln!(file, "{} {} {text}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), env!("CARGO_PKG_VERSION"));
    }
}

/// Только в отладочной сборке: `POLYGRAM_TEST_GRAPHICS=opengl:hang,directx:panic`.
#[cfg(debug_assertions)]
fn simulate_failure(mode: Option<Mode>) {
    let (Some(mode), Ok(plan)) = (mode, std::env::var("POLYGRAM_TEST_GRAPHICS")) else {
        return;
    };
    for step in plan.split(',') {
        match step.split_once(':') {
            Some((name, "hang")) if name == mode.name() => loop {
                std::thread::sleep(Duration::from_secs(1));
            },
            Some((name, "panic")) if name == mode.name() => panic!("проверка сбоя графики"),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_go_from_opengl_to_software_and_stop() {
        assert_eq!(Mode::OpenGl.next(), Some(Mode::DirectX));
        assert_eq!(Mode::DirectX.next(), Some(Mode::Software));
        assert_eq!(Mode::Software.next(), None);
    }

    #[test]
    fn last_graphics_argument_wins() {
        let arguments = ["polygram.exe", "--graphics=directx", "--graphics=software"];
        assert_eq!(argument(arguments.into_iter().map(str::to_owned)), Some(Mode::Software));
        assert_eq!(argument(["polygram.exe", "--graphics=x"].into_iter().map(str::to_owned)), None);
    }

    #[test]
    fn opengl_never_touches_other_drivers() {
        let mut options = eframe::NativeOptions::default();
        Mode::OpenGl.apply(&mut options);
        let WgpuSetup::CreateNew(setup) = &options.wgpu_options.wgpu_setup else {
            panic!("ожидалась новая настройка графики");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::GL);
    }

    #[test]
    fn saved_choice_is_dropped_after_an_update() {
        let path = std::env::temp_dir().join(format!("polygram_graphics_{}.txt", std::process::id()));
        std::fs::write(&path, format!("{} directx", env!("CARGO_PKG_VERSION"))).unwrap();
        assert_eq!(saved(&path), Some(Mode::DirectX));
        std::fs::write(&path, "0.0.1 directx").unwrap();
        assert_eq!(saved(&path), None);
        std::fs::remove_file(path).unwrap();
    }
}
