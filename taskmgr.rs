// A lightweight rebuild of Task Manager's process list. Win32 API only, no crates.
#![windows_subsystem = "windows"]
#![allow(non_snake_case, dead_code)]
use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

type Handle = *mut c_void;
type WndProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;

#[repr(C)]
struct ProcessEntry {
    size: u32, usage: u32, pid: u32, heap: usize, module: u32,
    threads: u32, parent: u32, priority: i32, flags: u32, exe: [u16; 260],
}
#[repr(C)]
struct MemCounters { cb: u32, faults: u32, peak_ws: usize, ws: usize, rest: [usize; 6] }
#[repr(C)]
struct MemStatus { length: u32, load: u32, values: [u64; 7] }
#[repr(C)]
struct WndClass {
    style: u32, proc_: WndProc, cls_extra: i32, wnd_extra: i32, instance: Handle,
    icon: Handle, cursor: Handle, background: Handle, menu: *const u16, name: *const u16,
}
#[repr(C)]
struct Msg { hwnd: Handle, message: u32, wparam: usize, lparam: isize, time: u32, x: i32, y: i32 }

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
    fn Process32FirstW(snap: Handle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snap: Handle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn K32GetProcessMemoryInfo(process: Handle, c: *mut MemCounters, cb: u32) -> i32;
    fn GlobalMemoryStatusEx(status: *mut MemStatus) -> i32;
    fn GetModuleHandleW(name: *const u16) -> Handle;
}
#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32,
        x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle,
        instance: Handle, param: *const c_void) -> Handle;
    fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, h: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn SendMessageW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    fn GetDlgItem(parent: Handle, id: i32) -> Handle;
    fn MoveWindow(h: Handle, x: i32, y: i32, w: i32, height: i32, repaint: i32) -> i32;
    fn SetWindowTextW(h: Handle, text: *const u16) -> i32;
    fn MessageBoxW(h: Handle, text: *const u16, title: *const u16, flags: u32) -> i32;
    fn LoadCursorW(instance: Handle, name: usize) -> Handle;
}
#[link(name = "gdi32")]
extern "system" {
    fn GetStockObject(index: i32) -> Handle;
}

const LIST: i32 = 1;
const REFRESH: i32 = 2;
const END: i32 = 3;
const STATUS: i32 = 4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

unsafe fn refresh(window: Handle) {
    let snap = CreateToolhelp32Snapshot(2, 0);
    if snap as isize == -1 {
        return;
    }
    let mut entry: ProcessEntry = zeroed();
    entry.size = size_of::<ProcessEntry>() as u32;
    let mut rows = Vec::new();
    let mut more = Process32FirstW(snap, &mut entry);
    while more != 0 {
        let len = entry.exe.iter().position(|&c| c == 0).unwrap_or(260);
        let name = String::from_utf16_lossy(&entry.exe[..len]);
        let mut memory = 0;
        let process = OpenProcess(0x1000, 0, entry.pid);
        if !process.is_null() {
            let mut counters: MemCounters = zeroed();
            counters.cb = size_of::<MemCounters>() as u32;
            if K32GetProcessMemoryInfo(process, &mut counters, counters.cb) != 0 {
                memory = counters.ws;
            }
            CloseHandle(process);
        }
        rows.push((memory, name, entry.pid));
        more = Process32NextW(snap, &mut entry);
    }
    CloseHandle(snap);
    rows.sort_by(|a, b| b.0.cmp(&a.0));

    let list = GetDlgItem(window, LIST);
    SendMessageW(list, 0x000B, 0, 0); // pause redraw
    SendMessageW(list, 0x0184, 0, 0); // clear
    for (memory, name, pid) in &rows {
        let size = if *memory == 0 { "-".to_string() } else { format!("{:.1} MB", *memory as f64 / 1048576.0) };
        let text = wide(&format!("{name}\t{pid}\t{size}"));
        let index = SendMessageW(list, 0x0180, 0, text.as_ptr() as isize);
        SendMessageW(list, 0x019A, index as usize, *pid as isize);
    }
    SendMessageW(list, 0x000B, 1, 0);
    MoveListRepaint(window);

    let mut status: MemStatus = zeroed();
    status.length = size_of::<MemStatus>() as u32;
    GlobalMemoryStatusEx(&mut status);
    let text = wide(&format!("Processes: {}    Memory in use: {}%", rows.len(), status.load));
    SetWindowTextW(GetDlgItem(window, STATUS), text.as_ptr());
}

#[link(name = "user32")]
extern "system" {
    fn InvalidateRect(h: Handle, rect: *const c_void, erase: i32) -> i32;
}
unsafe fn MoveListRepaint(window: Handle) {
    InvalidateRect(GetDlgItem(window, LIST), null(), 1);
}

unsafe fn end_task(window: Handle) {
    let list = GetDlgItem(window, LIST);
    let index = SendMessageW(list, 0x0188, 0, 0);
    if index < 0 {
        return;
    }
    let pid = SendMessageW(list, 0x0199, index as usize, 0) as u32;
    let mut row = [0u16; 512];
    SendMessageW(list, 0x0189, index as usize, row.as_mut_ptr() as isize);
    let len = row.iter().position(|&c| c == 0).unwrap_or(0);
    let name = String::from_utf16_lossy(&row[..len]);
    let name = name.split('\t').next().unwrap_or("");
    let title = wide("End task");
    let question = wide(&format!("End {name} (PID {pid})? Unsaved work will be lost."));
    // Yes/No, warning icon, "No" is the default
    if MessageBoxW(window, question.as_ptr(), title.as_ptr(), 0x134) != 6 {
        return;
    }
    let process = OpenProcess(1, 0, pid);
    let ok = !process.is_null() && TerminateProcess(process, 1) != 0;
    if !process.is_null() {
        CloseHandle(process);
    }
    if !ok {
        let error = wide("Windows did not allow ending this process.");
        MessageBoxW(window, error.as_ptr(), title.as_ptr(), 0x30);
    }
    refresh(window);
}

unsafe fn child(parent: Handle, class: &str, text: &str, style: u32, id: i32) {
    let (class, text) = (wide(class), wide(text));
    let h = CreateWindowExW(0, class.as_ptr(), text.as_ptr(), 0x50000000 | style,
        0, 0, 0, 0, parent, id as usize as Handle, GetModuleHandleW(null()), null());
    SendMessageW(h, 0x0030, GetStockObject(17) as usize, 1);
}

unsafe extern "system" fn window_proc(window: Handle, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        0x0001 => {
            // list box: scrollbar, border, tab stops, keep full height
            child(window, "LISTBOX", "", 0x00A00181, LIST);
            child(window, "BUTTON", "Refresh", 0, REFRESH);
            child(window, "BUTTON", "End task", 0, END);
            child(window, "STATIC", "", 0, STATUS);
            let tabs: [i32; 2] = [170, 220];
            SendMessageW(GetDlgItem(window, LIST), 0x0192, 2, tabs.as_ptr() as isize);
            refresh(window);
            0
        }
        0x0005 => {
            let width = (l & 0xFFFF) as i32;
            let height = ((l >> 16) & 0xFFFF) as i32;
            MoveWindow(GetDlgItem(window, LIST), 8, 8, width - 16, height - 52, 1);
            MoveWindow(GetDlgItem(window, STATUS), 8, height - 30, width - 210, 20, 1);
            MoveWindow(GetDlgItem(window, REFRESH), width - 196, height - 36, 90, 28, 1);
            MoveWindow(GetDlgItem(window, END), width - 98, height - 36, 90, 28, 1);
            0
        }
        0x0111 => {
            match (w & 0xFFFF) as i32 {
                REFRESH => refresh(window),
                END => end_task(window),
                _ => {}
            }
            0
        }
        0x0002 => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(window, msg, w, l),
    }
}

fn main() {
    unsafe {
        let instance = GetModuleHandleW(null());
        let name = wide("RustTaskManager");
        let title = wide("Task Manager (Rust)");
        let class = WndClass {
            style: 0, proc_: window_proc, cls_extra: 0, wnd_extra: 0, instance,
            icon: null_mut(), cursor: LoadCursorW(null_mut(), 32512),
            background: 16 as Handle, menu: null(), name: name.as_ptr(),
        };
        RegisterClassW(&class);
        CreateWindowExW(0, name.as_ptr(), title.as_ptr(), 0x10CF0000,
            200, 100, 560, 640, null_mut(), null_mut(), instance, null());
        let mut msg: Msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
