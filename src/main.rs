// Transparent taskbar for Windows 10, controlled from a tray icon.
#![windows_subsystem = "windows"] // no console window

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{ffi::c_void, mem, ptr};
use windows_sys::core::{s, w};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TRAY: u32 = WM_APP + 1;
const QUIT: usize = 1; // menu ids 2, 3, 4 match Windows' effect numbers

static MODE: AtomicU32 = AtomicU32::new(2);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct AccentPolicy { state: u32, flags: u32, color: u32, animation_id: u32 }

#[repr(C)]
struct AttributeData { attribute: u32, data: *mut c_void, size: usize }

type SetAttribute = unsafe extern "system" fn(HWND, *mut AttributeData) -> BOOL;

// Apply an effect to the main taskbar and any on other monitors.
unsafe fn apply(state: u32) {
    let user32 = GetModuleHandleW(w!("user32.dll"));
    let Some(address) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return };
    let set_attribute: SetAttribute = mem::transmute(address);
    let color = if state == 4 { 0x0100_0000 } else { 0 }; // acrylic needs a little alpha
    let mut policy = AccentPolicy { state, flags: 2, color, animation_id: 0 };
    let mut data = AttributeData {
        attribute: 19,
        data: &mut policy as *mut _ as *mut c_void,
        size: mem::size_of::<AccentPolicy>(),
    };
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut bar: HWND = ptr::null_mut();
        loop {
            bar = FindWindowExW(ptr::null_mut(), bar, class, ptr::null());
            if bar.is_null() { break; }
            set_attribute(bar, &mut data);
            if state == 0 { SendMessageW(bar, WM_THEMECHANGED, 0, 0); }
        }
    }
}

unsafe fn tray_icon(window: HWND, action: u32) {
    let mut icon: NOTIFYICONDATAW = mem::zeroed();
    icon.cbSize = mem::size_of::<NOTIFYICONDATAW>() as u32;
    icon.hWnd = window;
    icon.uID = 1;
    icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    icon.uCallbackMessage = TRAY;
    icon.hIcon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
    for (slot, c) in icon.szTip.iter_mut().zip("Taskbar Glass".encode_utf16()) {
        *slot = c;
    }
    Shell_NotifyIconW(action, &icon);
}

unsafe fn show_menu(window: HWND) {
    let menu = CreatePopupMenu();
    for (id, label) in [(2, w!("Clear")), (3, w!("Blur")), (4, w!("Acrylic"))] {
        let check = if MODE.load(Relaxed) == id { MF_CHECKED } else { 0 };
        AppendMenuW(menu, MF_STRING | check, id as usize, label);
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
    AppendMenuW(menu, MF_STRING, QUIT, w!("Quit"));

    let mut point: POINT = mem::zeroed();
    GetCursorPos(&mut point);
    SetForegroundWindow(window); // lets the menu close when you click elsewhere
    let choice = TrackPopupMenu(menu, TPM_RETURNCMD, point.x, point.y, 0, window, ptr::null());
    DestroyMenu(menu);

    match choice as usize {
        QUIT => { DestroyWindow(window); }
        2..=4 => MODE.store(choice as u32, Relaxed),
        _ => {}
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        WM_TIMER => apply(MODE.load(Relaxed)),
        TRAY if lp as u32 == WM_RBUTTONUP || lp as u32 == WM_LBUTTONUP => show_menu(window),
        WM_DESTROY => {
            KillTimer(window, 1);
            apply(0);
            tray_icon(window, NIM_DELETE);
            PostQuitMessage(0);
        }
        // Explorer restarted, so put the icon back.
        m if m == TASKBAR_CREATED.load(Relaxed) => tray_icon(window, NIM_ADD),
        _ => return DefWindowProcW(window, message, wp, lp),
    }
    0
}

fn main() {
    unsafe {
        // Only allow one copy to run.
        CreateMutexW(ptr::null(), 0, w!("TaskbarGlassMutex"));
        if GetLastError() == ERROR_ALREADY_EXISTS { return; }

        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Relaxed);
        let instance = GetModuleHandleW(ptr::null());
        let mut class: WNDCLASSW = mem::zeroed();
        class.lpfnWndProc = Some(handle);
        class.hInstance = instance;
        class.lpszClassName = w!("TaskbarGlass");
        RegisterClassW(&class);

        // A hidden window that receives the timer and tray clicks.
        let window = CreateWindowExW(0, class.lpszClassName, w!("Taskbar Glass"), 0, 0, 0, 0, 0,
            ptr::null_mut(), ptr::null_mut(), instance, ptr::null());
        tray_icon(window, NIM_ADD);
        SetTimer(window, 1, 100, None);

        let mut message: MSG = mem::zeroed();
        while GetMessageW(&mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
