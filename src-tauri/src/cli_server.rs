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
        Inverse::RemoveSkin(sid) => crate::commands::remove_skin_impl(app.clone(), sid.clone())
            .await
            .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoRemoved, &[&sid])),
        Inverse::ApplyLayout(preset) => {
            let n = preset.skins.len().to_string();
            crate::commands::apply_layout_preset(app, &preset)
                .await
                .map(|_| crate::i18n::trf(&lang, crate::i18n::Key::CliUndoLayout, &[&n]))
        }
    };
    res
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
    // 写操作留审计痕迹，**必须 Warn 级**：app_log 只把 Warn 及以上 push 进日志
    // 窗口缓冲（Info 级操作流水仅到 stderr，见《关键机制》「日志窗口与 app_log」），
    // 而这条恰恰是用户没在界面上点过的改动——「谁动了我的桌面」唯一可查的记录。
    // args 只记条数与每项长度，不把用户路径整段抄进日志（里面可能有敏感目录名）。
    if Op::parse(&req.op).map(|o| o.tier()) == Some(Tier::Write) {
        log::warn!("cli-audit: op={} args={}", req.op, arg_summary(&req.args));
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
        Op::List => list(app, args),
        Op::Load | Op::Unload => skin_toggle(app, op, args),
        Op::SetSetting => set_setting(app, args),
        Op::Install => install(app, args),
        Op::Remove => remove(app, args),
        Op::ApplyLayout => apply_layout(app, args),
        Op::BackupExport => backup_export(app, args),
        Op::BackupImport => backup_import(app, args),
        Op::Undo => undo(app, args),
        // 刻意不留兜底分支：Op 加成员而这里没接，编译期就红
        //（cli_proto.rs 头注的同一条理由）
    }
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
            return Response::err(code::BAD_REQUEST, format!("没有皮肤 '{}'", sid));
        };
        let overrides = crate::skin::settings::load_skin_settings(&skin.directory);
        let mut effective =
            crate::skin::loader::effective_settings(&skin.manifest, Some(&overrides));
        // password 类设置的值不外传：list 是只读 op、不受控制面开关限制，
        // 把它放进随时可读的端点等于多一条明文出口（磁盘上同用户本可读，
        // 但没必要替主动查询再聚合一次）
        for d in &skin.manifest.settings {
            if matches!(d.kind, crate::skin::types::SkinSettingKind::Password)
                && effective.contains_key(&d.key)
            {
                effective.insert(d.key.clone(), serde_json::Value::String("••••••".into()));
            }
        }
        let schema: Vec<serde_json::Value> = skin
            .manifest
            .settings
            .iter()
            .map(|d| {
                serde_json::json!({
                    "key": d.key,
                    "type": d.kind,
                    "default": d.default,
                    "min": d.min,
                    "max": d.max,
                    "options": d.options.iter().map(|o| o.value.clone()).collect::<Vec<_>>(),
                })
            })
            .collect();
        return Response::ok(serde_json::json!({
            "id": skin.id,
            "loaded": loaded.contains(&skin.id),
            "settings": schema,
            "values": effective,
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
        return Response::err(code::BAD_REQUEST, format!("{} 需要皮肤 id 参数", op.name()));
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
            "set-setting 需要三个参数：<皮肤 id> <设置 key> <值>",
        );
    };
    let (Some(sid), Some(key)) = (list[0].as_str(), list[1].as_str()) else {
        return Response::err(code::BAD_REQUEST, "皮肤 id 与设置 key 必须是字符串");
    };
    let Some(raw) = list[2].as_str() else {
        return Response::err(code::BAD_REQUEST, "值请以字符串参数给出");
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
        return Response::err(code::BAD_REQUEST, "install 需要 .dskin 文件路径");
    };
    if !std::path::Path::new(path).is_file() {
        return Response::err(code::BAD_REQUEST, format!("找不到皮肤包：{}", path));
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
fn remove(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(sid) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(code::BAD_REQUEST, "remove 需要皮肤 id");
    };
    let res = tauri::async_runtime::block_on(crate::commands::remove_skin_impl(
        app.clone(),
        sid.to_string(),
    ));
    match res {
        Ok(()) => ok_action(app, Op::Remove, sid, None, serde_json::Value::Null),
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `apply-layout <布局 id>`：套用命名布局。套用**之前**先现场捕获当前布置，
/// 撤销就是把那份快照再应用一次（快照不落进 cfg.layouts，不污染用户的方案列表）。
fn apply_layout(app: &AppHandle, args: serde_json::Value) -> Response {
    use tauri::Manager;
    let Some(lid) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(code::BAD_REQUEST, "apply-layout 需要布局方案 id");
    };
    let snapshot = {
        let state = app.state::<crate::AppState>();
        let exists = state
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .layouts
            .iter()
            .any(|l| l.id == lid);
        if !exists {
            return Response::err(code::BAD_REQUEST, format!("布局方案「{}」不存在", lid));
        }
        crate::commands::snapshot_current_layout(&state)
    };
    let res = tauri::async_runtime::block_on(crate::commands::apply_layout_impl(
        app,
        lid.to_string().as_str(),
    ));
    match res {
        Ok(outcome) => {
            let undo_id = Some(push_undo(Inverse::ApplyLayout(snapshot)));
            ok_action(
                app,
                Op::ApplyLayout,
                lid,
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
        return Response::err(code::BAD_REQUEST, "backup-export 需要目标 zip 路径");
    };
    let path = std::path::Path::new(dest);
    // 只挡明显的误用：扩展名与父目录存在。路径本身由用户自己给，
    // 控制面开关开着他就要能导出到任意可写位置。
    if path
        .extension()
        .map(|e| !e.eq_ignore_ascii_case("zip"))
        .unwrap_or(true)
    {
        return Response::err(code::BAD_REQUEST, "备份目标必须是 .zip 文件");
    }
    if !path.parent().is_some_and(|p| p.exists()) {
        return Response::err(code::BAD_REQUEST, "备份目标所在目录不存在");
    }
    let res =
        tauri::async_runtime::block_on(crate::commands::export_backup_to(app, dest.to_string()));
    match res {
        Ok(()) => ok_action(app, Op::BackupExport, dest, None, serde_json::Value::Null),
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// `backup-import <备份 zip 路径>`：**整体覆盖**当前 config + skins。
/// 不提供撤销——覆盖之后旧状态已经不在了，撤销只能指向一个不存在的快照；
/// 想要可回退，先自己 `backup-export` 一份。这也是设置页那句警告的具体内容。
fn backup_import(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(src) = args
        .as_array()
        .and_then(|a| a.first())
        .and_then(|v| v.as_str())
    else {
        return Response::err(code::BAD_REQUEST, "backup-import 需要备份 zip 路径");
    };
    if !std::path::Path::new(src).is_file() {
        return Response::err(code::BAD_REQUEST, format!("找不到备份文件：{}", src));
    }
    let res = tauri::async_runtime::block_on(crate::backup::import_backup(
        app.clone(),
        std::path::Path::new(src),
    ));
    match res {
        Ok(()) => ok_action(app, Op::BackupImport, src, None, serde_json::Value::Null),
        Err(e) => Response::err(code::EXEC_FAILED, e),
    }
}

/// 取首个参数并按 u64 读。客户端把位置参数一律作为 JSON 字符串发出
/// （cli.rs::control），所以先按字符串解析，再兼容直接写数字的请求。
fn first_u64(args: &serde_json::Value) -> Option<u64> {
    args.as_array().and_then(|a| a.first()).and_then(|v| {
        v.as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| v.as_u64())
    })
}

/// `undo`：按 id 执行逆操作。
fn undo(app: &AppHandle, args: serde_json::Value) -> Response {
    let Some(id) = first_u64(&args) else {
        return Response::err(
            code::BAD_REQUEST,
            "undo 需要撤销 id（来自上一次写操作响应里的 undoId）",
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
