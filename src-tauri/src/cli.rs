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

/// 命中 `pack` 子命令时返回进程退出码；其它情况返回 None（继续走 GUI 启动）。
pub fn dispatch(args: &[String]) -> Option<i32> {
    let first = args.first()?;
    if !first.eq_ignore_ascii_case("pack") {
        return None;
    }
    Some(run(&args[1..]))
}

/// windows_subsystem = "windows" 的二进程默认没有控制台，直接 println 看不见。
/// 挂到父进程（cmd / PowerShell / Windows Terminal）的控制台后再输出。
#[cfg(target_os = "windows")]
fn attach_console() {
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, FILE_TYPE_PIPE, GetFileType};
    use windows::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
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
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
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
