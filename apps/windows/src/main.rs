#![windows_subsystem = "windows"]
#[path = "../../desktop_ipc.rs"]
mod desktop_ipc;
mod proxy;
#[path = "../../tray_icons.rs"]
mod tray_icons;

use anyhow::{ensure, Context, Result};
use desktop_ipc::{DesktopUi, Request, Worker};
use proxy::Proxy;
use relay_core::{Engine, Shared};
use serde_json::{json, Value};
use std::{
    cell::{Cell, RefCell},
    env,
    mem::{size_of, zeroed},
    os::windows::io::{FromRawHandle, OwnedHandle},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, SyncSender},
        Arc, Mutex,
    },
};
use tray_icons::TrayStatus;
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::GetModuleHandleW, Threading::*},
    UI::{Controls::Dialogs::*, Shell::*, WindowsAndMessaging::*},
};

const CALLBACK: u32 = WM_APP + 1;
const NATIVE_REQUEST: u32 = WM_APP + 2;
const OPEN_HOME: u32 = WM_APP + 3;
const WORK_FINISHED: u32 = WM_APP + 4;

const HOME: usize = 1;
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct TrayState {
    system: bool,
    tun: bool,
    status: TrayStatus,
}

struct TrayImage {
    state: TrayState,
    handle: HICON,
}

impl TrayImage {
    fn new(state: TrayState) -> Result<Self> {
        let mut pixels = [0u8; 32 * 32 * 4];
        let mut mask = [0xffu8; 32 * 4];
        for (index, pixel) in state.status.argb().chunks_exact(4).enumerate() {
            // Win32 expects bottom-up BGRA pixels, SNI expects top-down ARGB.
            let dst = (31 - index / 32) * 32 + index % 32;
            let alpha = pixel[0];
            pixels[dst * 4..dst * 4 + 4].copy_from_slice(&[pixel[3], pixel[2], pixel[1], alpha]);
            if alpha != 0 {
                mask[dst / 8] &= !(0x80 >> (dst % 8));
            }
        }
        let handle = unsafe {
            CreateIcon(
                GetModuleHandleW(null()),
                32,
                32,
                1,
                32,
                mask.as_ptr(),
                pixels.as_ptr(),
            )
        };
        ensure!(!handle.is_null(), "无法创建托盘图标");
        Ok(Self { state, handle })
    }
}

impl Drop for TrayImage {
    fn drop(&mut self) {
        unsafe { DestroyIcon(self.handle) };
    }
}

struct WorkFinished {
    route: bool,
    error: Option<String>,
}

fn notify_work(sender: &Sender<WorkFinished>, hwnd: usize, result: WorkFinished) {
    if sender.send(result).is_ok() {
        unsafe {
            PostMessageW(hwnd as HWND, WORK_FINISHED, 0, 0);
        }
    }
}

fn toggle_route(shared: &Shared, proxy: &Proxy, id: usize, hwnd: usize) -> Result<()> {
    let mut engine = shared.lock().unwrap();
    ensure!(
        !engine.shutdown_signal().load(Ordering::Acquire),
        "Relay 正在退出"
    );
    match id {
        SYSTEM if proxy.active()? => proxy.restore()?,
        SYSTEM => {
            if !engine.running() {
                engine.start()?;
            }
            let (settings, pac) = engine.proxy_network()?;
            proxy.enable_with_network(engine.port, &settings, pac.as_deref())?;
        }
        TUN if unsafe { IsUserAnAdmin() } == 0 => {
            let mut args = format!("--elevated-tun {}", std::process::id());
            if proxy.active()? {
                args.push_str(" --proxy");
            }
            shell("runas", &env::current_exe()?.to_string_lossy(), &args)?;
            // Quit on the actual window thread after the elevated replacement
            // has been requested. PostQuitMessage would target this worker.
            unsafe {
                PostMessageW(hwnd as HWND, WM_CLOSE, 0, 0);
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

fn native_worker(shared: &Shared, proxy: &Proxy, hwnd: usize, request: &Request) -> Result<Value> {
    match request.name.as_str() {
        "client.command" => {
            let command = request.data["command"].as_str().context("缺少命令")?;
            if command == "network-save"
                && ["pacMode", "pacScript", "bypassDomain"]
                    .iter()
                    .any(|key| request.data["params"].get(key).is_some())
            {
                // Retargeting the OS proxy is guarded by the same Engine lock.
                let _engine = shared.lock().unwrap();
                ensure!(!proxy.active()?, "请关闭系统代理后修改 PAC 和绕过域名");
            }
            let result = Engine::execute_native(shared, command, request.data["params"].clone())?;
            if command == "stop" {
                let _engine = shared.lock().unwrap();
                proxy.restore()?;
            }
            Ok(result)
        }
        "desktop.state" | "desktop.toggle-proxy" | "desktop.toggle-tun" => {
            match request.name.as_str() {
                "desktop.toggle-proxy" => toggle_route(shared, proxy, SYSTEM, hwnd)?,
                "desktop.toggle-tun" => toggle_route(shared, proxy, TUN, hwnd)?,
                _ => (),
            }
            let mut engine = shared.lock().unwrap();
            Ok(json!({"proxy": proxy.active()?, "tun": engine.tun_active()}))
        }
        _ => anyhow::bail!("未知客户端操作"),
    }
}

struct Tray {
    engine: Shared,
    proxy: Proxy,
    icon: NOTIFYICONDATAW,
    image: RefCell<Option<TrayImage>>,
    explorer: u32,
    native_ui: RefCell<DesktopUi>,
    native_requests: Receiver<Request>,
    native_sender: SyncSender<Request>,
    normal: RefCell<Worker>,
    deferred: RefCell<Worker>,
    disk: RefCell<Worker>,
    finished: Receiver<WorkFinished>,
    finished_sender: Sender<WorkFinished>,
    route_pending: Cell<bool>,
    shutting_down: Cell<bool>,
    shutdown_signal: Arc<AtomicBool>,
}
impl Tray {
    fn update_icon(&self, operation: u32) -> Result<()> {
        if self.route_pending.get() {
            return Ok(());
        }
        let Ok(mut engine) = self.engine.try_lock() else {
            return Ok(());
        };
        if !engine.running() {
            self.proxy.restore()?;
        }
        let tun = engine.tun_active();
        let system = self.proxy.active()?;
        let state = TrayState {
            system,
            tun,
            status: TrayStatus::from_route(system, tun, engine.failed()),
        };
        drop(engine);
        self.set_icon(operation, state)
    }

    fn set_icon(&self, operation: u32, state: TrayState) -> Result<()> {
        if self
            .image
            .borrow()
            .as_ref()
            .is_some_and(|image| image.state == state)
        {
            return Ok(());
        }
        let image = TrayImage::new(state)?;
        let operation = if self.image.borrow().is_none() {
            NIM_ADD
        } else {
            operation
        };
        self.publish_icon(operation, &image)?;
        self.image.replace(Some(image));
        Ok(())
    }
    fn show_connecting(&self, system: bool, tun: bool) {
        let _ = self.set_icon(
            NIM_MODIFY,
            TrayState {
                system,
                tun,
                status: TrayStatus::Connecting,
            },
        );
    }

    fn publish_icon(&self, operation: u32, image: &TrayImage) -> Result<()> {
        let mut icon = self.icon;
        icon.hIcon = image.handle;
        let tip = wide(&format!(
            "Relay · {} · 系统代理{} · TUN {}",
            image.state.status.label(),
            if image.state.system {
                "已开启"
            } else {
                "已关闭"
            },
            if image.state.tun {
                "已开启"
            } else {
                "已关闭"
            },
        ));
        icon.szTip[..tip.len()].copy_from_slice(&tip);
        ensure!(
            unsafe { Shell_NotifyIconW(operation, &icon) } != 0,
            "无法更新托盘图标"
        );
        Ok(())
    }

    fn open_home(&self, hwnd: HWND) -> Result<()> {
        if self.shutting_down.get() {
            return Ok(());
        }
        let sender = self.native_sender.clone();
        let hwnd = hwnd as usize;
        self.native_ui
            .borrow_mut()
            .open(move |request| match sender.try_send(request) {
                Ok(()) => (unsafe { PostMessageW(hwnd as HWND, NATIVE_REQUEST, 0, 0) }) != 0,
                Err(mpsc::TrySendError::Full(request)) => {
                    let _ = request.reply.send(Err("操作队列已满，请稍后重试".into()));
                    true
                }
                Err(mpsc::TrySendError::Disconnected(_)) => false,
            })
    }

    fn pick_file(&self, hwnd: HWND, name: &str) -> Result<Option<PathBuf>> {
        match name {
            "profile.pick-file" => {
                let mut filename = vec![0u16; 32768];
                let filter = wide("YAML\0*.yaml;*.yml\0所有文件\0*.*\0");
                let mut options: OPENFILENAMEW = unsafe { zeroed() };
                options.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                options.hwndOwner = hwnd;
                options.lpstrFilter = filter.as_ptr();
                options.lpstrFile = filename.as_mut_ptr();
                options.nMaxFile = filename.len() as u32;
                options.Flags =
                    OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
                if unsafe { GetOpenFileNameW(&mut options) } == 0 {
                    ensure!(unsafe { CommDlgExtendedError() } == 0, "无法打开文件选择器");
                    return Ok(None);
                }
                use std::os::windows::ffi::OsStringExt;
                let length = filename
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(filename.len());
                Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
                    &filename[..length],
                ))))
            }
            "logs.export" => {
                let mut filename = vec![0u16; 32768];
                let suggested = wide("relay-logs.txt");
                filename[..suggested.len()].copy_from_slice(&suggested);
                let filter = wide("文本文件\0*.txt\0所有文件\0*.*\0");
                let extension = wide("txt");
                let mut options: OPENFILENAMEW = unsafe { zeroed() };
                options.lStructSize = size_of::<OPENFILENAMEW>() as u32;
                options.hwndOwner = hwnd;
                options.lpstrFilter = filter.as_ptr();
                options.lpstrDefExt = extension.as_ptr();
                options.lpstrFile = filename.as_mut_ptr();
                options.nMaxFile = filename.len() as u32;
                options.Flags =
                    OFN_EXPLORER | OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;
                if unsafe { GetSaveFileNameW(&mut options) } == 0 {
                    ensure!(unsafe { CommDlgExtendedError() } == 0, "无法打开文件选择器");
                    return Ok(None);
                }
                use std::os::windows::ffi::OsStringExt;
                let length = filename
                    .iter()
                    .position(|&unit| unit == 0)
                    .unwrap_or(filename.len());
                Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(
                    &filename[..length],
                ))))
            }
            _ => anyhow::bail!("未知客户端操作"),
        }
    }

    fn state(&self) -> TrayState {
        self.image
            .borrow()
            .as_ref()
            .map(|image| image.state)
            .unwrap_or(TrayState {
                system: false,
                tun: false,
                status: TrayStatus::Disconnected,
            })
    }

    fn submitted_route(&self, id: usize) {
        self.route_pending.set(true);
        let state = self.state();
        if (id == SYSTEM && !state.system) || (id == TUN && !state.tun) {
            self.show_connecting(state.system, state.tun);
        }
    }

    fn native(&self, hwnd: HWND, request: Request) {
        if self.shutting_down.get() {
            let _ = request.reply.send(Err("Relay 正在退出".into()));
            return;
        }
        if matches!(request.name.as_str(), "profile.pick-file" | "logs.export") {
            // Win32 owns the modal dialog; selected file I/O runs outside the
            // message thread so even a slow filesystem cannot block the tray.
            match self.pick_file(hwnd, &request.name) {
                Ok(Some(path)) => {
                    self.disk.borrow().submit_request(
                        request,
                        move |request| {
                            if request.name == "profile.pick-file" {
                                return desktop_ipc::read_profile(&path);
                            }
                            desktop_ipc::export_logs(&path, &request.data)
                        },
                        || {},
                    );
                }
                Ok(None) => {
                    let result = if request.name == "profile.pick-file" {
                        Value::Null
                    } else {
                        json!(false)
                    };
                    let _ = request.reply.send(Ok(result));
                }
                Err(error) => {
                    let _ = request.reply.send(Err(format!("{error:#}")));
                }
            }
            return;
        }
        let route = match request.name.as_str() {
            "desktop.toggle-proxy" => SYSTEM,
            "desktop.toggle-tun" => TUN,
            _ => 0,
        };
        if route != 0 && self.route_pending.get() {
            let _ = request.reply.send(Err("正在切换系统代理或 TUN".into()));
            return;
        }
        let deferred = request.name == "client.command"
            && request.data["command"].as_str().is_some_and(|command| {
                Engine::is_deferred_native(command, &request.data["params"])
            });
        let worker = if deferred {
            self.deferred.borrow()
        } else {
            self.normal.borrow()
        };
        let shared = self.engine.clone();
        let proxy = self.proxy.clone();
        let finished = self.finished_sender.clone();
        let hwnd = hwnd as usize;
        let submitted = worker.submit_request(
            request,
            move |request| native_worker(&shared, &proxy, hwnd, request),
            move || {
                notify_work(
                    &finished,
                    hwnd,
                    WorkFinished {
                        route: route != 0,
                        error: None,
                    },
                );
            },
        );
        if route != 0 && submitted {
            self.submitted_route(route);
        }
    }

    fn shutdown(&self) -> Result<()> {
        if self.shutting_down.replace(true) {
            return Ok(());
        }
        self.shutdown_signal.store(true, Ordering::Release);
        self.normal.borrow_mut().close();
        self.deferred.borrow_mut().close();
        self.disk.borrow_mut().close();
        let ui = self.native_ui.borrow_mut().shutdown();
        self.engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .close_deferred();
        self.deferred.borrow_mut().detach();
        let normal = self.normal.borrow_mut().join();
        let disk = self.disk.borrow_mut().join();
        let restore = self.proxy.restore();
        self.engine
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stop();
        restore.and(ui).and(normal).and(disk)
    }

    fn action(&self, id: usize, hwnd: HWND) -> Result<()> {
        if id == EXIT {
            unsafe {
                PostQuitMessage(0);
            }
            return Ok(());
        }
        if id == HOME {
            return self.open_home(hwnd);
        }
        if self.shutting_down.get() || self.route_pending.get() {
            return Ok(());
        }
        let shared = self.engine.clone();
        let proxy = self.proxy.clone();
        let finished = self.finished_sender.clone();
        let hwnd = hwnd as usize;
        self.normal.borrow().submit(move || {
            let result = toggle_route(&shared, &proxy, id, hwnd);
            notify_work(
                &finished,
                hwnd,
                WorkFinished {
                    route: true,
                    error: result.err().map(|error| format!("{error:#}")),
                },
            );
        })?;
        self.submitted_route(id);
        Ok(())
    }
    fn menu(&self, hwnd: HWND) -> Result<()> {
        let state = self.state();
        let tun = state.tun;
        let active = state.system;
        unsafe {
            let menu = CreatePopupMenu();
            for (id, label, checked) in [
                (HOME, "打开 Relay", false),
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
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, pos.x, pos.y, 0, hwnd, null());
            DestroyMenu(menu);
            PostMessageW(hwnd, WM_NULL, 0, 0);
        }
        Ok(())
    }
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Tray;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, w, l);
    }
    // Keep the tray window (and installer lifetime marker) until owned
    // processes have stopped and the system proxy has been restored.
    if msg == WM_CLOSE || msg == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if msg == WM_ENDSESSION && w != 0 {
        let _ = (*ptr).shutdown();
        PostQuitMessage(0);
        return 0;
    }
    if msg == (*ptr).explorer {
        if let Some(image) = (*ptr).image.borrow().as_ref() {
            let _ = (*ptr).publish_icon(NIM_ADD, image);
        }
        return 0;
    }
    let result = match (msg, l as u32) {
        (CALLBACK, WM_LBUTTONUP) => (*ptr).action(HOME, hwnd),
        (CALLBACK, WM_RBUTTONUP) => (*ptr).menu(hwnd),
        (WM_COMMAND, _) if matches!(w & 0xffff, HOME | SYSTEM | TUN | EXIT) => {
            (*ptr).action(w & 0xffff, hwnd)
        }
        (NATIVE_REQUEST, _) => {
            while let Ok(request) = (*ptr).native_requests.try_recv() {
                (*ptr).native(hwnd, request);
            }
            Ok(())
        }
        (WORK_FINISHED, _) => {
            while let Ok(done) = (*ptr).finished.try_recv() {
                if done.route {
                    (*ptr).route_pending.set(false);
                }
                if let Some(message) = done.error {
                    error(&message);
                }
            }
            (*ptr).update_icon(NIM_MODIFY)
        }
        (OPEN_HOME, _) => (*ptr).open_home(hwnd),
        (WM_TIMER, _) => {
            if let Err(error) = (*ptr)
                .normal
                .borrow()
                .check_alive()
                .and_then(|()| (*ptr).deferred.borrow().check_alive())
                .and_then(|()| (*ptr).disk.borrow().check_alive())
            {
                PostQuitMessage(0);
                return {
                    crate::error(&format!("{error:#}"));
                    0
                };
            }
            let _ = (*ptr).update_icon(NIM_MODIFY);
            (*ptr).native_ui.borrow_mut().check_exit()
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
    if args.get(1).map(String::as_str) != Some("--elevated-tun") {
        let existing = unsafe { FindWindowW(wide("RelayClientTray").as_ptr(), null()) };
        if !existing.is_null() {
            let mut pid = 0;
            unsafe {
                GetWindowThreadProcessId(existing, &mut pid);
                let _ = AllowSetForegroundWindow(pid);
            }
            ensure!(
                unsafe { PostMessageW(existing, OPEN_HOME, 0, 0) } != 0,
                "无法唤醒正在运行的 Relay，请从托盘打开"
            );
            return Ok(());
        }
    }
    let _lifetime = unsafe {
        let handle = CreateMutexW(null(), 0, wide("Local\\RelayClientLifecycle").as_ptr());
        ensure!(!handle.is_null(), "{}", std::io::Error::last_os_error());
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        let owned = OwnedHandle::from_raw_handle(handle);
        ensure!(!already_running, "Relay 正在启动或退出，请稍后重试");
        owned
    };
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").context("缺少 LOCALAPPDATA")?)
        .join("RelayClient");
    let bundle = env::current_exe()?.parent().unwrap().to_owned();
    relay_core::install_geo_resources(&bundle.join("geo"), &dir)?;
    let binary = relay_core::active_binary(&dir, bundle.join("mihomo.exe"))?;
    let mut engine = Engine::open(dir.clone(), binary)?;
    let proxy = Proxy::new(&dir);
    proxy.restore()?;
    #[cfg(feature = "legacy-web")]
    relay_core::install_ui(&bundle.join("ui"), &dir.join("ui"))?;
    let native_ui = DesktopUi::new(bundle.join("Relay-ui.exe"), dir.join("ui-startup.log"))?;
    engine.on_proxy_changed(move |port| Proxy::new(&dir).retarget(port));
    // Engine::start records the actual failure in the UI snapshot. Do not
    // block the first window on a modal dialog before a profile can be fixed.
    let _ = engine.start();
    if args.get(1).map(String::as_str) == Some("--elevated-tun") {
        if let Err(e) = engine.set_tun(true, None) {
            error(&format!("{e:#}"));
        }
        if args.iter().any(|a| a == "--proxy") && engine.running() {
            let (settings, pac) = engine.proxy_network()?;
            proxy.enable_with_network(engine.port, &settings, pac.as_deref())?;
        }
    }
    let shutdown_signal = engine.shutdown_signal();
    let shared = Arc::new(Mutex::new(engine));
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
        let (native_sender, native_requests) = mpsc::sync_channel(32);
        let (finished_sender, finished) = mpsc::channel();
        let mut tray = Box::new(Tray {
            engine: shared,
            proxy,
            icon,
            image: RefCell::new(None),
            explorer: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            native_ui: RefCell::new(native_ui),
            native_requests,
            native_sender,
            normal: RefCell::new(Worker::new("relay-native", 8)?),
            deferred: RefCell::new(Worker::new("relay-deferred", 4)?),
            disk: RefCell::new(Worker::new("relay-file-io", 2)?),
            finished,
            finished_sender,
            route_pending: Cell::new(false),
            shutting_down: Cell::new(false),
            shutdown_signal,
        });
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, (&mut *tray as *mut Tray) as isize);
        // Explorer can be unavailable during login. The timer retries NIM_ADD
        // until the icon is registered; the actual window opens regardless.
        let _ = tray.update_icon(NIM_ADD);
        SetTimer(hwnd, 1, 2000, None);
        if let Err(error) = tray.open_home(hwnd) {
            crate::error(&format!("{error:#}"));
        }
        let mut msg = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(hwnd, 1);
        let cleanup = tray.shutdown();
        Shell_NotifyIconW(NIM_DELETE, &tray.icon);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        DestroyWindow(hwnd);
        cleanup?;
    }
    Ok(())
}
fn main() {
    if let Err(e) = run() {
        error(&format!("{e:#}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use windows_sys::Win32::Graphics::Gdi::{DeleteObject, GetBitmapBits};

    #[test]
    fn tray_states_have_distinct_native_icons() -> Result<()> {
        let mut variants = HashSet::new();
        for status in [
            TrayStatus::Disconnected,
            TrayStatus::Connecting,
            TrayStatus::Connected,
            TrayStatus::Error,
        ] {
            let image = TrayImage::new(TrayState {
                system: false,
                tun: false,
                status,
            })?;
            let mut info: ICONINFO = unsafe { zeroed() };
            let mut pixels = [0u8; 32 * 32 * 4];
            unsafe {
                ensure!(GetIconInfo(image.handle, &mut info) != 0);
                let count = GetBitmapBits(
                    info.hbmColor,
                    pixels.len() as i32,
                    pixels.as_mut_ptr().cast(),
                );
                DeleteObject(info.hbmColor);
                DeleteObject(info.hbmMask);
                ensure!(count == pixels.len() as i32);
            }
            assert!(variants.insert(pixels));
        }
        Ok(())
    }
}
