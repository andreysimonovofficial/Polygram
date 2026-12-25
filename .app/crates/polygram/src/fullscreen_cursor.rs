//! Полный экран без потери курсора.
//!
//! Когда окно OpenGL точно совпадает с монитором, драйвер может сам перейти в монопольный
//! полный экран. Курсор тогда отслеживается, но не рисуется. Окно на пиксель выше монитора
//! под это условие не попадает, а лишняя строка остаётся за краем экрана.

use std::ffi::c_void;

use eframe::wgpu::{rwh::HasWindowHandle, rwh::RawWindowHandle, Backend};

const WM_WINDOWPOSCHANGING: u32 = 0x0046;
const MONITOR_DEFAULTTONULL: u32 = 0;
const SUBCLASS_ID: usize = 1;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WindowPosition {
    window: *mut c_void,
    after: *mut c_void,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    flags: u32,
}

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Bounds,
    work: Bounds,
    flags: u32,
}

type Subclass = unsafe extern "system" fn(*mut c_void, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
extern "system" {
    fn SetWindowSubclass(window: *mut c_void, call: Subclass, id: usize, data: usize) -> i32;
    fn DefSubclassProc(window: *mut c_void, message: u32, wparam: usize, lparam: isize) -> isize;
}

#[link(name = "user32")]
extern "system" {
    fn MonitorFromRect(bounds: *const Bounds, flags: u32) -> *mut c_void;
    fn GetMonitorInfoW(monitor: *mut c_void, info: *mut MonitorInfo) -> i32;
}

/// Включает обход для окна, которое рисуется через OpenGL.
pub fn install(cc: &eframe::CreationContext<'_>) {
    let opengl = cc
        .wgpu_render_state
        .as_ref()
        .is_some_and(|state| state.adapter.get_info().backend == Backend::Gl);
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    if opengl {
        // SAFETY: окно живо и создано этим же потоком; обработчик статический.
        unsafe { SetWindowSubclass(handle.hwnd.get() as *mut c_void, adjust, SUBCLASS_ID, 0) };
    }
}

unsafe extern "system" fn adjust(
    window: *mut c_void,
    message: u32,
    wparam: usize,
    lparam: isize,
    _id: usize,
    _data: usize,
) -> isize {
    // Сначала библиотека окна: размер монитора в сообщение ставит она.
    let result = DefSubclassProc(window, message, wparam, lparam);
    if message == WM_WINDOWPOSCHANGING && lparam != 0 {
        // SAFETY: для этого сообщения Windows передаёт изменяемую структуру WINDOWPOS.
        let position = &mut *(lparam as *mut WindowPosition);
        let bounds = Bounds {
            left: position.x,
            top: position.y,
            right: position.x + position.width,
            bottom: position.y + position.height,
        };
        if monitor_bounds(&bounds) == Some(bounds) {
            position.height += 1;
        }
    }
    result
}

fn monitor_bounds(bounds: &Bounds) -> Option<Bounds> {
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        monitor: Bounds::default(),
        work: Bounds::default(),
        flags: 0,
    };
    // SAFETY: обе функции только читают переданные структуры и заполняют `info`.
    unsafe {
        let monitor = MonitorFromRect(bounds, MONITOR_DEFAULTTONULL);
        (!monitor.is_null() && GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.monitor)
    }
}
