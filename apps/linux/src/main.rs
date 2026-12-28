#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
#[path = "../../desktop_ipc.rs"]
mod desktop_ipc;
#[cfg(target_os = "linux")]
mod proxy;

#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = desktop::run() {
        desktop::show_error(&format!("{error:#}"));
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Relay Linux 需要 Linux 构建目标");
    std::process::exit(1);
}
