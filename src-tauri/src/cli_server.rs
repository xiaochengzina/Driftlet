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

// ── 撤销栈 ──────────────────────────────────────────────────────────

/// 一条可撤销动作的逆操作。只做**可靠**的逆：load 与 unload 互为逆操作，
/// set-setting 记覆盖前的旧值（原本没有覆盖项就删回清单默认），install 仅
/// 在「装前该 id 不存在」时以 RemoveSkin 作逆；覆盖安装的旧版本内容我们手上
/// 没有，remove 删的是用户的文件，backup-import 是整体覆盖——这三种不给撤销。
#[derive(Debug, Clone)]
pub enum Inverse {
    LoadSkin(String),
    UnloadSkin(String),
    SetSetting {
        skin: String,
        key: String,
        /// None = 改动前该项没有覆盖值，撤销即删掉覆盖回到清单默认
        prev: Option<serde_json::Value>,
    },
    /// 撤销一次「全新安装」：把刚装进来的目录删掉。覆盖安装不产生这项
    /// （逆操作要还原用户的旧版本，我们手上只有新内容）。
    RemoveSkin(String),
    /// 撤销一次套用布局：把「套用之前现场捕获的那份布置」再应用一次。
    ApplyLayout(crate::skin::types::LayoutPreset),
    /// 撤销一次窗口配置改动：把改前**那几个键**的原值回填（键写法跟着用户当时
    /// 写的走，`placement` 与 `always_on_top` 不会同时进 patch 而自相矛盾）。
    SetWindow {
        skin: String,
        prev: serde_json::Map<String, serde_json::Value>,
    },
}

/// 撤销栈只在进程内有效（应用重启即清空）：CLI 的写操作是即时可见的桌面变化，
/// 重启后再撤销没有意义，也不值得为此引入持久化状态。
static UNDO_STACK: std::sync::Mutex<Vec<(u64, Inverse)>> = std::sync::Mutex::new(Vec::new());
static UNDO_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn push_undo(inv: Inverse) -> u64 {
    let id = UNDO_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if let Ok(mut st) = UNDO_STACK.lock() {
        st.push((id, inv));
        // 只留最近 20 条，避免长时间运行无界增长
        if st.len() > 20 {
            let excess = st.len() - 20;
            st.drain(..excess);
        }
    }
    id
}

// ── 待确认表 ──────────────────────────────────────────────────────────

/// 一条待确认的写操作：目标文件 + 声明时的内容哈希。
/// 哈希是为了让「确认的那份」与「执行的那份」必须是同一份内容——包在两步之间
/// 被换掉即失效（与 install 那条 TOCTOU 收口同一思路）。
struct PendingConfirm {
    path: std::path::PathBuf,
    digest: String,
    expires: std::time::Instant,
}

/// 同样只在进程内有效。TTL 与上限都是防长时间运行无界增长。
const CONFIRM_TTL_SECS: u64 = 300;
const CONFIRM_CAP: usize = 8;
static PENDING_CONFIRM: std::sync::Mutex<Vec<(String, PendingConfirm)>> =
    std::sync::Mutex::new(Vec::new());

fn issue_confirm(path: std::path::PathBuf, digest: String) -> String {
    let id = uuid::Uuid::new_v4().simple().to_string();
    if let Ok(mut st) = PENDING_CONFIRM.lock() {
        let now = std::time::Instant::now();
        st.retain(|(_, p)| p.expires > now);
        while st.len() >= CONFIRM_CAP {
            st.remove(0);
        }
        st.push((
            id.clone(),
            PendingConfirm {
                path,
                digest,
                expires: now + std::time::Duration::from_secs(CONFIRM_TTL_SECS),
            },
        ));
    }
    id
}

/// 取走待确认项（一次性：确认过即失效，不能拿同一个 id 重复导入）。
fn take_confirm(id: &str) -> Result<PendingConfirm, String> {
    let mut st = PENDING_CONFIRM.lock().unwrap_or_else(|e| e.into_inner());
    let now = std::time::Instant::now();
    st.retain(|(_, p)| p.expires > now);
    match st.iter().position(|(i, _)| i == id) {
        Some(idx) => Ok(st.remove(idx).1),
        None => Err(
            "confirmation id not found, already used, or expired - run backup-import again"
                .to_string(),
        ),
    }
}

/// 供 CLI 的 undo 与管理器通知栏的"撤销"按钮共用。一次性——成功即出栈，
/// 不能反复撤销同一动作。返回的文案跟随 UI 语言：它既进命令行输出，
/// 也直接显示在管理器通知栏里。
///
/// 必须是 async 而不是同步 `block_on(impl)`：管理器的撤销命令若写成同步
/// `#[tauri::command] fn`，Tauri 会在 IPC 处理线程上执行它，`block_on` 里再等
/// 主线程完成建窗就死锁（实测：撤销按钮点下去皮肤不回来、后续 CLI 写操作一起挂）。
pub async fn undo_action(app: &tauri::AppHandle, id: u64) -> Result<String, String> {
    use tauri::Manager;
    let inv = {
        let mut st = UNDO_STACK.lock().unwrap_or_else(|e| e.into_inner());
        match st.iter().position(|(i, _)| *i == id) {
            Some(idx) => st.remove(idx).1,
            None => {
                return Err(crate::i18n::tr(
                    &app.state::<crate::AppState>().lang(),
                    crate::i18n::Key::CliUndoGone,
                )
                .to_string());
            }
        }
    };
    let lang = app.state::<crate::AppState>().lang();
    let res = match inv {
        Inverse::LoadSkin(sid) => crate::commands::load_skin_guarded(app.clone(), sid.clone())
            .await
            .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoLoaded, &[&sid])),
        Inverse::UnloadSkin(sid) => crate::commands::unload_skin_guarded(app.clone(), sid.clone())
            .await
            .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoUnloaded, &[&sid])),
        Inverse::SetSetting { skin, key, prev } => {
            let label = crate::i18n::trf(&lang, crate::i18n::Key::CliUndoSetting, &[&skin, &key]);
            let r = match prev {
                Some(v) => {
                    crate::commands::write_skin_custom_setting(app, skin.clone(), key.clone(), v)
                        .map(|_| ())
                }
                None => crate::commands::clear_skin_custom_setting(app, skin, key),
            };
            r.map(|_| label)
        }
        Inverse::RemoveSkin(sid) => {
            crate::commands::remove_skin_impl(app.clone(), sid.clone(), false)
                .await
                .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoRemoved, &[&sid]))
        }
        Inverse::ApplyLayout(preset) => {
            let n = preset.skins.len().to_string();
            crate::commands::apply_layout_preset(app, &preset)
                .await
                .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoLayout, &[&n]))
        }
        Inverse::SetWindow { skin, prev } => crate::skin_api::apply_window_patch(app, &skin, &prev)
            .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoWindow, &[&skin])),
    };
    res
}

/// CLI 自己产生的记录统一走 source=`cli`（而不是 `backend`）。
///
/// 为什么要独立：`app_log` 只把 Warn 及以上收进日志窗口缓冲（审计行必须留痕，
/// 见《关键机制》），可一旦混进 `backend`，只要用过命令行，日志窗口就永远
/// "有警告"——真实警告被几十条审计行淹掉（1.3.0 实测 45 条全是审计行）。
/// 分源之后：留痕不变，界面与 `logs` 都能一键滤掉。
///
/// 不走 `log::warn!` 是因为那条路把 source 定死成 `backend`；这里自己补一行
/// stderr（等价于自定义 logger 原来的开发期可见性），再直接入缓冲。
fn cli_note(msg: impl Into<String>) {
    let msg = msg.into();
    eprintln!("[WARN][driftlet_lib::cli] {msg}");
    crate::app_log::push(crate::app_log::LogLevel::Warn, "cli", msg);
}

/// 常规写操作流水：Info 级。
///
/// `app_log::push` 本身没有级别闸（闸门在自定义 logger 里，只挡 `log::*` 那条
/// 路），所以 Info 级**照样进日志窗口缓冲**、照样能被 `driftlet.exe logs` 读到
/// ——记录不丢，只是不再冒充「警告」，日志窗口的级别开关与 `logs … info|warn`
/// 都能把它滤掉。他 1.3.0 定案：审计是流水，不该占用警告的位置。
fn cli_audit(msg: impl Into<String>) {
    let msg = msg.into();
    eprintln!("[INFO][driftlet_lib::cli] {msg}");
    crate::app_log::push(crate::app_log::LogLevel::Info, "cli", msg);
}

/// 审计日志用的参数摘要：只暴露条数与每项长度，不落用户路径原文。
fn arg_summary(args: &serde_json::Value) -> String {
    match args.as_array() {
        Some(list) if list.is_empty() => "[]".to_string(),
        Some(list) => {
            let lens: Vec<String> = list
                .iter()
                .map(|v| {
                    let n = v
                        .as_str()
                        .map(str::len)
                        .unwrap_or_else(|| v.to_string().len());
                    n.to_string()
                })
                .collect();
            format!("{} arg(s), lengths {}", list.len(), lens.join("/"))
        }
        None => "not an array".to_string(),
    }
}

/// 处理一条请求。纯函数便于单测（不碰管道）。
pub fn handle_request(app: &AppHandle, token: &str, line: &str) -> Response {
    let req: cli_proto::Request = match serde_json::from_str(line) {
        Ok(r) => r,
        Err(_) => {
            return Response::err(
                code::BAD_REQUEST,
                "request is not a single line of valid JSON",
            );
        }
    };
    if req.v != cli_proto::PROTOCOL_VERSION {
        return Response::err(
            code::BAD_REQUEST,
            format!(
                "protocol version mismatch: expected {}, got {}",
                cli_proto::PROTOCOL_VERSION,
                req.v
            ),
        );
    }
    if req.token != token {
        return Response::err(
            code::BAD_TOKEN,
            "instance token mismatch (you may be talking to a different Driftlet instance)",
        );
    }
    // 写操作留审计痕迹，**必须 Warn 级**：app_log 只把 Warn 及以上 push 进日志
    // 窗口缓冲（Info 级操作流水仅到 stderr，见《关键机制》「日志窗口与 app_log」），
    // 而这条恰恰是用户没在界面上点过的改动——「谁动了我的桌面」唯一可查的记录。
    // args 只记条数与每项长度，不把用户路径整段抄进日志（里面可能有敏感目录名）。
    if Op::parse(&req.op).map(|o| o.tier()) == Some(Tier::Write) {
        cli_audit(format!(
            "cli-audit: op={} args={}",
            req.op,
            arg_summary(&req.args)
        ));
    }
    let Some(op) = Op::parse(&req.op) else {
        cli_note(format!("cli: rejected unknown op {:?}", req.op));
        return Response::err(code::UNKNOWN_OP, format!("unknown command: {}", req.op));
    };
    if op.tier() == Tier::Write && !control_enabled(app) {
        cli_note(format!(
            "cli: write op {} refused — control disabled",
            op.name()
        ));
        return Response::err(
            code::CONTROL_DISABLED,
            "command-line control is off: enable 'Allow command-line control of this Driftlet' in the manager under Settings -> Advanced",
        );
    }
    dispatch(app, op, req.args, req.cwd.as_deref())
}

/// 写操作总开关。设置项在笔 ② 落地，这里先按"默认关"读配置。
fn control_enabled(app: &AppHandle) -> bool {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    cfg.cli_control_enabled
}

fn dispatch(app: &AppHandle, op: Op, args: serde_json::Value, cwd: Option<&str>) -> Response {
    match op {
        Op::Status => status(app, args),
        Op::List => list(app, args),
        Op::Load | Op::Unload => skin_toggle(app, op, args),
        Op::SetSetting => set_setting(app, args),
        Op::Window => window(app, args),
        Op::SetWindow => set_window(app, args),
        Op::SendEvent => send_event(app, args),
        Op::Logs => logs(app, args),
        Op::Install => install(app, args),
        Op::Remove => remove(app, args, cwd),
        Op::ApplyLayout => apply_layout(app, args),
        Op::Layouts => layouts(app, args),
        Op::BackupExport => backup_export(app, args),
        Op::BackupImport => backup_import(app, args),
        Op::Confirm => confirm(app, args),
        Op::Undo => undo(app, args),
        // 刻意不留兜底分支：Op 加成员而这里没接，编译期就红
        //（cli_proto.rs 头注的同一条理由）
    }
}

/// `list <skin-id>` 的 schema 视图：**当前值与来源并进每一项**，不再并列一个
/// `values` 对象。1.3.0 实机教训——并列形状下，按 schema 数组逐项找 `.value`
/// 的调用方（人和 agent 都一样）会把 `default` 读成用户当前值，维护者本人
/// 据此误判过一次「设置没生效」。`source` 再补一刀：即便值与默认相同，
/// 也看得出它是覆盖来的还是清单里就写的。
///
/// password 类的值不外传：`list` 是只读 op、不受控制面开关限制，把它放进随时
/// 可读的端点等于多一条明文出口（磁盘上同用户本可读，但没必要替主动查询再聚合
/// 一次）。
pub(crate) fn settings_view(
    manifest: &crate::skin::types::SkinManifest,
    overrides: &serde_json::Map<String, serde_json::Value>,
) -> Vec<serde_json::Value> {
    use crate::skin::loader::setting_value_matches;
    use crate::skin::types::SkinSettingKind;
    let effective = crate::skin::loader::effective_settings(manifest, Some(overrides));
    manifest
        .settings
        .iter()
        .map(|d| {
            let source = match overrides.get(&d.key) {
                Some(v) if setting_value_matches(d.kind, v) => "override",
                _ => "default",
            };
            let value = match d.kind {
                SkinSettingKind::Password => serde_json::Value::String("••••••".into()),
                _ => effective
                    .get(&d.key)
                    .cloned()
                    .unwrap_or(serde_json::Value::Null),
            };
            // 清单里写的默认值同罪：password 项连 default 一起掩，否则值掩了、
            // 作者填的明文默认还在同一行上原样出口
            let default = match d.kind {
                SkinSettingKind::Password if d.default.is_some() => {
                    serde_json::Value::String("••••••".into())
                }
                _ => d.default.clone().unwrap_or(serde_json::Value::Null),
            };
            serde_json::json!({
                "key": d.key,
                "type": d.kind,
                "value": value,
                "source": source,
                "default": default,
                "min": d.min,
                "max": d.max,
                "options": d.options.iter().map(|o| o.value.clone()).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// `list [skin-id]`：不带参数 = 皮肤清单（id / 名称 / 版本 / 是否已加载）；
/// 带 id = 该皮肤的设置项 schema 与有效值。agent 调 `set-setting` 前要靠
/// 后者发现 key、类型与取值范围，否则只能靠猜。
fn list(app: &AppHandle, args: serde_json::Value) -> Response {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let loaded: Vec<String> = state.registry.loaded_ids();
    let lang = state.lang();
    let scanned = crate::skin::loader::scan_skins_directory(&state.skins_dir);
    let want = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str());

    if let Some(sid) = want {
        let Some(skin) = scanned.iter().find(|s| s.id == sid) else {
            return Response::err(code::BAD_REQUEST, format!("no skin '{}'", sid));
        };
        let overrides = crate::skin::settings::load_skin_settings(&skin.directory);
        return Response::ok(serde_json::json!({
            "id": skin.id,
            "loaded": loaded.contains(&skin.id),
            "settings": settings_view(&skin.manifest, &overrides),
        }));
    }

    let infos = crate::skin::loader::build_skin_info_list(&scanned, &loaded, &[]);
    let items: Vec<serde_json::Value> = infos
        .iter()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "name": skin_schema::pick_skin_text(&lang, Some(s.name_zh.as_str()), s.name_en.as_deref()),
                "version": s.version,
                "loaded": loaded.contains(&s.id),
            })
        })
        .collect();
    Response::ok(serde_json::json!({ "skins": items }))
}

/// `load` / `unload`：复用命令层带生命周期锁的实现（与右键菜单、管理器加载同
/// 一条路），成功后压撤销项，并通知管理器弹可撤销 toast。
/// 状态没变时两个 impl 各自返回 Err（皮肤已加载 / 未加载），所以成功即代表
/// 桌面真的变了，一律压撤销项。
fn skin_toggle(app: &AppHandle, op: Op, args: serde_json::Value) -> Response {
    let Some(sid) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(
            code::BAD_REQUEST,
            format!("{} needs a skin id argument", op.name()),
        );
    };
    let is_load = matches!(op, Op::Load);
    let res = if is_load {
        tauri::async_runtime::block_on(crate::commands::load_skin_guarded(
            app.clone(),
            sid.to_string(),
        ))
    } else {
        tauri::async_runtime::block_on(crate::commands::unload_skin_guarded(
            app.clone(),
            sid.to_string(),
        ))
    };
    match res {
        Ok(()) => {
            let undo_id = Some(push_undo(if is_load {
                Inverse::UnloadSkin(sid.to_string())
            } else {
                Inverse::LoadSkin(sid.to_string())
            }));
            ok_action(app, op, sid, undo_id, serde_json::Value::Null)
        }
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// 写操作成功后的统一出口：通知管理器（可撤销时给「撤销」按钮）+ 组装响应。
/// `extra` 是该 op 特有的结果字段（布局套用回 applied/skipped），没有就传 Null。
fn ok_action(
    app: &AppHandle,
    op: Op,
    target: &str,
    undo_id: Option<u64>,
    extra: serde_json::Value,
) -> Response {
    use tauri::Emitter;
    let _ = app.emit(
        "cli-action",
        serde_json::json!({ "op": op.name(), "target": target, "undoId": undo_id }),
    );
    let mut data = serde_json::json!({
        "op": op.name(),
        "target": target,
        "undoId": undo_id,
    });
    if let (Some(map), Some(more)) = (data.as_object_mut(), extra.as_object()) {
        for (k, v) in more {
            map.insert(k.clone(), v.clone());
        }
    }
    Response::ok(data)
}

/// 命令行原文 → 候选值（按顺序试）。先按 JSON 解析；解析不出就整段当文本；
/// 解析成非文本但被类型校验拒绝时（文本设置项的值写成 `123`）再退一次文本。
/// 刻意不去枚举「哪些 type 是字符串类」——那份知识只在 validate_custom_setting
/// 里有一份，抄第二份就会漂移。
fn value_candidates(raw: &str) -> Vec<serde_json::Value> {
    match serde_json::from_str::<serde_json::Value>(raw) {
        Ok(v @ serde_json::Value::String(_)) => vec![v],
        Ok(v) => vec![v, serde_json::Value::String(raw.to_string())],
        Err(_) => vec![serde_json::Value::String(raw.to_string())],
    }
}

/// `set-setting <skin-id> <key> <value>`：写皮肤设置覆盖项。
/// 撤销项记改动前的覆盖值；原本没有覆盖项时撤销 = 删回清单默认。
fn set_setting(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(list) = args.as_array().filter(|a| a.len() >= 3) else {
        return Response::err(
            code::BAD_REQUEST,
            "set-setting needs three arguments: <skin id> <setting key> <value>",
        );
    };
    let (Some(sid), Some(key)) = (list[0].as_str(), list[1].as_str()) else {
        return Response::err(code::BAD_REQUEST, "skin id and setting key must be strings");
    };
    let Some(raw) = list[2].as_str() else {
        return Response::err(
            code::BAD_REQUEST,
            "the value must be given as a string argument",
        );
    };
    // 每个候选各自试；失败时保留**最后**一次的报错——它对应更宽松的文本解释，
    // 对用户更有指示性（"需要数字" 比 "需要字符串" 更接近真实原因）
    let mut last_err = String::new();
    for cand in value_candidates(raw) {
        match crate::commands::write_skin_custom_setting(
            app,
            sid.to_string(),
            key.to_string(),
            cand,
        ) {
            Ok(prev) => {
                let target = format!("{}:{}", sid, key);
                let undo_id = Some(push_undo(Inverse::SetSetting {
                    skin: sid.to_string(),
                    key: key.to_string(),
                    prev,
                }));
                return ok_action(
                    app,
                    Op::SetSetting,
                    &target,
                    undo_id,
                    serde_json::Value::Null,
                );
            }
            Err(e) => last_err = e,
        }
    }
    // 撞上宿主窗口属性名时指路。原文「皮肤 'x' 没有设置项 'always_on_top'」会把
    // 作者推向「那我在 skin.json 里加一个重复设置项吧」——置顶、透明度、位置尺寸
    // 本来就是宿主通用能力，不该由皮肤重新声明（1.3.0 实测踩点）。
    // 走到这里说明该 key 确实没在 manifest 里声明过（声明了就成功了），指路不会错。
    const HOST_WINDOW_KEYS: &[&str] = &[
        "always_on_top",
        "on_desktop",
        "placement",
        "opacity",
        "click_through",
        "position_locked",
        "resizable",
        "zoom",
        "edge_snap",
        "snap_gap",
        "x",
        "y",
        "width",
        "height",
    ];
    if HOST_WINDOW_KEYS.contains(&key) {
        return Response::err(
            code::EXEC_FAILED,
            format!(
                "{last_err} — \"{key}\" is a host window property, not a skin setting:                  change it with `driftlet.exe set-window {sid} {key}=<value>`                  (only keys declared in skin.json go through set-setting)"
            ),
        );
    }
    Response::err(code::EXEC_FAILED, last_err)
}

/// `install <包路径>`：装一个 .dskin。撤销只在**装前该 id 不存在**时给；
/// 覆盖安装的逆操作要还原用户旧版本，我们手上只有新内容，所以不给撤销。
fn install(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(path) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(code::BAD_REQUEST, "install needs the path to a .dskin file");
    };
    if !std::path::Path::new(path).is_file() {
        return Response::err(
            code::BAD_REQUEST,
            format!("skin package not found: {}", path),
        );
    }
    let res = tauri::async_runtime::block_on(crate::commands::install_skin_package_impl(
        app.clone(),
        path.to_string(),
    ));
    match res {
        Ok((info, pre_existed)) => {
            let undo_id = if pre_existed {
                None
            } else {
                Some(push_undo(Inverse::RemoveSkin(info.id.clone())))
            };
            ok_action(app, Op::Install, &info.id, undo_id, serde_json::Value::Null)
        }
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `remove <皮肤 id>`：删除皮肤目录。明确不提供撤销——皮肤是用户的文件，
/// 装回来得有原包，命令行没有义务留那份内容。
/// 调用方的当前目录是否就在要删的文件夹里（或其内）。Windows 路径不分大小写，
/// 且必须按**路径分量**比，不能用前缀字符串——`D:\skins\foo2` 不该被判成
/// `D:\skins\foo` 之内。纯函数便于单测。
fn caller_holds_folder(cwd: Option<&str>, folder: &std::path::Path) -> bool {
    let Some(cwd) = cwd else {
        return false;
    };
    let cwd = std::path::Path::new(cwd);
    let mut a = folder.components().peekable();
    let mut b = cwd.components().peekable();
    while let (Some(x), Some(y)) = (a.next(), b.next()) {
        if a.peek().is_none() {
            // 目标目录已比完 = folder 是 cwd 的祖先或同名
            return x.as_os_str().eq_ignore_ascii_case(y.as_os_str());
        }
        if x.as_os_str().to_string_lossy() == "." {
            continue;
        }
        if !x.as_os_str().eq_ignore_ascii_case(y.as_os_str()) {
            return false;
        }
    }
    false
}

/// 延迟登记结果：清单里出现「这个文件夹」或它的让位副本时回显其名字。
/// `folder` 必须由调用方在**动手之前**取——延迟路径会把文件夹里的 `skin.json`
/// 改名，之后扫描再也看不见它（1.3.0 实测第一版就栽在这里，回显恒为空）。
fn deferred_folder(app: &AppHandle, folder: Option<&str>) -> String {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let pending = crate::commands::read_pending_removals(&state.config_dir);
    let candidates: Vec<String> = folder
        .map(|f| vec![f.to_string(), format!(".removed-{}", f)])
        .unwrap_or_default();
    pending
        .iter()
        .find(|n| candidates.iter().any(|c| c == *n))
        .cloned()
        .unwrap_or_default()
}

/// `remove <皮肤 id> [--defer]`。
fn remove(app: &AppHandle, args: serde_json::Value, cwd: Option<&str>) -> Response {
    use tauri::Manager;
    let Some(sid) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(code::BAD_REQUEST, "remove needs a skin id");
    };
    let defer = args
        .as_array()
        .map(|a| a.iter().skip(1).any(|v| v.as_str() == Some("--defer")))
        .unwrap_or(false);
    // 动手之前取文件夹名（延迟路径改完清单文件后扫描就看不见它了）
    let folder_before = {
        use tauri::Manager;
        let state = app.state::<crate::AppState>();
        crate::skin::loader::scan_skins_directory(&state.skins_dir)
            .into_iter()
            .find(|sk| sk.id == sid)
            .and_then(|sk| {
                sk.directory
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
            })
    };
    let res = tauri::async_runtime::block_on(crate::commands::remove_skin_impl(
        app.clone(),
        sid.to_string(),
        defer,
    ));
    match res {
        Ok(()) => ok_action(
            app,
            Op::Remove,
            sid,
            None,
            serde_json::json!({ "deferredFolder": deferred_folder(app, folder_before.as_deref()) }),
        ),
        Err(e) => {
            // 「关掉把当前目录落在里面的窗口」这句提示对人是够的，对 agent 不够：
            // 占用者往往就是发起方自己的 shell（实测会话 CWD = 皮肤目录）。服务端
            // 看不到调用方的 CWD，所以客户端随请求带上，这里比对后点名。
            let state = app.state::<crate::AppState>();
            let held = crate::skin::loader::scan_skins_directory(&state.skins_dir)
                .into_iter()
                .find(|sk| sk.id == sid)
                .map(|sk| caller_holds_folder(cwd, &sk.directory))
                .unwrap_or(false);
            let mut msg = e;
            if held {
                msg.push_str(&format!(
                    " — your own current directory is inside that folder ({}); \
                     change out of it and retry, or use: {}",
                    cwd.unwrap_or_default(),
                    code::DEFER_HINT
                ));
            }
            Response::err(code::EXEC_FAILED, msg)
        }
    }
}

/// 事件名的字符集与加前缀规则（宿主命名空间 `desk-*` 因此撞不上）。纯函数便于单测。
fn cli_event_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 64 {
        return Err("an event name needs 1-64 characters".to_string());
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        return Err(format!(
            "event name may only use letters, digits, '-', '_' and '.': got '{raw}'"
        ));
    }
    Ok(format!("x-cli-{name}"))
}

/// detail 载荷：返回**要嵌进脚本的 JSON 文本**。整段能按 JSON 解析就原样用你
/// 给的文本，解析不了就包成 `{"text": …}`。上限 64 KB——这条通道是给皮肤信号的，
/// 不该变成搬运数据的口子。
///
/// 为什么不做「解析成 Value 再序列化」：serde_json 没开 `preserve_order`，对象进
/// 的是 BTreeMap → **键序被按字典序重排**（实测传 `note,n` 皮肤收到 `n,note`）。
/// 按字符串比对的皮肤会踩。所以这里只**校验**能解析，落地用原文；不开全局
/// preserve_order（那会让 config.json 与所有 IPC 对象的键序一起变，diff 噪声铺满全仓）。
fn cli_event_payload(raw: Option<&str>) -> Result<String, String> {
    let Some(text) = raw else {
        return Ok("{}".to_string());
    };
    let chars = text.chars().count();
    if chars > 65_536 {
        return Err(format!(
            "the event payload is too long ({chars} characters; the limit is 65536)"
        ));
    }
    Ok(match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => text.to_string(),
        Err(_) => serde_json::json!({ "text": text }).to_string(),
    })
}

/// `send-event <皮肤 id> <事件名> [json]`：向**已加载**的皮肤页面投递一条自定义
/// 事件（皮肤侧监听名 = `x-cli-<事件名>`）。
fn send_event(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(items) = args.as_array() else {
        return Response::err(
            code::BAD_REQUEST,
            "send-event needs: <skin id> <event name> [json payload]",
        );
    };
    let (Some(sid), Some(raw_name)) = (
        items.first().and_then(|v| v.as_str()),
        items.get(1).and_then(|v| v.as_str()),
    ) else {
        return Response::err(code::BAD_REQUEST, "skin id and event name must be strings");
    };
    let name = match cli_event_name(raw_name) {
        Ok(n) => n,
        Err(e) => return Response::err(code::BAD_REQUEST, e),
    };
    let detail = match cli_event_payload(items.get(2).and_then(|v| v.as_str())) {
        Ok(d) => d,
        Err(e) => return Response::err(code::BAD_REQUEST, e),
    };
    match crate::commands::send_skin_event(app, sid, &name, &detail) {
        // 没有可靠逆操作：皮肤收到事件后做了什么，宿主不知道，所以不给 undoId
        Ok(()) => ok_action(
            app,
            Op::SendEvent,
            sid,
            None,
            serde_json::json!({ "event": name }),
        ),
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// config.json。
/// `layouts`：列出布局方案。补这条的理由见 `cli_proto::Op::Layouts`——id 形如
/// `l-<毫秒时间戳>`，人手打不出来，命令行此前没有任何途径读到它。
fn layouts(app: &AppHandle, _args: serde_json::Value) -> Response {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let items: Vec<serde_json::Value> = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .layouts
        .iter()
        .map(|l| {
            serde_json::json!({
                "id": l.id,
                "name": l.name,
                "skins": l.skins.len(),
            })
        })
        .collect();
    Response::ok(serde_json::json!({ "layouts": items }))
}

/// 把用户给的 id 或名字折成一个布局。**id 先精确命中**，其次按名字精确命中；同名
/// 多条一律拒绝并列出各条 id，不猜——猜错是把整套桌面摆到别处去，不是「稍微偏一点」。
/// 纯函数，三档判据由单测钉住。
fn resolve_layout<'a>(
    list: &'a [crate::skin::types::LayoutPreset],
    want: &str,
) -> Result<&'a crate::skin::types::LayoutPreset, String> {
    if let Some(hit) = list.iter().find(|l| l.id == want) {
        return Ok(hit);
    }
    let by_name: Vec<&crate::skin::types::LayoutPreset> =
        list.iter().filter(|l| l.name == want).collect();
    match by_name.len() {
        1 => Ok(by_name[0]),
        0 if list.is_empty() => Err("no layout preset saved yet".to_string()),
        0 => Err(format!(
            "no layout preset matches '{want}' (run `driftlet.exe layouts` to list them)"
        )),
        n => Err(format!(
            "{n} presets share the name '{want}' - name is ambiguous, pass one of the ids: {}",
            by_name
                .iter()
                .map(|l| l.id.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// `apply-layout <布局 id 或名字>`：套用命名布局。套用**之前**先现场捕获当前布置，
/// 撤销就是把那份快照再应用一次（快照不落进 cfg.layouts，不污染用户的方案列表）。
/// id 与名字都收，判据见 `resolve_layout`。
fn apply_layout(app: &AppHandle, args: serde_json::Value) -> Response {
    use tauri::Manager;
    let Some(want) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(
            code::BAD_REQUEST,
            "apply-layout needs a layout preset id or name (run `driftlet.exe layouts`)",
        );
    };
    let state = app.state::<crate::AppState>();
    // id 与名字都收：交给命令层的仍是解析出的 id（它的契约是 id，管理器面板走的
    // 是同一条 apply_layout_impl）
    let lid = {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        match resolve_layout(&cfg.layouts, want) {
            Ok(p) => p.id.clone(),
            Err(e) => return Response::err(code::BAD_REQUEST, e),
        }
    };
    // 撤销项必须在套用**之前**捕获现场，否则改完就读不到改前布置了
    let snapshot = crate::commands::snapshot_current_layout(&state);
    let res = tauri::async_runtime::block_on(crate::commands::apply_layout_impl(app, lid.as_str()));
    match res {
        Ok(outcome) => {
            let undo_id = Some(push_undo(Inverse::ApplyLayout(snapshot)));
            ok_action(
                app,
                Op::ApplyLayout,
                &lid,
                undo_id,
                serde_json::json!({
                    "applied": outcome.applied,
                    "skipped": outcome.skipped,
                }),
            )
        }
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `backup-export <目标 .zip 路径>`：把 config + skins 打成备份包写到指定路径。
/// 不提供撤销——它只在磁盘上新建一个文件，删它属于用户自己的文件管理。
fn backup_export(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(dest) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(
            code::BAD_REQUEST,
            "backup-export needs a destination zip path",
        );
    };
    let path = std::path::Path::new(dest);
    // 只挡明显的误用：扩展名与父目录存在。路径本身由用户自己给，
    // 控制面开关开着他就要能导出到任意可写位置。
    if path
        .extension()
        .map(|e| !e.eq_ignore_ascii_case("zip"))
        .unwrap_or(true)
    {
        return Response::err(
            code::BAD_REQUEST,
            "the backup destination must be a .zip file",
        );
    }
    if !path.parent().is_some_and(|p| p.exists()) {
        return Response::err(
            code::BAD_REQUEST,
            "the directory for the backup destination does not exist",
        );
    }
    let res =
        tauri::async_runtime::block_on(crate::commands::export_backup_to(app, dest.to_string()));
    match res {
        Ok(()) => ok_action(app, Op::BackupExport, dest, None, serde_json::Value::Null),
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `backup-import <备份 zip 路径>`：**不执行导入**，只把包内皮肤与权限声明摊出来
/// 并发一个确认 id；真正执行是 `confirm <id>`。
///
/// 这条前置对齐管理器侧「安装/导入向导先展示权限声明」的口径（复审 A-M2）。
/// 但要如实说清：它是**防误操作**，不是权限边界——同用户进程照样能读第一步的
/// 响应再发 confirm。挡住的是"一条命令顺手把用户全部配置与皮肤覆盖掉"。
/// 不提供撤销：覆盖之后旧状态已不在手上，想可回退就自己先 `backup-export`。
fn backup_import(app: &AppHandle, args: serde_json::Value) -> Response {
    use tauri::Manager;
    let Some(src) = first_str(&args) else {
        return Response::err(code::BAD_REQUEST, "backup-import needs a backup zip path");
    };
    let path = std::path::PathBuf::from(src);
    if !path.is_file() {
        return Response::err(code::BAD_REQUEST, format!("backup file not found: {}", src));
    }
    let lang = app.state::<crate::AppState>().lang();
    // 先解包校验：包本身不合法就没必要走确认这一步
    let inspection = match crate::backup::inspect_backup(&path, &lang) {
        Ok(v) => v,
        Err(e) => return Response::err(code::EXEC_FAILED, e),
    };
    let digest = match crate::update::sha256_file(&path) {
        Ok(d) => d,
        Err(e) => return Response::err(code::EXEC_FAILED, e),
    };
    let skins: Vec<serde_json::Value> = inspection
        .skins
        .iter()
        .map(|s| {
            serde_json::json!({
                "id": s.id,
                "version": s.version,
                "permissions": s.permissions,
            })
        })
        .collect();
    let id = issue_confirm(path, digest);
    Response::err_with_data(
        code::CONFIRM_REQUIRED,
        format!(
            "backup import would overwrite your current settings and skins \
             ({} skins in the package) - nothing was imported. To proceed, run: \
             driftlet.exe confirm {}",
            skins.len(),
            id
        ),
        serde_json::json!({
            "op": Op::BackupImport.name(),
            "target": src,
            "confirmId": id,
            "backupAppVersion": inspection.app_version,
            "skins": skins,
        }),
    )
}

/// `confirm <id>`：执行上一步已声明、待确认的那次导入。一次性，且包内容与
/// 声明时不一致即拒（换包 = 重新走一遍声明）。
fn confirm(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(id) = first_str(&args) else {
        return Response::err(
            code::BAD_REQUEST,
            "confirm needs the confirmation id returned by backup-import",
        );
    };
    let pending = match take_confirm(id) {
        Ok(p) => p,
        Err(e) => return Response::err(code::BAD_REQUEST, e),
    };
    if !pending.path.is_file() {
        return Response::err(
            code::EXEC_FAILED,
            "the pending backup file is no longer at that path - nothing was imported",
        );
    }
    match crate::update::sha256_file(&pending.path) {
        Ok(d) if d != pending.digest => Response::err(
            code::EXEC_FAILED,
            "the backup file changed before confirmation (content hash mismatch) - nothing was imported; run backup-import again",
        ),
        Ok(_) => {
            let target = pending.path.display().to_string();
            let res = tauri::async_runtime::block_on(crate::backup::import_backup(
                app.clone(),
                &pending.path,
            ));
            // 事件按 backup-import 发：通知栏要说的是"桌面被整体覆盖了"
            match res {
                Ok(()) => ok_action(
                    app,
                    Op::BackupImport,
                    &target,
                    None,
                    serde_json::Value::Null,
                ),
                Err(e) => Response::err(code::EXEC_FAILED, e),
            }
        }
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// 取首个参数并按字符串读（客户端把所有位置参数编成 JSON 字符串）。
fn first_str(args: &serde_json::Value) -> Option<&str> {
    args.as_array().and_then(|a| a.first())?.as_str()
}

/// 取首个参数并按 u64 读。客户端把位置参数一律作为 JSON 字符串发出
/// （cli.rs::control），所以先按字符串解析，再兼容直接写数字的请求。
fn first_u64(args: &serde_json::Value) -> Option<u64> {
    u64_at(args, 0)
}

/// 第 `idx` 个位置参数取 u64（客户端一律发字符串数组，两种形态都收）。
fn u64_at(args: &serde_json::Value, idx: usize) -> Option<u64> {
    args.as_array().and_then(|a| a.get(idx)).and_then(|v| {
        v.as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| v.as_u64())
    })
}

/// `window <skin id>`：读窗口配置。键与 `set-window` 一致（读到的词就能写回去）。
fn window(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(sid) = first_str(&args) else {
        return Response::err(code::BAD_REQUEST, "window needs a skin id");
    };
    match crate::skin_api::window_config_of(app, sid) {
        Ok(info) => match serde_json::to_value(&info) {
            Ok(v) => Response::ok(v),
            Err(e) => Response::err(
                code::EXEC_FAILED,
                format!("cannot read the window config: {e}"),
            ),
        },
        // 皮肤不存在 / 参数不对都算请求问题，不是执行失败
        Err(e) => Response::err(code::BAD_REQUEST, e),
    }
}

/// 把窗口配置折成「只含这几个键」的 patch：改前用它取撤销项，改后用同一份
/// 取值给响应回显**实际落地值**（越界值会被 impl 钳制，不回显就看不出来）。
fn window_patch_of(
    info: &crate::skin_api::SkinWindowConfigInfo,
    keys: &[String],
) -> serde_json::Map<String, serde_json::Value> {
    use serde_json::json;
    let mut out = serde_json::Map::new();
    for k in keys {
        let v = match k.as_str() {
            "opacity" => json!(info.opacity),
            "zoom" => json!(info.zoom),
            "click_through" => json!(info.click_through),
            "position_locked" => json!(info.position_locked),
            "resizable" => json!(info.resizable),
            "edge_snap" => json!(info.edge_snap),
            "snap_gap" => json!(info.snap_gap),
            // x/y 是 Option：None = 从没落过位置（由宿主自动摆放）。改前是 None 时
            // 撤销没法把「未定位」写回去（patch 通道只收数字），就留着改后的位置，
            // 比塞个 null 进去让整个 patch 被拒诚实。
            "x" => match info.x {
                Some(v) => json!(v),
                None => continue,
            },
            "y" => match info.y {
                Some(v) => json!(v),
                None => continue,
            },
            "width" => json!(info.width),
            "height" => json!(info.height),
            "always_on_top" => json!(info.always_on_top),
            "on_desktop" => json!(info.on_desktop),
            // 宿只有两态，读到的两个布尔折回 placement
            "placement" => json!(if info.always_on_top { "top" } else { "desktop" }),
            _ => continue,
        };
        out.insert(k.clone(), v);
    }
    out
}

/// `set-window` 的 `key=value` 参数解析（纯函数，便于单测）。值先按 JSON 解释
/// （`true` / `100` / `0.8`），落不下的当文本——与 `set-setting` 同口径；键的
/// 合法集与取值范围由 `apply_window_patch` 那侧校验，这里只管形状。
fn parse_key_values(
    items: &[serde_json::Value],
    sid: &str,
) -> Result<(serde_json::Map<String, serde_json::Value>, Vec<String>), String> {
    let mut patch = serde_json::Map::new();
    let mut wrote: Vec<String> = Vec::new();
    for item in items {
        let Some(text) = item.as_str() else {
            return Err("each key=value must be a string argument".to_string());
        };
        let Some((key, raw)) = text.split_once('=') else {
            return Err(format!(
                "expected key=value, got \"{text}\" (see: driftlet.exe window \"{sid}\")"
            ));
        };
        let key = key.trim().to_string();
        if patch.contains_key(&key) {
            return Err(format!("key given twice: \"{key}\""));
        }
        let value = serde_json::from_str::<serde_json::Value>(raw.trim())
            .unwrap_or_else(|_| serde_json::Value::String(raw.trim().to_string()));
        patch.insert(key.clone(), value);
        wrote.push(key);
    }
    if patch.is_empty() {
        return Err(
            "set-window needs at least one key=value pair (see: driftlet.exe window <skin id>)"
                .to_string(),
        );
    }
    Ok((patch, wrote))
}

/// `set-window <skin id> <key=value> [...]`：改窗口配置。走皮肤通道同一套
/// 校验与应用（`apply_window_patch`），所以键、取值范围、两态层级口径完全一致；
/// 任一键不合法整个改动不落地。
fn set_window(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(list) = args.as_array() else {
        return Response::err(
            code::BAD_REQUEST,
            "set-window needs: <skin id> <key=value> [key=value ...]",
        );
    };
    let Some(sid) = list.first().and_then(|v| v.as_str()) else {
        return Response::err(code::BAD_REQUEST, "skin id must be a string");
    };
    let (patch, wrote) = match parse_key_values(&list[1..], sid) {
        Ok(v) => v,
        Err(e) => return Response::err(code::BAD_REQUEST, e),
    };
    // 撤销项在应用**之前**取：改完就读不到改前值了
    let prev = match crate::skin_api::window_config_of(app, sid) {
        Ok(info) => window_patch_of(&info, &wrote),
        Err(e) => return Response::err(code::BAD_REQUEST, e),
    };
    match crate::skin_api::apply_window_patch(app, sid, &patch) {
        Ok(()) => {
            let undo_id = Some(push_undo(Inverse::SetWindow {
                skin: sid.to_string(),
                prev,
            }));
            // 回显**实际落地值**：越界数字由 impl 按面板同规则钳制（opacity=9 → 1.0、
            // zoom=99 → 2.0），只回 changed 列表的话，调用方得再调一次 window 才知道
            // 自己那条命令到底改成了什么（1.3.0 实测）。读不回显不影响改动本身。
            let applied = crate::skin_api::window_config_of(app, sid)
                .map(|info| serde_json::Value::Object(window_patch_of(&info, &wrote)))
                .unwrap_or(serde_json::Value::Null);
            ok_action(
                app,
                Op::SetWindow,
                sid,
                undo_id,
                serde_json::json!({ "changed": wrote, "applied": applied }),
            )
        }
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `logs [count] [after-seq]`：读内存日志环形缓冲（后端 Warn+ 与皮肤
/// console/异常上报都在里面）。皮肤侧报错只进这个缓冲，命令行读不到就等于
/// agent 永远无法自证「没报错」——以前只能挂 CDP 取证（1.3.0 实测缺口）。
/// 档位是 Write（见 cli_proto::Op::Logs.tier 的理由）。
const LOGS_DEFAULT_ROWS: usize = 50;
const LOGS_MAX_ROWS: usize = 2000;

/// 读缓冲并分页（判据见上方的 `logs` 说明块）。
/// 从 `logs` 的位置参数里分出过滤器（顺序随意，只看形态）：纯数字 = 增量轮询的
/// after-seq；`info`/`warn`/`error` = 级别；其余 = 来源子串（`cli` 只看命令行记录、
/// `skin:` 看全部皮肤、`isles-clock` 只看某一张）。审计行与真实警告混在一个缓冲里，
/// 没有过滤就得人工翻（1.3.0 实测：用过 CLI 之后 backend/warn 一片）。
fn log_filters(items: &[serde_json::Value]) -> (u64, Option<String>, Option<String>) {
    let mut after = 0u64;
    let mut source: Option<String> = None;
    let mut level: Option<String> = None;
    for item in items {
        let Some(text) = item.as_str() else {
            continue;
        };
        let t = text.trim();
        if t.is_empty() {
            continue;
        }
        if let Ok(n) = t.parse::<u64>() {
            after = n;
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if matches!(lower.as_str(), "info" | "warn" | "error") {
            level = Some(lower);
        } else {
            source = Some(lower);
        }
    }
    (after, source, level)
}

fn logs(app: &AppHandle, args: serde_json::Value) -> Response {
    let _ = app;
    let want = u64_at(&args, 0)
        .map(|v| v as usize)
        .unwrap_or(LOGS_DEFAULT_ROWS)
        .clamp(1, LOGS_MAX_ROWS);
    // after-seq 让 agent 增量轮询：上一次答里的 newestSeq 原样传回来即可
    let rest: Vec<serde_json::Value> = args
        .as_array()
        .map(|a| a.iter().skip(1).cloned().collect())
        .unwrap_or_default();
    let (after, source, level) = log_filters(&rest);
    let all = crate::app_log::entries();
    let newest = all.last().map(|e| e.seq).unwrap_or(0);
    let fresh: Vec<&crate::app_log::LogEntry> = all
        .iter()
        .filter(|e| e.seq > after)
        .filter(|e| {
            source
                .as_deref()
                .map(|s| e.source.to_lowercase().contains(s))
                .unwrap_or(true)
        })
        .filter(|e| {
            level
                .as_deref()
                .map(|l| format!("{:?}", e.level).to_ascii_lowercase() == l)
                .unwrap_or(true)
        })
        .collect();
    // 取最新 want 条，但按时间正序输出（agent 顺着读就是事件顺序）
    let matched = fresh.len();
    let skipped = matched.saturating_sub(want);
    let page: Vec<&crate::app_log::LogEntry> = fresh.into_iter().skip(skipped).collect();
    Response::ok(serde_json::json!({
        "count": page.len(),
        "newestSeq": newest,
        "matched": matched,
        "droppedOlder": skipped,
        "entries": page
            .iter()
            .map(|e| serde_json::json!({
                "seq": e.seq,
                "tsMs": e.ts_ms,
                "level": e.level,
                "source": e.source,
                "message": e.message,
            }))
            .collect::<Vec<_>>(),
    }))
}

/// `undo`：按 id 执行逆操作。
fn undo(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(id) = first_u64(&args) else {
        return Response::err(
            code::BAD_REQUEST,
            "undo needs an undo id (from the undoId of a previous write response)",
        );
    };
    match tauri::async_runtime::block_on(undo_action(app, id)) {
        Ok(msg) => Response::ok(serde_json::json!({ "message": msg })),
        Err(e) => Response::err(code::EXEC_FAILED, e),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// 撤销命令必须保持 async。同步 `#[tauri::command] fn` 由 Tauri 在 IPC 处理
    /// 线程上执行，而撤销要等的建窗/销毁在主线程——1.3.0 开发期实测为死锁：
    /// 点「撤销」皮肤不回来，之后所有 CLI 写操作一起挂住。
    #[test]
    fn undo_command_is_async() {
        let src = include_str!("commands.rs");
        assert!(
            src.contains("pub async fn cli_undo_action("),
            "cli_undo_action 必须是 async 命令（同步版本会在 IPC 线程上 block_on 建窗死锁）"
        );
        assert!(
            !src.contains("pub fn cli_undo_action("),
            "cli_undo_action 不得退回同步命令"
        );
    }

    /// CLI 的加载/卸载必须走带生命周期串行锁的入口。直调 `_impl` 会绕开
    /// lifecycle_guards，与热重载、管理器加载竞态（见 load_skin_impl 头注，审查 M3）。
    /// 只核对 `#[cfg(test)]` 之前的实现部分：本测试自己写着被禁的文本。
    #[test]
    fn cli_skin_ops_use_guarded_entries() {
        let full = include_str!("cli_server.rs");
        let src = full
            .split("#[cfg(test)]")
            .next()
            .expect("cli_server.rs 应有实现段");
        for bare in ["commands::load_skin_impl(", "commands::unload_skin_impl("] {
            assert!(!src.contains(bare), "CLI 侧不得直调 {bare}——请用 *_guarded");
        }
        assert!(src.contains("load_skin_guarded("));
        assert!(src.contains("unload_skin_guarded("));
    }

    /// 待确认表：一次性、有上限、会过期。
    #[test]
    fn confirm_ids_are_single_use_and_bounded() {
        let a = issue_confirm(std::path::PathBuf::from("a.zip"), "da".into());
        let b = issue_confirm(std::path::PathBuf::from("b.zip"), "db".into());
        assert_ne!(a, b);
        // 取走即失效
        assert_eq!(
            take_confirm(&a).map(|p| p.path.display().to_string()),
            Ok("a.zip".to_string())
        );
        assert!(take_confirm(&a).is_err(), "同一个确认 id 不得重复使用");
        // 未取走的仍在，且 digest 随项带出
        assert_eq!(take_confirm(&b).map(|p| p.digest), Ok("db".to_string()));
        // 未知 id
        assert!(take_confirm("nope").is_err());
        // 上限：灌满后最早的被挤掉
        let mut ids = Vec::new();
        for i in 0..(CONFIRM_CAP + 3) {
            ids.push(issue_confirm(
                std::path::PathBuf::from(format!("x{i}.zip")),
                format!("d{i}"),
            ));
        }
        assert!(take_confirm(&ids[0]).is_err(), "超出上限的旧项应被淘汰");
        assert!(take_confirm(ids.last().unwrap()).is_ok());
    }

    /// 首个参数的字符串读取（客户端一律发字符串数组）。
    #[test]
    fn first_str_reads_only_the_first_string() {
        use serde_json::json;
        assert_eq!(first_str(&json!(["a", "b"])), Some("a"));
        assert_eq!(first_str(&json!([])), None);
        assert_eq!(first_str(&json!([1])), None);
        assert_eq!(first_str(&serde_json::Value::Null), None);
    }

    /// `undo` 的 id 参数：客户端发的是字符串数组，写 `driftlet.exe undo 2`
    /// 曾因为只认 JSON 数字而恒返回 bad_request。
    #[test]
    fn first_u64_accepts_string_and_number_args() {
        use serde_json::json;
        assert_eq!(first_u64(&json!(["2"])), Some(2));
        assert_eq!(first_u64(&json!([2])), Some(2));
        assert_eq!(first_u64(&json!(["2", "9"])), Some(2));
        assert_eq!(first_u64(&json!([])), None);
        assert_eq!(first_u64(&json!(["x"])), None);
        assert_eq!(first_u64(&json!(["-1"])), None);
        assert_eq!(first_u64(&serde_json::Value::Null), None);
    }

    /// `set-window` 的参数形状：值先按 JSON 解释，落不下的当文本。
    #[test]
    fn set_window_parses_key_value_pairs() {
        use serde_json::json;
        let v = |items: &[&str]| {
            parse_key_values(&items.iter().map(|s| json!(s)).collect::<Vec<_>>(), "demo")
        };
        let (patch, wrote) = v(&[
            "always_on_top=true",
            "x=-40",
            "opacity=0.8",
            "placement=top",
        ])
        .unwrap();
        assert_eq!(patch["always_on_top"], json!(true));
        assert_eq!(patch["x"], json!(-40));
        assert_eq!(patch["opacity"], json!(0.8));
        assert_eq!(patch["placement"], json!("top"));
        // 顺序原样保留，供 changed 回显
        assert_eq!(wrote, vec!["always_on_top", "x", "opacity", "placement"]);
        // 裸词当文本（值类型由 apply 那侧校验）
        let (patch, _) = v(&["edge_snap=yes"]).unwrap();
        assert_eq!(patch["edge_snap"], json!("yes"));
        // 形状问题各有明确报法，且都指回 window 这条读命令
        assert!(v(&["always_on_top"]).unwrap_err().contains("key=value"));
        assert!(v(&["x=1", "x=2"]).unwrap_err().contains("twice"));
        assert!(v(&[]).unwrap_err().contains("at least one"));
        assert!(
            v(&["x=1"])
                .map(|(p, _)| p["x"] == json!(1))
                .unwrap_or(false)
        );
    }

    /// 撤销项只带**被改的那几个键**：整份配置回填会把没动的键也重写一遍，
    /// 还会把 placement 与两个别名同时塞进 patch 触发冲突拒绝。
    #[test]
    fn undo_patch_carries_only_touched_keys() {
        let info = crate::skin_api::SkinWindowConfigInfo {
            loaded: true,
            opacity: 0.9,
            always_on_top: true,
            on_desktop: false,
            click_through: false,
            position_locked: false,
            resizable: true,
            zoom: 1.0,
            edge_snap: true,
            snap_gap: 20,
            x: Some(100),
            y: Some(200),
            width: 300,
            height: 400,
        };
        let prev = window_patch_of(
            &info,
            &["opacity".into(), "always_on_top".into(), "placement".into()],
        );
        assert_eq!(prev.len(), 3);
        assert_eq!(prev["opacity"], serde_json::json!(0.9));
        assert_eq!(prev["always_on_top"], serde_json::json!(true));
        // placement 从两个布尔折回来
        assert_eq!(prev["placement"], serde_json::json!("top"));
        // 未知键不塞进去（apply 那侧会整段拒绝，撤销不能自己先炸）
        let odd = window_patch_of(&info, &["bogus".into()]);
        assert!(odd.is_empty());
        // 改前没有落过位置（None）时不塞 null，那会让整个撤销 patch 被拒
        let unset = crate::skin_api::SkinWindowConfigInfo {
            x: None,
            y: None,
            ..info
        };
        assert!(window_patch_of(&unset, &["x".into(), "y".into()]).is_empty());
    }

    /// 「调用方自己是不是占用者」必须按**路径分量**判：前缀字符串会把
    /// `D:/skins/foo2` 误判成 `D:/skins/foo` 之内，那会把人往错的方向赶。
    /// Windows 上分量比较不分大小写（NTFS 语义）。
    #[test]
    fn holder_check_compares_path_components() {
        use std::path::Path;
        let folder = Path::new("D:/skins/foo");
        assert!(caller_holds_folder(Some("D:/skins/foo"), folder));
        assert!(caller_holds_folder(Some("D:/skins/foo/sub"), folder));
        assert!(caller_holds_folder(Some("D:/SKINS/FOO"), folder));
        // 同前缀不同目录不是持有者
        assert!(!caller_holds_folder(Some("D:/skins/foo2"), folder));
        assert!(!caller_holds_folder(Some("C:/work"), folder));
        assert!(!caller_holds_folder(None, folder));
        // 更短的 cwd 也不该命中
        assert!(!caller_holds_folder(Some("D:/skins"), folder));
    }

    /// ⭑ 审计行的级别闸（勿回归）：审计必须走 `app_log::push`，**不能**改回
    /// `log::info!`——自定义 logger 只把 Warn 及以上放进缓冲，那样等于悄悄取消
    /// 了这个记录（1.3.0 开发期实测过一次同样的坑）。降到 Info 的正确做法是
    /// 用 push(Info)：push 本身没有级别闸，Info 仍进缓冲、可按级别滤掉。
    #[test]
    fn cli_audit_still_reaches_the_log_buffer() {
        let full = include_str!("cli_server.rs");
        let src = full.split("#[cfg(test)]").next().expect("实现段");
        assert!(
            src.contains("cli_audit(format!(") || src.contains("cli_audit(\""),
            "审计调用点不见了"
        );
        let body = src
            .split("fn cli_audit(")
            .nth(1)
            .expect("cli_audit 应存在")
            .split(
                "
}
",
            )
            .next()
            .unwrap_or_default();
        assert!(
            body.contains("app_log::LogLevel::Info"),
            "审计必须是 Info 且经 app_log::push 入缓冲"
        );
        assert!(!body.contains("log::info!"), "改回 log::info! 就进不了缓冲");
    }

    /// `logs` 的过滤器只看形态、不看位置：数字=轮询水位、级别词=级别、其余=来源。
    #[test]
    fn log_filters_ignore_argument_order() {
        use serde_json::json;
        let v = |items: &[&str]| log_filters(&items.iter().map(|s| json!(s)).collect::<Vec<_>>());
        assert_eq!(v(&[]), (0, None, None));
        assert_eq!(v(&["42"]), (42, None, None));
        assert_eq!(v(&["cli", "42"]), (42, Some("cli".into()), None));
        assert_eq!(v(&["42", "WARN"]), (42, None, Some("warn".into())));
        // 位置随意
        assert_eq!(
            v(&["warn", "skin:"]),
            (0, Some("skin:".into()), Some("warn".into()))
        );
        // 皮肤 id 当来源子串用
        assert_eq!(v(&["Isles-Clock"]).1, Some("isles-clock".into()));
        // 空串与空白不吃掉任何一档
        assert_eq!(v(&["", "  "]), (0, None, None));
    }

    /// `send-event` 的入参形状：名字白名单 + 前缀，载荷 JSON 优先、回落文本。
    #[test]
    fn send_event_names_and_payloads_are_constrained() {
        // 前缀保证与宿主 desk-* 事件命名空间不撞
        assert_eq!(cli_event_name("refresh").unwrap(), "x-cli-refresh");
        // 前后空白吃掉，点号/下划线留给「按皮肤自己的函数名命名」的用法
        assert_eq!(cli_event_name(" tick_once ").unwrap(), "x-cli-tick_once");
        // 能逃出名界的字符一律拒（脚本里名字是 JSON 字符串，字符集收紧是双保险）
        for bad in ["", "   ", "a b", "a'b", "a\"b", "a;b", "a</script>", "事件"] {
            assert!(cli_event_name(bad).is_err(), "该拒的没拒: {bad}");
        }
        assert!(cli_event_name(&"x".repeat(65)).is_err());
        // 载荷：合法 JSON **原文**进 detail（键序是你写的顺序，宿主不重排——
        // serde_json 没开 preserve_order，解析再序列化会把 {note,n} 变成 {n,note}）
        assert_eq!(
            cli_event_payload(Some(r#"{"note":"hi","n":3,"z":1,"a":2}"#)).unwrap(),
            r#"{"note":"hi","n":3,"z":1,"a":2}"#
        );
        // 裸词包成 {text}，超长拒收，缺载荷给空对象
        assert_eq!(
            cli_event_payload(Some("sora")).unwrap(),
            r#"{"text":"sora"}"#
        );
        assert_eq!(cli_event_payload(None).unwrap(), "{}");
        assert!(cli_event_payload(Some(&"y".repeat(65_537))).is_err());
        // 畸形 JSON（如尾随垃圾）不会原文嵌入——那是脚本注入面
        assert_eq!(
            cli_event_payload(Some(r#"{"a":1};alert(1)//"#)).unwrap(),
            r#"{"text":"{\"a\":1};alert(1)//"}"#
        );
    }

    /// 布局解析三档：id 命中 > 名字唯一命中 > 名字歧义拒绝 / 无命中报错。
    /// id 形如 `l-<毫秒>`，人手打不出来，所以名字必须能用；但同名多条不能猜。
    #[test]
    fn layout_resolves_by_id_then_unique_name() {
        use crate::skin::types::LayoutPreset;
        let mk = |id: &str, name: &str, n: usize| {
            let mut skins = std::collections::HashMap::new();
            for i in 0..n {
                skins.insert(
                    format!("skin{i}"),
                    crate::skin::types::LayoutSkin {
                        x: None,
                        y: None,
                        width: 200,
                        height: 200,
                        visible: false,
                    },
                );
            }
            LayoutPreset {
                id: id.to_string(),
                name: name.to_string(),
                skins,
            }
        };
        let list = vec![
            mk("l-1", "工作", 3),
            mk("l-2", "游戏", 2),
            mk("l-3", "工作", 1),
        ];
        // id 优先，即使该 id 与某名字长得一样
        assert_eq!(resolve_layout(&list, "l-2").unwrap().name, "游戏");
        // 唯一名字命中
        assert_eq!(resolve_layout(&list, "游戏").unwrap().id, "l-2");
        // 同名两条 = 拒绝，并把各条 id 摆出来让人自己挑
        let e = resolve_layout(&list, "工作").unwrap_err();
        assert!(e.contains("2 presets share the name"), "{e}");
        assert!(e.contains("l-1") && e.contains("l-3"), "{e}");
        // 无命中指路到 layouts
        let e = resolve_layout(&list, "nope").unwrap_err();
        assert!(e.contains("no layout preset matches"), "{e}");
        assert!(e.contains("layouts"), "{e}");
        // 一条都没存过要直说，别让人以为是名字写错了
        let e = resolve_layout(&[], "任意").unwrap_err();
        assert!(e.contains("saved yet"), "{e}");
    }

    /// `list <皮肤 id>` 的形状：**当前值与来源必须在每一项自己身上**。
    /// 值并列成第二个对象时，按 schema 逐项找 `.value` 的调用方会读到默认值
    /// 当成用户当前值（1.3.0 实机误判过一次「预设没生效」）。
    #[test]
    fn settings_view_carries_value_and_source_per_row() {
        use serde_json::json;
        let manifest: crate::skin::types::SkinManifest = serde_json::from_str(
            r##"{
                "name": "T",
                "settings": [
                    { "key": "accent", "type": "palette", "default": "#ff3333" },
                    { "key": "count", "type": "stepper", "default": 3, "min": 1, "max": 10 },
                    { "key": "token", "type": "password", "default": "s3cr3t" },
                    { "key": "broken", "type": "number", "default": 5 }
                ]
            }"##,
        )
        .unwrap();
        let mut overrides = serde_json::Map::new();
        overrides.insert("accent".into(), json!("#00ff00"));
        // 类型不合的覆盖值会被 effective_settings 丢弃 → source 也得如实是 default，
        // 否则「有覆盖项」被读成「覆盖生效了」
        overrides.insert("broken".into(), json!("not a number"));
        let view = settings_view(&manifest, &overrides);
        let row = |k: &str| {
            view.iter()
                .find(|r| r["key"] == json!(k))
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        };
        assert_eq!(row("accent")["value"], json!("#00ff00"));
        assert_eq!(row("accent")["source"], json!("override"));
        assert_eq!(row("count")["value"], json!(3));
        assert_eq!(row("count")["source"], json!("default"));
        assert_eq!(row("count")["min"], json!(1.0));
        assert_eq!(row("broken")["value"], json!(5));
        assert_eq!(row("broken")["source"], json!("default"));
        // password：值与清单默认一起掩，schema 信息照常给
        assert_eq!(row("token")["value"], json!("••••••"));
        assert_eq!(row("token")["default"], json!("••••••"));
        // 不再有并列的 values 对象（形状单点，调用方没有第二种读法可猜错）
        assert!(view.iter().all(|r| r.get("value").is_some()));
    }

    /// 设置值原文的候选解释顺序。
    #[test]
    fn value_candidates_prefer_json_then_text() {
        use serde_json::Value;
        // 数字/布尔/数组：先按 JSON 试，再退化成整段文本
        assert_eq!(
            value_candidates("24"),
            vec![Value::from(24), Value::from("24")]
        );
        assert_eq!(
            value_candidates("true"),
            vec![Value::from(true), Value::from("true")]
        );
        assert_eq!(
            value_candidates(r#"["a","b"]"#),
            vec![
                serde_json::from_str::<Value>(r#"["a","b"]"#).unwrap(),
                Value::from(r#"["a","b"]"#)
            ]
        );
        // 带引号的字符串：JSON 已是文本，不再产生第二个候选
        assert_eq!(value_candidates(r#""red""#), vec![Value::from("red")]);
        // 裸词：只能当文本
        assert_eq!(value_candidates("red"), vec![Value::from("red")]);
        assert_eq!(value_candidates(""), vec![Value::from("")]);
    }
}
