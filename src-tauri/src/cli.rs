//! 宿主自带的命令行打包子命令：`driftlet.exe pack <皮肤目录> [输出目录] [选项]`。
//!
//! 历史上打包 CLI 是 `tools/pack-skin.exe` —— 一个与宿主并列的**第二套 zip 实现**，
//! 两侧各自维护同一个约定（AGENTS 硬性约定 2 的老债）。现在 CLI 与 GUI 走同一个
//! `crate::skin::package::create_package`，只有一份实现，外置工具随之删除。
//!
//! 分发点在 `main()`：命中子命令就在这里跑完退出，**不进 Tauri、不建单实例互斥体**，
//! 所以不会跟正在运行的管理器抢实例。

use std::io::Write;
use std::path::PathBuf;

use crate::skin::{loader, package};

const HELP: &str = r#"driftlet pack -- build a skin folder into a .dskin distribution package

Usage:
  driftlet.exe pack <skin folder> [output dir] [options]

Arguments:
  <skin folder>   a folder containing skin.json (an installed skin or a source folder)
  [output dir]    defaults to the current directory; the file is named <id>-<version>.dskin

Override the display fields of the manifest inside the package (this only affects the
skin.json written into the .dskin -- the skin on disk is never modified; an empty value
removes the field):
  --name <zh name>         --name-en <english name>
  --author <author>        --version <version>
  --desc <zh summary>      --desc-en <english summary>

Other:
  --lang <zh-CN|en>   language of the packaging messages, defaults to zh-CN
  -h, --help          show this help
"#;

/// 命中子命令时返回进程退出码；返回 None 表示不是 CLI 调用——继续走 GUI 启动
/// （**不能**把不认识的第一个参数当错误吞掉：双击 .dskin 启动时第一个参数就是路径）。
pub fn dispatch(args: &[String]) -> Option<i32> {
    let first = args.first()?.to_ascii_lowercase();
    if matches!(first.as_str(), "-h" | "--help" | "help") {
        attach_console();
        emit(&top_level_help());
        return Some(0);
    }
    // 控制面命令：连本机正在运行的实例，一问一答
    if crate::cli_proto::Op::parse(&first).is_some() {
        return Some(control(&first, &args[1..]));
    }
    if first != "pack" {
        return None;
    }
    Some(run(&args[1..]))
}

/// 终端显示宽度（左对齐补空格用）。`{:width$}` 按字符数补，中文参数占位
/// 符 `<皮肤 id>` 会算短一列，整张表就参差了。
/// 近似规则：非 ASCII 一律按 2 列——本帮助里出现的宽字符只有中日韩与全角标点。
fn display_width(s: &str) -> usize {
    s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum()
}

/// 顶层帮助。op 表从 `cli_proto::Op::ALL` 派生——这里再手抄一份清单，
/// 新增 op 时帮助就会静默漏项（dispatch 的 match 是穷尽的，帮助不是）。
fn top_level_help() -> String {
    use crate::cli_proto::{Op, Tier};
    let mut out = String::from(
        "driftlet -- a Windows desktop skin / widget platform. This executable is both \
         the GUI app and its command-line tool.\n\n\
         Package a skin:\n\
         \x20 driftlet.exe pack <skin folder> [output dir] [options]\n\
         \x20 (see: driftlet.exe pack --help)\n\n\
         Control the running instance (one line per request, no second process starts):\n",
    );
    let rows: Vec<(String, &'static str, &str)> = Op::ALL
        .iter()
        .map(|op| {
            let (args, desc) = op.help_line();
            let head = if args.is_empty() {
                op.name().to_string()
            } else {
                format!("{} {}", op.name(), args)
            };
            let tag = if op.tier() == Tier::Write {
                "write"
            } else {
                "read"
            };
            (head, tag, desc)
        })
        .collect();
    let col = rows
        .iter()
        .map(|(h, _, _)| display_width(h))
        .max()
        .unwrap_or(0)
        + 2;
    for (head, tag, desc) in &rows {
        let pad = " ".repeat(col.saturating_sub(display_width(head)));
        out.push_str(&format!("  {}{} [{}] {}\n", head, pad, tag, desc));
    }
    out.push_str(
        "\nGlobal options:\n\
         \x20 --json              single-line JSON output (ok / data / error.code)\n\
         \x20 -h, --help          show this help\n\n\
         Permissions:\n\
         \x20 [read]  always available.\n\
         \x20 [write] requires 'Allow command-line control of this Driftlet' under\n\
         \x20 Settings -> Advanced first (off by default). Turning it on exposes every\n\
         \x20 write operation to any process running as you on this machine, including\n\
         \x20 backup-import, which overwrites your settings and skins wholesale.\n\n\
         Authentication: a cli.token is written to the config directory at startup (only\n\
         the current user can read it) and every request must carry it. That blocks other\n\
         logged-in users and connecting to the wrong instance -- a same-user process can\n\
         still read it, so the real defense is the default-off switch.\n",
    );
    out
}

/// 标准输出句柄的形态。把 Win32 的 `GetFileType` 原始值折成这四档，是为了让
/// 「该不该附加父控制台」这个判断能脱离 unsafe 上下文被单测钉住（见 tests）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StdOutKind {
    /// 管道（`| jq`、CI 捕获、被别的进程读走）
    Pipe,
    /// 文件（`> out.txt`）
    Disk,
    /// 真控制台
    Char,
    /// 拿不到句柄 / 句柄无效 / 类型未知
    Unusable,
}

/// `GetFileType` 的返回值映射（0=UNKNOWN, 1=PIPE, 2=CHAR, 3=DISK）。
fn classify_std_out(handle_ok: bool, filetype: u32) -> StdOutKind {
    if !handle_ok {
        return StdOutKind::Unusable;
    }
    match filetype {
        1 => StdOutKind::Pipe,
        3 => StdOutKind::Disk,
        2 => StdOutKind::Char,
        _ => StdOutKind::Unusable,
    }
}

/// 是否需要去附加父控制台：**只有确实被重定向到管道/文件时才不附**。
///
/// 这条判断是 1.3.0 一个实测 bug 的根：`windows_subsystem = "windows"` 的进程被
/// 交互式 PowerShell 拉起时 `GetStdHandle` 直接失败，当时的代码把它当成"已重定向"
/// 提前 return，于是往无效句柄写入——Rust 侧连错误都不报（诊断日志
/// `emit→stdout err=None`），屏幕上一个字都没有、退出码还是 0。
/// "没有句柄"和"被重定向"必须分开：前者要 `AttachConsole`，后者绝不能附
/// （一附就绕开管道，重定向方什么也拿不到）。
fn needs_attach(kind: StdOutKind) -> bool {
    !matches!(kind, StdOutKind::Pipe | StdOutKind::Disk)
}

/// windows_subsystem = "windows" 的二进程默认没有控制台，直接 println 看不见。
/// 挂到父进程（cmd / PowerShell / Windows Terminal）的控制台后再输出。
#[cfg(target_os = "windows")]
fn attach_console() {
    use windows::Win32::Storage::FileSystem::GetFileType;
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleOutputCP,
    };
    unsafe {
        let std_h = GetStdHandle(STD_OUTPUT_HANDLE).ok();
        let usable = std_h.filter(|h| !h.is_invalid() && !h.0.is_null());
        let kind = classify_std_out(
            usable.is_some(),
            usable.map(|h| GetFileType(h).0).unwrap_or(0),
        );
        if !needs_attach(kind) {
            return;
        }
        // 从资源管理器双击启动时没有父控制台，AttachConsole 失败就放弃输出，
        // 打包结果仍通过退出码反映
        if AttachConsole(ATTACH_PARENT_PROCESS).is_ok() {
            // 真控制台上必须把输出码页切到 UTF-8：宿主写的是 UTF-8 字节，
            // cmd / PowerShell 5.1 默认按 GBK 解，中文提示会整片乱码。
            // 重定向（> file、管道）不动，保持 UTF-8 字节给 agent / jq 读。
            let _ = SetConsoleOutputCP(65001);
        }
    }
}

#[cfg(not(target_os = "windows"))]
fn attach_console() {}

fn emit(line: &str) {
    let out = std::io::stdout();
    let mut h = out.lock();
    let _ = writeln!(h, "{}", line);
    let _ = h.flush();
}

fn fail(msg: &str) -> i32 {
    emit(&format!("packaging failed: {}", msg));
    1
}

struct Request {
    skin_dir: PathBuf,
    out_dir: PathBuf,
    lang: String,
    overrides: package::PackageOverrides,
}

/// 取选项的取值：跳过索引并校验它存在且不是另一个选项。
/// 漏值必须报错——静默当成"不覆盖"会让用户以为改了其实没改。
fn take_value(args: &[String], i: &mut usize, key: &str) -> Result<String, String> {
    *i += 1;
    match args.get(*i) {
        Some(v) if !v.starts_with('-') => Ok(v.clone()),
        _ => Err(format!("{} is missing a value", key)),
    }
}

fn parse(args: &[String]) -> Result<Request, String> {
    let mut positional: Vec<String> = Vec::new();
    let mut o = package::PackageOverrides::default();
    let mut lang = String::from("zh-CN");
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-h" | "--help" => return Err(String::from("\u{0}HELP")),
            "--name" => o.name_zh = Some(take_value(args, &mut i, a)?),
            "--name-en" => o.name_en = Some(take_value(args, &mut i, a)?),
            "--author" => o.author = Some(take_value(args, &mut i, a)?),
            "--version" => o.version = Some(take_value(args, &mut i, a)?),
            "--desc" => o.description_zh = Some(take_value(args, &mut i, a)?),
            "--desc-en" => o.description_en = Some(take_value(args, &mut i, a)?),
            "--lang" => lang = take_value(args, &mut i, a)?,
            _ if a.starts_with('-') => return Err(format!("unknown option: {}", a)),
            _ => positional.push(a.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        return Err(String::from("missing the skin folder argument"));
    }
    let skin_dir = PathBuf::from(&positional[0]);
    if !skin_dir.is_dir() {
        return Err(format!("folder not found: {}", skin_dir.display()));
    }
    let out_dir = positional
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    Ok(Request {
        skin_dir,
        out_dir,
        lang,
        overrides: o,
    })
}

/// 打包前的软提示：硬校验由 loader 与 create_package 负责，这里只做
/// "安装生效值 ≠ 声明值" 一类的所见即所得提醒（原 pack-skin 的提示面）。
fn hints(dir: &std::path::Path) -> Vec<String> {
    let mut notes = Vec::new();
    let raw = match std::fs::read_to_string(dir.join("skin.json")) {
        Ok(r) => r,
        Err(_) => return notes,
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
    else {
        return notes;
    };
    // 指南 §8 要求声明 version（更新包据此判断升级/降级），缺了只警告不拦
    if v.get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .is_empty()
    {
        notes.push(String::from(
            "warning: skin.json declares no version -- the release checklist (guide section 8) requires one",
        ));
    }
    // min_host_version 非纯数字点分形式：安装端提示不拦截，这里同样只提示
    if let Some(mv) = v
        .get("min_host_version")
        .and_then(|x| x.as_str())
        .filter(|s| !s.is_empty())
    {
        let strict = mv
            .trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()));
        if !strict {
            notes.push(format!(
                "note: min_host_version \"{}\" is not a plain dotted numeric form (e.g. \"1.0.5\")",
                mv
            ));
        }
    }
    // 窗口默认值归一化提醒：拿声明值与 loader 钳制后的生效值对照，让创作者
    // 知道"包里的声明"和"装完实际"不一样（归一化不是拒绝，所以只提示不拦）
    if let Ok(m) = loader::validate_manifest_text(&raw, dir) {
        let w = &m.window;
        let win = v.get("window");
        let num = |key: &str| win.and_then(|x| x.get(key)).and_then(|x| x.as_f64());
        let mut ch = Vec::new();
        if let Some(x) = num("width").map(|x| x as u32) {
            if x != w.width {
                ch.push(format!("width {} → {}", x, w.width));
            }
        }
        if let Some(x) = num("height").map(|x| x as u32) {
            if x != w.height {
                ch.push(format!("height {} → {}", x, w.height));
            }
        }
        if let Some(x) = num("opacity") {
            if (x - w.opacity).abs() > f64::EPSILON {
                ch.push(format!("opacity {} → {}", x, w.opacity));
            }
        }
        if let Some(x) = num("zoom") {
            if (x - w.zoom).abs() > f64::EPSILON {
                ch.push(format!("zoom {} → {}", x, w.zoom));
            }
        }
        if let Some(x) = num("snap_gap") {
            if (x - w.snap_gap as f64).abs() > f64::EPSILON {
                ch.push(format!("snap_gap {} → {}", x, w.snap_gap));
            }
        }
        // 两真归一化：always_on_top=true 时安装端强制 on_desktop=false
        if w.always_on_top && w.on_desktop {
            ch.push(String::from(
                "always_on_top=true normalizes on_desktop to false (only one may hold)",
            ));
        }
        if !ch.is_empty() {
            notes.push(format!(
                "note: window defaults are out of range; the install side will normalize them to: {}",
                ch.join("、")
            ));
        }
    }
    notes
}

fn run(args: &[String]) -> i32 {
    attach_console();
    let req = match parse(args) {
        Ok(r) => r,
        Err(e) => {
            if e.starts_with('\u{0}') {
                emit(HELP);
                return 0;
            }
            emit(&format!("argument error: {}", e));
            emit("");
            emit(HELP);
            return 2;
        }
    };
    for n in hints(&req.skin_dir) {
        emit(&n);
    }
    // 输出名与 GUI 同约定：<id>-<version>.dskin；覆盖过 version 时用新值
    let manifest = match loader::load_skin_manifest(&req.skin_dir) {
        Ok(m) => m,
        Err(e) => return fail(&e),
    };
    let id = match manifest.id.as_deref() {
        Some(s) if skin_schema::skin_id_shape_ok(s) => s.to_string(),
        _ => {
            return fail(
                "skin.json has no valid id field (lowercase letters, digits and hyphens, starting with a letter or digit, and not a Windows reserved device name)",
            );
        }
    };
    let version = req
        .overrides
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            manifest
                .version
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    if let Some(v) = version {
        if v.contains('/') || v.contains('\\') {
            return fail(&format!(
                "version must not contain '/' or '\\\\' (it goes into the output file name): \"{}\"",
                v
            ));
        }
    }
    let base = match version {
        Some(v) => format!("{}-{}", id, v),
        None => id.clone(),
    };
    if let Err(e) = std::fs::create_dir_all(&req.out_dir) {
        return fail(&format!("cannot create the output directory: {}", e));
    }
    let out = req.out_dir.join(format!("{}.dskin", base));
    match package::create_package(&req.skin_dir, &out, &req.lang, &req.overrides) {
        Ok(count) => {
            let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            emit(&format!("packed {} files -> {}", count, out.display()));
            emit(&format!("size {:.2} MB", size as f64 / 1048576.0));
            if !req.overrides.is_empty() {
                emit(
                    "(field overrides went into the packaged skin.json only; the skin on disk is unchanged)",
                );
            }
            0
        }
        Err(e) => fail(&e),
    }
}

// ── 控制面客户端 ──────────────────────────────────────────────────────

/// 首参是文件路径的 op。
const PATH_ARG_OPS: &[&str] = &["install", "backup-export", "backup-import"];

/// 把相对路径按**命令行自己的**工作目录展开成绝对路径。
/// 服务端进程的 CWD 与用户 shell 的不是同一个（装机后通常是 exe 目录），
/// 相对路径原样送过去会落到意想不到的位置——实测 `backup-export tmp\x.zip`
/// 报「备份目标所在目录不存在」。
fn absolutize_first_arg(op: &str, args: Vec<String>) -> Vec<String> {
    if !PATH_ARG_OPS.contains(&op) {
        return args;
    }
    let mut args = args;
    if let Some(first) = args.first_mut() {
        let p = std::path::Path::new(first);
        if !p.is_absolute() {
            if let Ok(cwd) = std::env::current_dir() {
                let joined = cwd.join(p).display().to_string();
                // 用户可能用 / 分隔，直接拼会出 "D:\repo\tmp/x.zip" 这种混合
                // 分隔符——机器可读输出里路径口径要统一
                *first = if cfg!(windows) {
                    joined.replace('/', "\\")
                } else {
                    joined
                };
            }
        }
    }
    args
}

/// 向运行中的实例发一条命令。退出码：0 成功，1 失败（含被拒绝），
/// 错误同时给出稳定 code，agent 不必解析人读文本。
fn control(op: &str, rest: &[String]) -> i32 {
    use std::io::{Read, Write};
    attach_console();
    let json_out = rest.iter().any(|a| a == "--json");
    let args: Vec<String> = absolutize_first_arg(
        op,
        rest.iter()
            .filter(|a| a.as_str() != "--json")
            .cloned()
            .collect(),
    );

    let report = |code: &str, msg: &str| -> i32 {
        if json_out {
            emit(
                &serde_json::json!({"ok": false, "error": {"code": code, "message": msg}})
                    .to_string(),
            );
        } else {
            emit(&format!("error ({}): {}", code, msg));
        }
        1
    };

    let Some(token) = crate::cli_server::read_token() else {
        return report(
            "not_running",
            "no running Driftlet instance to connect to (or it is not ready yet)",
        );
    };
    let req = serde_json::json!({
        "v": crate::cli_proto::PROTOCOL_VERSION,
        "token": token,
        "op": op,
        "args": args.iter().map(|s| serde_json::Value::String(s.clone())).collect::<Vec<_>>(),
        "cwd": std::env::current_dir().ok().map(|p| p.display().to_string()),
    });

    let pipe = crate::cli_proto::pipe_name();
    let mut stream = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&pipe)
    {
        Ok(f) => f,
        Err(e) => {
            return report(
                "connect_failed",
                &format!("cannot connect to {}: {}", pipe, e),
            );
        }
    };
    if stream
        .write_all(serde_json::to_string(&req).unwrap().as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .is_err()
    {
        return report("write_failed", "failed to send the request");
    }
    // 服务端答完即 DisconnectNamedPipe：对端会拿到 ERROR_BROKEN_PIPE，
    // 那是**流结束**而不是失败，必须按 EOF 收尾（read_to_end 会把它当 Err）
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    // 读满一行就停，并**立刻关闭句柄**：服务端在写完响应后会阻塞读，等的就是
    // 这里的关闭信号（它自己不能靠超时——阻塞的 ReadFile 不会返回）。
    // 客户端不关，两边就互等到天荒地老（实测死锁）。
    let mut read_err = None;
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.contains(&b'\n') {
                    break;
                }
            }
            Err(e) if matches!(e.kind(), std::io::ErrorKind::BrokenPipe) => break,
            Err(e) => {
                read_err = Some(e);
                break;
            }
        }
    }
    drop(stream);
    if let Some(e) = read_err {
        if !buf.contains(&b'\n') {
            return report(
                "read_failed",
                &format!("failed to read the response: {}", e),
            );
        }
    }
    let buf = String::from_utf8_lossy(&buf).to_string();
    let line = buf.lines().next().unwrap_or("").to_string();
    let Ok(resp) = serde_json::from_str::<serde_json::Value>(&line) else {
        return report("bad_response", &format!("response is not JSON: {}", line));
    };
    let ok = resp["ok"].as_bool() == Some(true);
    if json_out {
        emit(&resp.to_string());
    } else if ok {
        emit(&pretty_data(&resp["data"]));
    } else {
        let c = resp["error"]["code"].as_str().unwrap_or("error");
        let m = resp["error"]["message"].as_str().unwrap_or("");
        emit(&format!("error ({}): {}", c, m));
        // confirm_required 的 data 才是这一步的目的（包内皮肤与权限声明）——
        // 只打 message 等于把「先看声明」又变回看不见
        if c == crate::cli_proto::code::CONFIRM_REQUIRED && resp["data"].is_object() {
            emit(&pretty_declare(&resp["data"]));
        }
    }
    if ok { 0 } else { 1 }
}

/// 人读模式下 `data` 的排版。`list` 的两种形状有专门的表：把对象数组压成一行
/// JSON 正是维护者读不出「当前值」的直接原因（见 `cli_server::settings_view`）。
fn pretty_data(data: &serde_json::Value) -> String {
    if data["settings"].is_array() {
        return pretty_skin(data);
    }
    if data["skins"].is_array() {
        return pretty_skins(data);
    }
    if data["layouts"].is_array() {
        return pretty_layouts(data);
    }
    if data["entries"].is_array() {
        return pretty_logs(data);
    }
    pretty(data)
}

/// 单元格里的值：字符串裸写，缺失写成 `-`，整数值的浮点写成整数。
/// 后端把步进器一类数值统一存成 f64（`validate_custom_setting`），原样打出来
/// 就是 `10.0`——人和 agent 都会怀疑「写进去了吗」，显示层折回整数。
fn cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => "-".to_string(),
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() && f.fract() == 0.0 && f.abs() < 9e15 => format!("{}", f as i64),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

/// 等宽表：按**显示宽度**补位（`{:width$}` 按字符数算，中文皮肤名会参差）。
fn table(rows: &[Vec<String>]) -> String {
    if rows.is_empty() {
        return String::from("  (none)");
    }
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let mut w = vec![0usize; cols];
    for r in rows {
        for (i, c) in r.iter().enumerate() {
            w[i] = w[i].max(display_width(c));
        }
    }
    rows.iter()
        .map(|r| {
            let mut line = String::from("  ");
            for (i, c) in r.iter().enumerate() {
                if i + 1 < r.len() {
                    line.push_str(c);
                    line.push_str(&" ".repeat(w[i] - display_width(c) + 2));
                } else {
                    line.push_str(c);
                }
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `list <skin id>`：一行一个设置项，当前值与来源就在自己那行。
fn pretty_skin(data: &serde_json::Value) -> String {
    let mut head = format!(
        "{} ({})",
        cell(&data["id"]),
        if data["loaded"].as_bool() == Some(true) {
            "loaded"
        } else {
            "not loaded"
        }
    );
    let rows: Vec<Vec<String>> = data["settings"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|s| {
                    let mut extra = Vec::new();
                    if !matches!(s["min"], serde_json::Value::Null)
                        || !matches!(s["max"], serde_json::Value::Null)
                    {
                        extra.push(format!("range {}..{}", cell(&s["min"]), cell(&s["max"])));
                    }
                    if let Some(opts) = s["options"].as_array().filter(|o| !o.is_empty()) {
                        extra.push(format!(
                            "options {}",
                            opts.iter().map(cell).collect::<Vec<_>>().join("|")
                        ));
                    }
                    vec![
                        cell(&s["key"]),
                        cell(&s["type"]),
                        cell(&s["value"]),
                        cell(&s["source"]),
                        extra.join(", "),
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    if rows.is_empty() {
        head.push_str("\n  (this skin declares no settings)");
    } else {
        let mut all = vec![vec![
            String::from("KEY"),
            String::from("TYPE"),
            String::from("VALUE"),
            String::from("SOURCE"),
            String::new(),
        ]];
        all.extend(rows);
        head.push_str(&format!("\n{}", table(&all)));
    }
    head
}

/// `layouts`：一行一个布局方案，id 与名字都给（两个都能喂给 apply-layout）。
fn pretty_layouts(data: &serde_json::Value) -> String {
    let mut rows: Vec<Vec<String>> = data["layouts"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|l| vec![cell(&l["id"]), cell(&l["skins"]), cell(&l["name"])])
                .collect()
        })
        .unwrap_or_default();
    let count = rows.len();
    if count == 0 {
        return String::from("no layout presets saved yet");
    }
    rows.insert(
        0,
        vec![
            String::from("ID"),
            String::from("SKINS"),
            String::from("NAME"),
        ],
    );
    format!(
        "{} preset(s)
{}",
        count,
        table(&rows)
    )
}

/// `logs`：一行一条。时间只给**距今多久**——环形缓冲按进程存活期算，绝对时刻
/// 要引时区/日历换算（宿主刻意不依赖 chrono），而 agent 关心的是「这条是不是
/// 我刚那一下触发的」。
fn pretty_logs(data: &serde_json::Value) -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let rows: Vec<Vec<String>> = data["entries"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|e| {
                    vec![
                        age_of(now, e["tsMs"].as_u64().unwrap_or(0)),
                        cell(&e["level"]).to_uppercase(),
                        cell(&e["source"]),
                        cell(&e["message"]).replace(['\n', '\r'], " "),
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    let mut all = vec![vec![
        String::from("AGE"),
        String::from("LEVEL"),
        String::from("SOURCE"),
        String::from("MESSAGE"),
    ]];
    all.extend(rows);
    let dropped = data["droppedOlder"].as_u64().unwrap_or(0);
    let mut out = if data["entries"].as_array().map(|a| a.is_empty()) == Some(true) {
        String::from(
            "log buffer is empty (backend lines need Warn or above; skin console output needs the skin to have logged)",
        )
    } else {
        format!(
            "{} line(s){}
{}",
            data["count"].as_u64().unwrap_or(0),
            if dropped > 0 {
                format!(", {} older dropped (raise <count> or use --json)", dropped)
            } else {
                String::new()
            },
            table(&all)
        )
    };
    out.push_str(&format!(
        "
newest seq: {}",
        data["newestSeq"]
    ));
    out
}

/// 距今多久的粗粒度写法（秒 / 分 / 时 / 天四档，够排障定位）。
fn age_of(now_ms: u64, ts_ms: u64) -> String {
    let secs = now_ms.saturating_sub(ts_ms) / 1000;
    match secs {
        0..=59 => format!("{}s", secs),
        60..=3599 => format!("{}m{}s", secs / 60, secs % 60),
        3600..=86399 => format!("{}h{}m", secs / 3600, (secs % 3600) / 60),
        _ => format!("{}d{}h", secs / 86400, (secs % 86400) / 3600),
    }
}

/// `list`：一行一个皮肤。
fn pretty_skins(data: &serde_json::Value) -> String {
    let mut rows: Vec<Vec<String>> = data["skins"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|s| {
                    vec![
                        cell(&s["id"]),
                        if s["loaded"].as_bool() == Some(true) {
                            "loaded".to_string()
                        } else {
                            String::new()
                        },
                        cell(&s["version"]),
                        cell(&s["name"]),
                    ]
                })
                .collect()
        })
        .unwrap_or_default();
    let count = rows.len();
    rows.insert(
        0,
        vec![
            String::from("ID"),
            String::from("STATE"),
            String::from("VERSION"),
            String::from("NAME"),
        ],
    );
    format!("{} skin(s)\n{}", count, table(&rows))
}

/// `confirm_required` 的人读排版：逐皮肤列敏感权限声明，与安装/导入向导同一口径。
fn pretty_declare(data: &serde_json::Value) -> String {
    let mut out = String::from(
        "Skins in the package (sensitive permission declarations, same as the install wizard):\n",
    );
    match data["skins"].as_array() {
        Some(items) if !items.is_empty() => {
            for s in items {
                let perms = s["permissions"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|p| p.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                let ver = s["version"].as_str().unwrap_or("-");
                out.push_str(&format!(
                    "  {} {}  {}\n",
                    s["id"].as_str().unwrap_or("?"),
                    ver,
                    if perms.is_empty() {
                        "(no sensitive permissions)".to_string()
                    } else {
                        perms
                    }
                ));
            }
        }
        _ => out.push_str("  (the package contains no skins)\n"),
    }
    if let Some(v) = data["backupAppVersion"].as_str() {
        out.push_str(&format!("backup created by: {}\n", v));
    }
    out
}

/// 人读模式下的排版：标量与字符串数组按行铺开，别的回落成 JSON。
fn pretty(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Object(map) => map
            .iter()
            .map(|(k, val)| match val {
                serde_json::Value::Array(items) => format!(
                    "{}: {}",
                    k,
                    items
                        .iter()
                        .map(|i| i
                            .as_str()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| i.to_string()))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                serde_json::Value::String(s) => format!("{}: {}", k, s),
                other => format!("{}: {}", k, other),
            })
            .collect::<Vec<_>>()
            .join("\n"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        absolutize_first_arg, age_of, classify_std_out, display_width, needs_attach, pretty_data,
        top_level_help,
    };

    /// 路径参数按客户端 CWD 展开：服务端进程的 CWD 不是用户 shell 的。
    #[test]
    fn path_ops_get_absolute_first_arg() {
        let out = absolutize_first_arg("backup-export", vec![r"a\b.zip".into(), "x".into()]);
        let p = std::path::Path::new(&out[0]);
        assert!(p.is_absolute(), "relative path stayed relative: {}", out[0]);
        assert!(p.to_string_lossy().ends_with(r"a\b.zip"));
        // 只有首参是路径，其余原样
        assert_eq!(out[1], "x");

        // / 分隔的相对路径也展开成当前平台的单一分隔符，不出混合串
        let mixed = absolutize_first_arg("backup-import", vec!["tmp/a.zip".into()]);
        assert!(std::path::Path::new(&mixed[0]).is_absolute());
        if cfg!(windows) {
            assert!(!mixed[0].contains('/'), "mixed separators: {}", mixed[0]);
        }

        let already = absolutize_first_arg("install", vec![r"C:\x.dskin".into()]);
        assert_eq!(already[0], r"C:\x.dskin");

        let other = absolutize_first_arg("set-setting", vec![r"a\b".into()]);
        assert_eq!(other[0], r"a\b", "非路径 op 不得改写参数");
    }

    /// 帮助表按显示宽度补位（ASCII 1 列、其余 2 列），且每个 op 都要出现。
    #[test]
    fn help_table_covers_every_op_and_pads_by_display_width() {
        assert_eq!(display_width("load"), 4);
        assert_eq!(display_width("皮肤"), 4);
        let help = top_level_help();
        for op in crate::cli_proto::Op::ALL {
            assert!(help.contains(op.name()), "--help 漏了 op: {}", op.name());
        }
    }

    /// `list` 的人读排版：当前值与来源就在自己那一行，不再是一坨行 JSON。
    /// 这条是 1.3.0 实机误判的直接出口（维护者按 schema 逐项找值，读到的是默认值）。
    #[test]
    fn list_rows_show_value_and_source_in_place() {
        let data = serde_json::json!({
            "id": "demo",
            "loaded": true,
            "settings": [
                {"key":"accent","type":"palette","value":"#00ff00","source":"override",
                 "default":"#ff3333","min":null,"max":null,"options":[]},
                {"key":"count","type":"stepper","value":10.0,"source":"default",
                 "default":3,"min":1.0,"max":60.0,"options":[]},
                {"key":"idx","type":"select","value":"sh000001","source":"default",
                 "default":"sh000001","min":null,"max":null,"options":["sh000001","sz399001"]}
            ]
        });
        let out = pretty_data(&data);
        assert!(out.contains("demo (loaded)"), "{out}");
        let line = out.lines().find(|l| l.starts_with("  accent")).unwrap();
        assert!(
            line.contains("#00ff00") && line.contains("override"),
            "{line}"
        );
        assert!(
            !line.contains("#ff3333"),
            "覆盖项那一行不该同时出现清单默认值: {line}"
        );
        // 浮点整数折成整数，range 与 value 都不出 `.0`
        let n = out.lines().find(|l| l.starts_with("  count")).unwrap();
        assert!(n.contains("range 1..60") && n.contains(" 10 "), "{n}");
        assert!(!out.contains("10.0") && !out.contains("1.0.."), "{out}");
        // 取值范围给全，作者不必再翻 skin.json
        let s = out.lines().find(|l| l.starts_with("  idx")).unwrap();
        assert!(s.contains("options sh000001|sz399001"), "{s}");
        // 无设置项时说明原因，不静默留白
        let empty = serde_json::json!({"id":"x","loaded":false,"settings":[]});
        assert!(
            pretty_data(&empty).contains("no settings"),
            "{}",
            pretty_data(&empty)
        );
    }

    /// 皮肤清单表：空列也要占位，且补位按显示宽度（中文皮肤名不能把后一列挤歪）。
    #[test]
    fn skin_rows_align_by_display_width() {
        let data = serde_json::json!({
            "skins": [
                {"id":"a","name":"中文皮肤名","version":"1.0","loaded":true},
                {"id":"bbb","name":"x","version":"2.0","loaded":false}
            ]
        });
        let out = pretty_data(&data);
        assert!(out.starts_with("2 skin(s)"), "{out}");
        let rows: Vec<&str> = out
            .lines()
            .filter(|l| l.starts_with("  "))
            .skip(1)
            .collect();
        assert_eq!(rows.len(), 2, "{out}");
        let col_of = |line: &str, needle: &str| -> usize {
            let idx = line.find(needle).unwrap_or(0);
            display_width(&line[..idx])
        };
        assert_eq!(
            col_of(rows[0], "1.0"),
            col_of(rows[1], "2.0"),
            "版本号列没对齐: {out}"
        );
        assert_eq!(col_of(rows[0], "中文皮肤名"), col_of(rows[1], "x"));
    }

    /// `logs` 的人读表：AGE / LEVEL / SOURCE / MESSAGE 一行一条，消息里的换行
    /// 压成空格（一条堆栈不该把表冲成七行）。
    #[test]
    fn log_rows_render_as_a_table() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64;
        let data = serde_json::json!({
            "count": 2,
            "newestSeq": 9,
            "droppedOlder": 3,
            "entries": [
                {"seq":8,"tsMs":now - 75_000,"level":"error","source":"skin:demo","message": ("line1\nline2")},
                {"seq":9,"tsMs":now - 2_000,"level":"warn","source":"backend","message":"boom"}
            ]
        });
        let out = pretty_data(&data);
        assert!(out.contains("2 line(s)"), "{}", out);
        assert!(out.contains("3 older dropped"), "{}", out);
        assert!(out.contains("newest seq: 9"), "{}", out);
        let line = out.lines().find(|l| l.contains("skin:demo")).unwrap();
        assert!(
            line.contains("line1 line2") && !line.contains("line1\nline2"),
            "{line}"
        );
        assert!(line.contains("ERROR"), "{line}");
        // 75 秒前 → 分档（跨机器计时有毫秒级抖动，只断言出现分档单位）
        assert!(line.contains('m'), "{line}");
        assert!(
            out.lines().any(|l| l.trim_start().starts_with("AGE")),
            "{out}"
        );
        // 空缓冲要说清为什么可能是空的，而不是打一张空表
        let empty = serde_json::json!({"count":0,"newestSeq":0,"droppedOlder":0,"entries":[]});
        assert!(pretty_data(&empty).contains("log buffer is empty"), "{out}");
        assert_eq!(age_of(10_000, 0), "10s");
        assert_eq!(age_of(10_000, 10_000), "0s");
    }

    /// 控制台接管的判据（1.3.0 实机 bug 的根）：**拿不到标准句柄不算重定向**。
    /// 判成重定向会提前 return，于是往无效句柄写、Rust 侧连错误都不报，
    /// 交互式 PowerShell 里一个字都不出、退出码还是 0。
    #[test]
    fn dead_std_handle_is_not_treated_as_redirection() {
        use super::StdOutKind::*;
        // 管道 / 文件：已重定向，绝不附加父控制台（一附写入就绕开管道）
        assert_eq!(classify_std_out(true, 1), Pipe);
        assert_eq!(classify_std_out(true, 3), Disk);
        assert!(!needs_attach(Pipe));
        assert!(!needs_attach(Disk));
        // 真控制台
        assert_eq!(classify_std_out(true, 2), Char);
        assert!(needs_attach(Char));
        // 拿不到句柄（GUI 子系统进程被交互式终端拉起）与类型未知：都要去附
        assert_eq!(classify_std_out(false, 0), Unusable);
        assert_eq!(classify_std_out(true, 0), Unusable);
        assert!(needs_attach(Unusable));
    }
}
