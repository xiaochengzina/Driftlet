// Prevents additional console window on Windows in release
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // 子命令（driftlet.exe pack ...）在进 Tauri 之前分叉：不建窗口、不注册
    // 单实例互斥体，因此不会把正在运行的管理器顶掉或与之抢实例。
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = driftlet_lib::cli::dispatch(&args) {
        std::process::exit(code);
    }
    driftlet_lib::run();
}
