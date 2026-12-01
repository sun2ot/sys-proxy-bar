#![windows_subsystem = "windows"]
mod proxy;

use anyhow::{ensure, Context, Result};
use proxy::Proxy;
use relay_core::{Engine, Shared};
use std::{
    env,
    mem::{size_of, zeroed},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{Arc, Mutex},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 1;
const HOME: usize = 1;
const SETTINGS: usize = 2;
const SYSTEM: usize = 3;
const TUN: usize = 4;
const EXIT: usize = 5;
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn error(message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide("Relay").as_ptr(),
            MB_ICONERROR,
        );
    }
}
fn shell(verb: &str, file: &str, args: &str) -> Result<()> {
    let code = unsafe {
        ShellExecuteW(
            null_mut(),
            wide(verb).as_ptr(),
            wide(file).as_ptr(),
            wide(args).as_ptr(),
            null(),
            SW_SHOWNORMAL,
        )
    } as isize;
    ensure!(code > 32, "无法打开，Windows 返回 {code}");
    Ok(())
}
struct Tray {
    engine: Shared,
    url: String,
    proxy: Proxy,
    icon: NOTIFYICONDATAW,
    explorer: u32,
}
impl Tray {
    fn action(&self, id: usize, hwnd: HWND) -> Result<()> {
        if id == EXIT {
            unsafe {
                DestroyWindow(hwnd);
            }
            return Ok(());
        }
        if id == SETTINGS {
            return shell("open", &self.url, "");
        }
        let mut engine = self.engine.lock().unwrap();
        match id {
            HOME => {
                if engine.configured() && engine.running() {
                    return shell("open", &engine.panel(), "");
                }
                shell("open", &self.url, "")?;
            }
            SYSTEM if self.proxy.active()? => self.proxy.restore()?,
            SYSTEM => {
                if !engine.running() {
                    engine.start()?;
                }
                self.proxy.enable(engine.port)?;
            }
            TUN if unsafe { IsUserAnAdmin() } == 0 => {
                let mut args = format!("--elevated-tun {}", std::process::id());
                if self.proxy.active()? {
                    args.push_str(" --proxy");
                }
                shell("runas", &env::current_exe()?.to_string_lossy(), &args)?;
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            TUN => {
                let enable = !engine.tun_active();
                engine.set_tun(enable, None)?;
            }
            _ => (),
        }
        Ok(())
    }
    fn menu(&self, hwnd: HWND) -> Result<()> {
        let tun = self.engine.lock().unwrap().tun_active();
        let active = self.proxy.active()?;
        unsafe {
            let menu = CreatePopupMenu();
            for (id, label, checked) in [
                (HOME, "打开面板", false),
                (SETTINGS, "订阅与配置", false),
                (SYSTEM, "系统代理", active),
                (TUN, "TUN 模式", tun),
                (EXIT, "退出", false),
            ] {
                if id == SYSTEM || id == EXIT {
                    AppendMenuW(menu, MF_SEPARATOR, 0, null());
                }
                AppendMenuW(
                    menu,
                    MF_STRING | if checked { MF_CHECKED } else { 0 },
                    id,
                    wide(label).as_ptr(),
                );
            }
            let mut pos = zeroed();
            GetCursorPos(&mut pos);
            SetForegroundWindow(hwnd);
            let id = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pos.x,
                pos.y,
                0,
                hwnd,
                null(),
            ) as usize;
            DestroyMenu(menu);
            if id != 0 {
                self.action(id, hwnd)?;
            }
        }
        Ok(())
    }
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    // DestroyWindow synchronously dispatches WM_DESTROY. Avoid borrowing Tray in that callback.
    if msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if msg == WM_ENDSESSION && w != 0 {
        let _ = (*ptr).proxy.restore();
        (*ptr).engine.lock().unwrap().stop();
        return 0;
    }
    if msg == (*ptr).explorer {
        Shell_NotifyIconW(NIM_ADD, &(*ptr).icon);
        return 0;
    }
    let result = match (msg, l as u32) {
        (CALLBACK, WM_LBUTTONUP) => (*ptr).action(HOME, hwnd),
        (CALLBACK, WM_RBUTTONUP) => (*ptr).menu(hwnd),
        (WM_TIMER, _) => {
            if let Ok(mut engine) = (*ptr).engine.try_lock() {
                if !engine.running() {
                    let _ = (*ptr).proxy.restore();
                }
            }
            Ok(())
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    };
    if let Err(e) = result {
        error(&format!("{e:#}"));
    }
    0
}
fn run() -> Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.get(1).map(String::as_str) == Some("--elevated-tun") {
        let pid = args.get(2).context("缺少进程 ID")?.parse()?;
        unsafe {
            let parent = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !parent.is_null() {
                let result = WaitForSingleObject(parent, 15000);
                CloseHandle(parent);
                ensure!(result == WAIT_OBJECT_0, "上一个实例尚未退出");
            }
        }
    }
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?)
        .join("RelayClient");
    let bundle = env::current_exe()?.parent().unwrap().to_owned();
    let binary = relay_core::active_binary(&dir, bundle.join("mihomo.exe"))?;
    let mut engine = Engine::open(dir.clone(), binary)?;
    let proxy = Proxy::new(&dir);
    proxy.restore()?;
    relay_core::install_ui(&bundle.join("ui"), &dir.join("ui"))?;
    // Keep the settings page reachable so an invalid or stale saved profile can be replaced.
    let startup = engine.start();
    if let Err(e) = startup {
        error(&format!("{e:#}"));
    }
    if args.get(1).map(String::as_str) == Some("--elevated-tun") {
        if let Err(e) = engine.set_tun(true, None) {
            error(&format!("{e:#}"));
        }
        if args.iter().any(|a| a == "--proxy") && engine.running() {
            proxy.enable(engine.port)?;
        }
    }
    let shared = Arc::new(Mutex::new(engine));
    let url = relay_core::serve(shared.clone())?;
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("RelayClientTray");
        let mut wc: WNDCLASSW = zeroed();
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        wc.lpfnWndProc = Some(window);
        ensure!(RegisterClassW(&wc) != 0, "无法注册托盘窗口");
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            class.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        ensure!(!hwnd.is_null(), "无法创建托盘窗口");
        let mut icon: NOTIFYICONDATAW = zeroed();
        icon.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        icon.hWnd = hwnd;
        icon.uID = 1;
        icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        icon.uCallbackMessage = CALLBACK;
        let mut pixels = [0u8; 32 * 32 * 4];
        for y in 0..32i32 {
            for x in 0..32i32 {
                let i = ((y * 32 + x) * 4) as usize;
                if (x - 15).pow(2) + (y - 15).pow(2) < 218 {
                    pixels[i..i + 4].copy_from_slice(&[76, 117, 24, 255]);
                    if (8..12).contains(&x) && (8..24).contains(&y)
                        || (12..22).contains(&x) && (8..12).contains(&y)
                        || (12..19).contains(&x) && (15..18).contains(&y)
                    {
                        pixels[i..i + 4].fill(255);
                    }
                }
            }
        }
        icon.hIcon = CreateIcon(
            instance,
            32,
            32,
            1,
            32,
            [0u8; 128].as_ptr(),
            pixels.as_ptr(),
        );
        let tip = wide("Relay · 代理客户端");
        icon.szTip[..tip.len()].copy_from_slice(&tip);
        let mut tray = Box::new(Tray {
            engine: shared,
            url,
            proxy,
            icon,
            explorer: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *tray as *mut Tray) as isize);
        ensure!(
            Shell_NotifyIconW(NIM_ADD, &tray.icon) != 0,
            "无法添加托盘图标"
        );
        SetTimer(hwnd, 1, 2000, None);
        if !tray.engine.lock().unwrap().configured() {
            let _ = shell("open", &tray.url, "");
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Shell_NotifyIconW(NIM_DELETE, &tray.icon);
        DestroyIcon(tray.icon.hIcon);
        tray.engine.lock().unwrap().stop();
        tray.proxy.restore()?;
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        error(&format!("{e:#}"));
    }
}
