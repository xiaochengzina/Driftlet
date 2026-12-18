//! 宿主侧的 CLI 服务端：命名管道 + 一行一条 JSON。
//!
//! 只在 Windows 上有效（本项目 Windows-only）。服务端跑在一个独立线程里，
//! 一次处理一个连接（一问一答即断开）——CLI 是低频工具，串行足够，
//! 也避免并发操作撞坏应用状态。

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use tauri::AppHandle;

use crate::cli_proto::{self, Op, Response, Tier, code};

/// 服务端是否已就绪（token 已落盘）。CLI 用它区分"没在跑"和"拒绝服务"。
static READY: OnceLock<PathBuf> = OnceLock::new();

/// 生成或复用实例 token。放在配置目录（`%LOCALAPPDATA%` 的 NTFS ACL 只授给
/// 当前用户与 SYSTEM），所以它挡住的是其他登录用户与跨实例误连；同一用户下
/// 已运行的恶意进程读得到它——那一层真正的防线是"写操作默认关闭"。
fn load_or_create_token(config_dir: &Path) -> Option<String> {
    let path = config_dir.join(cli_proto::TOKEN_FILE);
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let t = existing.trim().to_string();
        if !t.is_empty() {
            return Some(t);
        }
    }
    let token = uuid::Uuid::new_v4().simple().to_string();
    std::fs::write(&path, format!("{}\n", token)).ok()?;
    Some(token)
}

/// 启动服务端线程。失败（非 Windows、管道被占等）只记日志，绝不影响应用启动。
pub fn start(app: AppHandle, config_dir: PathBuf) {
    #[cfg(windows)]
    {
        let token = match load_or_create_token(&config_dir) {
            Some(t) => t,
            None => {
                log::warn!("cli: cannot write instance token, CLI control disabled");
                return;
            }
        };
        let _ = READY.set(config_dir.join(cli_proto::TOKEN_FILE));
        log::info!(
            "cli: control pipe server starting on {}",
            cli_proto::pipe_name()
        );
        std::thread::spawn(move || serve_loop(app, token));
    }
    #[cfg(not(windows))]
    {
        let _ = (app, config_dir);
    }
}

#[cfg(windows)]
fn serve_loop(app: AppHandle, token: String) {
    use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE};
    use windows::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows::core::PCWSTR;

    let name: Vec<u16> = cli_proto::pipe_name()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // 主循环只做一件事：开一个管道实例、等连接、把这条连接交给独立线程，
    // 然后**立刻**再开下一个实例。若在主循环里处理请求，一次对话最长会挡住
    // 后续所有连接（实测第二次调用就 connect_failed）。
    loop {
        let handle = unsafe {
            CreateNamedPipeW(
                PCWSTR(name.as_ptr()),
                windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                8192,
                8192,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            log::warn!(
                "cli: CreateNamedPipeW failed ({}), CLI control stopped",
                unsafe { GetLastError().0 }
            );
            return;
        }
        let connected = unsafe { ConnectNamedPipe(handle, None) };
        if connected.is_err() && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(handle);
            }
            continue;
        }
        let app2 = app.clone();
        let token2 = token.clone();
        let ph = PipeHandle(handle);
        std::thread::spawn(move || serve_one(app2, token2, ph));
    }
}

/// 管道句柄的线程交接包装。windows 的 HANDLE 是裸指针、不实现 Send；
/// 这里成立的前提是：主循环把句柄交给某个线程后就再也不碰它，
/// 一条连接自始至终由那一个线程独占读写与关闭。
#[cfg(windows)]
struct PipeHandle(windows::Win32::Foundation::HANDLE);
#[cfg(windows)]
unsafe impl Send for PipeHandle {}

/// 处理一条连接：读请求 → 回响应 → 等对端读完 → 断开并关闭句柄。
#[cfg(windows)]
fn serve_one(app: AppHandle, token: String, ph: PipeHandle) {
    let handle = ph.0;
    use std::io::BufRead;
    use windows::Win32::System::Pipes::{DisconnectNamedPipe, GetNamedPipeClientProcessId};

    // 包成 std File 用普通 IO；句柄的关闭统一交给下面显式的 CloseHandle，
    // 所以这里 forget 掉 File 的 Drop
    let stream = {
        use std::os::windows::io::FromRawHandle;
        unsafe { std::fs::File::from_raw_handle(handle.0 as *mut _) }
    };
    let reader = std::io::BufReader::new(&stream);
    let line = reader
        .lines()
        .next()
        .and_then(|r| r.ok())
        .unwrap_or_default();
    let reply = handle_request(&app, &token, &line);
    let out = serde_json::to_string(&reply).unwrap_or_else(|_| "{}".into());

    let wr = writer_all(&stream, out.as_bytes());
    if wr.is_err() {
        log::warn!("cli: failed to write reply: {:?}", wr.err());
    }

    // 必须等对端把响应读走：DisconnectNamedPipe 会丢弃尚未被读走的数据
    // （实测客户端拿到 0 字节 / ERROR_PIPE_NOT_CONNECTED）。也不能用阻塞 read
    // 等——对端不关就永久卡住。这里用有界的非阻塞探测：对端关闭后
    // GetNamedPipeClientProcessId 报错。客户端读满一行即关，正常几毫秒就返回。
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        let mut pid = 0u32;
        if unsafe { GetNamedPipeClientProcessId(handle, &mut pid) }.is_err() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    unsafe {
        let _ = DisconnectNamedPipe(handle);
        std::mem::forget(stream);
        let _ = windows::Win32::Foundation::CloseHandle(handle);
    }
}

/// 写响应 + 换行 + flush，一次做完。
#[cfg(windows)]
fn writer_all(stream: &std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
    let mut w = stream;
    w.write_all(bytes)?;
    w.write_all(b"\n")?;
    w.flush()
}

/// 非 Windows 占位（本项目只发 Windows，但保持可编译）。
#[cfg(not(windows))]
fn serve_loop(_app: AppHandle, _token: String) {}

/// 审计日志用的参数摘要：只暴露条数与每项长度，不落用户路径原文。
fn arg_summary(args: &serde_json::Value) -> String {
    match args.as_array() {
        Some(list) if list.is_empty() => "[]".to_string(),
        Some(list) => {
            let lens: Vec<String> = list
                .iter()
                .map(|v| {
                    let n = v.as_str().map(str::len).unwrap_or_else(|| v.to_string().len());
                    n.to_string()
                })
                .collect();
            format!("{} 项，长度 {}", list.len(), lens.join("/"))
        }
        None => "非数组".to_string(),
    }
}

/// 处理一条请求。纯函数便于单测（不碰管道）。
pub fn handle_request(app: &AppHandle, token: &str, line: &str) -> Response {
    let req: cli_proto::Request = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(_) => return Response::err(code::BAD_REQUEST, "请求不是一行合法 JSON"),
    };
    if req.v != cli_proto::PROTOCOL_VERSION {
        return Response::err(
            code::BAD_REQUEST,
            format!(
                "协议版本不匹配：期望 {}，收到 {}",
                cli_proto::PROTOCOL_VERSION,
                req.v
            ),
        );
    }
    if req.token != token {
        return Response::err(
            code::BAD_TOKEN,
            "实例令牌不符（可能连到了另一个 Driftlet 实例）",
        );
    }
    // 写操作留审计痕迹（app_log 会收进日志窗口）。args 只记条数与首项摘要，
    // 不把用户路径整段抄进日志——里面可能有敏感目录名。
    if Op::parse(&req.op).map(|o| o.tier()) == Some(Tier::Write) {
        log::info!("cli-audit: op={} args={}", req.op, arg_summary(&req.args));
    }
    let Some(op) = Op::parse(&req.op) else {
        log::warn!("cli: rejected unknown op {:?}", req.op);
        return Response::err(code::UNKNOWN_OP, format!("未知命令：{}", req.op));
    };
    if op.tier() == Tier::Write && !control_enabled(app) {
        log::warn!("cli: write op {} refused — control disabled", op.name());
        return Response::err(
            code::CONTROL_DISABLED,
            "命令行控制未开启：在管理器「设置」里打开「允许命令行控制本机 Driftlet」",
        );
    }
    dispatch(app, op, req.args)
}

/// 写操作总开关。设置项在笔 ② 落地，这里先按"默认关"读配置。
fn control_enabled(app: &AppHandle) -> bool {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    cfg.cli_control_enabled
}

fn dispatch(app: &AppHandle, op: Op, args: serde_json::Value) -> Response {
    match op {
        Op::Status => status(app, args),
        // 其余 op 在后续笔次实现；先给出明确错误，不静默成功
        other => Response::err(
            code::EXEC_FAILED,
            format!("{} 尚未在本版本实现", other.name()),
        ),
    }
}

/// `status`：只读快照，供 agent 判断"连的是哪个实例、现在装着什么"。
fn status(app: &AppHandle, _args: serde_json::Value) -> Response {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let loaded: Vec<String> = state.registry.loaded_ids();
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    Response::ok(serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "channel": if cfg!(debug_assertions) { "dev" } else { "prod" },
        "pipe": cli_proto::pipe_name(),
        "lang": state.lang(),
        "loaded": loaded,
        "cliControlEnabled": cfg.cli_control_enabled,
    }))
}

/// 客户端侧读 token：按与宿主相同的解析顺序找配置目录（exe 旁 config/ 优先，
/// 受保护根回退 %APPDATA%）。找不到即视为"没有可连的实例"。
pub fn read_token() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.to_path_buf();
    let candidates = [dir.join("config"), {
        let appdata = std::env::var("APPDATA").ok()?;
        std::path::PathBuf::from(appdata)
            .join("com.driftlet.app")
            .join("config")
    }];
    for c in candidates.iter() {
        if let Ok(raw) = std::fs::read_to_string(c.join(cli_proto::TOKEN_FILE)) {
            let t = raw.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}
