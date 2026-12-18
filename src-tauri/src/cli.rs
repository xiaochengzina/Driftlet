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

const HELP: &str = r#"driftlet pack —— 把皮肤文件夹打成 .dskin 分发包

用法：
  driftlet.exe pack <皮肤目录> [输出目录] [选项]

位置参数：
  <皮肤目录>   含 skin.json 的皮肤文件夹（已安装的或创作者目录都行）
  [输出目录]   默认当前目录；文件名按 <id>-<version>.dskin 生成

覆盖导出包 manifest 的展示字段（只影响写进 .dskin 的那份 skin.json，
**不改磁盘上的皮肤**；空串表示删除该字段）：
  --name <中名>        --name-en <英文名>
  --author <作者>      --version <版本号>
  --desc <中文简介>    --desc-en <英文简介>

其它：
  --lang <zh-CN|en>   提示信息语言，默认 zh-CN
  -h, --help          显示本帮助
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
        "driftlet —— 桌面皮肤/挂件平台。本可执行文件同时是 GUI 与命令行工具。\n\n\
         打包皮肤：\n\
         \x20 driftlet.exe pack <皮肤目录> [输出目录] [选项]    （详见 driftlet.exe pack --help）\n\n\
         控制本机【正在运行】的实例（一行一问，进程不另起）：\n",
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
                "写"
            } else {
                "读"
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
        "\n全局选项：\n\
         \x20 --json              输出单行 JSON（ok / data / error.code），给脚本与 agent 用\n\
         \x20 -h, --help          显示本帮助\n\n\
         权限口径：\n\
         \x20 [读] 任何时候可用；[写] 需要先在管理器「设置 → 高级」打开\n\
         \x20 「允许命令行控制本机 Driftlet」（默认关）。开着即向本机以你的身份\n\
         \x20 运行的任何进程开放全部写操作，含 backup-import 的整体覆盖。\n\n\
         鉴权：启动时在配置目录写 cli.token（仅当前用户可读），每条请求带上它；\n\
         挡的是其他登录用户与误连另一个实例，同用户进程读得到它——所以真防线是默认关。\n",
    );
    out
}

/// windows_subsystem = "windows" 的二进程默认没有控制台，直接 println 看不见。
/// 挂到父进程（cmd / PowerShell / Windows Terminal）的控制台后再输出。
#[cfg(target_os = "windows")]
fn attach_console() {
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType};
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleOutputCP,
    };
    unsafe {
        // 标准输出已被重定向（> file、管道、CI 捕获）时**不能**附加父控制台：
        // 一附加，写入就会绕开管道跑到控制台上，重定向方什么也拿不到。
        let redirected = match GetStdHandle(STD_OUTPUT_HANDLE) {
            Ok(h) => {
                let kind = GetFileType(h);
                kind == FILE_TYPE_PIPE || kind == FILE_TYPE_DISK
            }
            Err(_) => true,
        };
        if redirected {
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
    emit(&format!("打包失败：{}", msg));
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
        _ => Err(format!("{} 缺少取值", key)),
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
            _ if a.starts_with('-') => return Err(format!("未知选项：{}", a)),
            _ => positional.push(a.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        return Err(String::from("缺少皮肤目录参数"));
    }
    let skin_dir = PathBuf::from(&positional[0]);
    if !skin_dir.is_dir() {
        return Err(format!("文件夹不存在：{}", skin_dir.display()));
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
            "警告：skin.json 未声明 version —— 发布检查清单（指南 §8）要求声明版本号",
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
                "提示：min_host_version \"{}\" 不是纯数字点分形式（如 \"1.0.5\"）",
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
                "always_on_top=true ⇒ on_desktop 归一化为 false（两真归一）",
            ));
        }
        if !ch.is_empty() {
            notes.push(format!(
                "提示：window 默认值超出范围，安装端加载时将归一化为：{}",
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
            emit(&format!("参数错误：{}", e));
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
                "skin.json 缺少合法的 id 字段（小写字母、数字、中划线，以字母或数字开头，且非 Windows 保留设备名）",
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
                "version 不能包含 '/' 或 '\\\\'（用于输出文件名）：\"{}\"",
                v
            ));
        }
    }
    let base = match version {
        Some(v) => format!("{}-{}", id, v),
        None => id.clone(),
    };
    if let Err(e) = std::fs::create_dir_all(&req.out_dir) {
        return fail(&format!("无法创建输出目录：{}", e));
    }
    let out = req.out_dir.join(format!("{}.dskin", base));
    match package::create_package(&req.skin_dir, &out, &req.lang, &req.overrides) {
        Ok(count) => {
            let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            emit(&format!("已打包 {} 个文件 → {}", count, out.display()));
            emit(&format!("体积 {:.2} MB", size as f64 / 1048576.0));
            if !req.overrides.is_empty() {
                emit("（字段覆盖只写进包内 skin.json，磁盘上的皮肤未改动）");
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
            emit(&format!("失败（{}）：{}", code, msg));
        }
        1
    };

    let Some(token) = crate::cli_server::read_token() else {
        return report("not_running", "没有可连的 Driftlet 实例（或它尚未就绪）");
    };
    let req = serde_json::json!({
        "v": crate::cli_proto::PROTOCOL_VERSION,
        "token": token,
        "op": op,
        "args": args.iter().map(|s| serde_json::Value::String(s.clone())).collect::<Vec<_>>(),
    });

    let pipe = crate::cli_proto::pipe_name();
    let mut stream = match std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&pipe)
    {
        Ok(f) => f,
        Err(e) => return report("connect_failed", &format!("连不上 {}：{}", pipe, e)),
    };
    if stream
        .write_all(serde_json::to_string(&req).unwrap().as_bytes())
        .and_then(|_| stream.write_all(b"\n"))
        .is_err()
    {
        return report("write_failed", "发送请求失败");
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
            return report("read_failed", &format!("读取响应失败：{}", e));
        }
    }
    let buf = String::from_utf8_lossy(&buf).to_string();
    let line = buf.lines().next().unwrap_or("").to_string();
    let Ok(resp) = serde_json::from_str::<serde_json::Value>(&line) else {
        return report("bad_response", &format!("响应不是 JSON：{}", line));
    };
    let ok = resp["ok"].as_bool() == Some(true);
    if json_out {
        emit(&resp.to_string());
    } else if ok {
        emit(&pretty(&resp["data"]));
    } else {
        let c = resp["error"]["code"].as_str().unwrap_or("error");
        let m = resp["error"]["message"].as_str().unwrap_or("");
        emit(&format!("失败（{}）：{}", c, m));
        // confirm_required 的 data 才是这一步的目的（包内皮肤与权限声明）——
        // 只打 message 等于把「先看声明」又变回看不见
        if c == crate::cli_proto::code::CONFIRM_REQUIRED && resp["data"].is_object() {
            emit(&pretty_declare(&resp["data"]));
        }
    }
    if ok { 0 } else { 1 }
}

/// `confirm_required` 的人读排版：逐皮肤列敏感权限声明，与安装/导入向导同一口径。
fn pretty_declare(data: &serde_json::Value) -> String {
    let mut out = String::from("包内皮肤（敏感权限声明，安装向导同款）：\n");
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
                        "（无敏感权限）".to_string()
                    } else {
                        perms
                    }
                ));
            }
        }
        _ => out.push_str("  （包内没有皮肤）\n"),
    }
    if let Some(v) = data["backupAppVersion"].as_str() {
        out.push_str(&format!("备份来源版本：{}\n", v));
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
    use super::{absolutize_first_arg, display_width, top_level_help};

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
}
