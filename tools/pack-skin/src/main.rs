//! pack-skin — Driftlet 皮肤打包工具
//!
//! 把皮肤文件夹打成 `<id>-<version>.dskin`（zip 格式）。
//! 打包前按与 Driftlet 管理器一致的规则校验 skin.json：
//! 用与安装端（src-tauri/src/skin/types.rs）相同的强类型 SkinManifest
//! 完整反序列化（settings[].type 非法、window.width 非数字等一律拒绝），
//! 再检查 id 合法（含 Windows 保留设备名）、入口文件名合法且存在。
//!
//! 用法：pack-skin <皮肤文件夹> [输出目录]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
// 清单形状、安全上限、校验内核、排除清单与探尺寸函数全部来自 skin-schema——
// 与安装端共用同一份定义（旧的手工镜像 + 对拍脚本已随之下架）。
use skin_schema::{
    MAX_FILES, MAX_MANIFEST_BYTES, MAX_PACKAGE_BYTES, MAX_PREVIEW_DIMENSION, MAX_SETTINGS_COUNT,
    MAX_TOTAL_BYTES, PREVIEW_FILE_NAMES, SKIP_DIRS, SkinManifest, image_dimensions,
    is_excluded_package_file, is_url_entry, is_valid_entry_name, parse_version, skin_id_shape_ok,
};

// ---------------------------------------------------------------
// 以下 serde 结构复制精简自安装端 src-tauri/src/skin/types.rs，
// 两边字段/默认值保持一致 —— 保证「打包放行 = 安装放行」。
// 安装端结构改动时这里要同步。
// ---------------------------------------------------------------

fn fail(msg: &str) -> ! {
    eprintln!("打包失败：{}", msg);
    std::process::exit(1);
}

/// 递归收集要打包的文件（相对路径）；读取目录/条目出错记入 errs，不再静默跳过
fn collect(dir: &Path, base: &Path, out: &mut Vec<PathBuf>, errs: &mut Vec<String>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(e) => {
            errs.push(format!("无法读取目录 {}：{}", dir.display(), e));
            return;
        }
    };
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                errs.push(format!("无法读取 {} 下的条目：{}", dir.display(), e));
                continue;
            }
        };
        let p = entry.path();
        if p.is_dir() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                if SKIP_DIRS.contains(&name) {
                    continue;
                }
            }
            collect(&p, base, out, errs);
        } else if p.is_file() {
            if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_ascii_lowercase();
                if is_excluded_package_file(&lower) {
                    // 根目录的排除项属预期（运行时数据/旧产物），静默跳过；
                    // 子目录里出现同名条目多半是误放，静默丢弃易误导，提示一下
                    if dir != base {
                        eprintln!("提示：跳过子目录中的排除条目 {}", p.display());
                    }
                    continue;
                }
            }
            if let Ok(rel) = p.strip_prefix(base) {
                out.push(rel.to_path_buf());
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("用法：pack-skin <皮肤文件夹> [输出目录]");
        println!("把皮肤文件夹打包成 <id>-<version>.dskin（zip 格式）。");
        std::process::exit(if args.is_empty() { 1 } else { 0 });
    }

    let skin_dir = PathBuf::from(&args[0]);
    if !skin_dir.is_dir() {
        fail(&format!("文件夹不存在：{}", skin_dir.display()));
    }

    // 校验 skin.json（容忍 UTF-8 BOM）：先查体积上限（对齐安装端 loader.rs），
    // 再用与安装端同一套强类型 SkinManifest 完整反序列化，
    // settings[].type 非法、window.width 非数字等在此拒绝，错误信息自带 serde 行列号
    let skin_json_path = skin_dir.join("skin.json");
    let size = fs::metadata(&skin_json_path)
        .unwrap_or_else(|_| fail("找不到 skin.json —— 这不是一个皮肤文件夹"))
        .len();
    if size > MAX_MANIFEST_BYTES {
        fail(&format!(
            "skin.json 体积超限：{} 字节（上限 {} 字节）",
            size, MAX_MANIFEST_BYTES
        ));
    }
    let raw = fs::read_to_string(&skin_json_path)
        .unwrap_or_else(|e| fail(&format!("无法读取 skin.json：{}", e)));
    let manifest: SkinManifest = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
        .unwrap_or_else(|e| fail(&format!("skin.json 校验失败：{}", e)));
    // CLI 展示名：中文缺失回退英文（与管理器显示同规则）
    let name = manifest
        .name_zh
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| manifest.name_en.clone().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let id = manifest
        .id
        .as_deref()
        .filter(|s| skin_id_shape_ok(s))
        .unwrap_or_else(|| fail("skin.json 缺少合法的 id 字段（小写字母、数字、中划线，以字母或数字开头，且非 Windows 保留设备名，如 \"my-skin\"）"));
    let is_web = is_url_entry(&manifest.entry);
    if !is_web && !is_valid_entry_name(&manifest.entry) {
        fail(&format!(
            "入口文件 '{}' 不是合法的文件名（不能包含 \"..\"、'/'、'\\'、':'）",
            manifest.entry
        ));
    }
    if !is_web && !skin_dir.join(&manifest.entry).exists() {
        fail(&format!("入口文件 '{}' 不存在", manifest.entry));
    }
    // settings 声明校验（安装端 loader.rs 的镜像——超量卡设置页；重复 key
    // 时 effective_settings（后写赢）与 skin_set_setting（先找赢）口径分裂，
    // 打包期即拦下比安装期报错对创作者更友好）
    if manifest.settings.len() > MAX_SETTINGS_COUNT {
        fail(&format!(
            "settings 声明条数超限：{} 条（上限 {} 条）",
            manifest.settings.len(),
            MAX_SETTINGS_COUNT
        ));
    }
    {
        let mut seen = std::collections::HashSet::new();
        for def in &manifest.settings {
            if !seen.insert(def.key.as_str()) {
                fail(&format!("settings 存在重复的 key：\"{}\"", def.key));
            }
        }
    }
    // 预览图尺寸上限（与安装端 package.rs 同口径）：头解析不出尺寸
    // （损坏/格式不明）只警告——那种图浏览器同样解不出，无内存风险
    for name in PREVIEW_FILE_NAMES {
        let path = skin_dir.join(name);
        if !path.is_file() {
            continue;
        }
        match image_dimensions(&path) {
            Some((w, h)) if w.max(h) > MAX_PREVIEW_DIMENSION => {
                fail(&format!(
                    "预览图 '{}' 尺寸 {}×{} 超过上限（最大边长 {} 像素）——管理器列表按 96px 高显示，超大预览只会白占内存",
                    name, w, h, MAX_PREVIEW_DIMENSION
                ));
            }
            Some(_) => {}
            None => eprintln!("警告：无法读取预览图 '{}' 的尺寸，跳过上限检查", name),
        }
        break;
    }
    let version = manifest.version.as_deref();
    match version {
        // 指南 §8 要求声明 version（更新包据此判断升级/降级），缺了只警告不拦
        None => {
            eprintln!("警告：skin.json 未声明 version —— 发布检查清单（指南 §8）要求声明版本号")
        }
        // version 会拼进输出文件名，路径分隔符会让文件写到意外位置
        Some(v) if v.contains('/') || v.contains('\\') => fail(&format!(
            "version 不能包含 '/' 或 '\\\\'（用于输出文件名）：\"{}\"",
            v
        )),
        _ => {}
    }
    if let Some(v) = manifest.min_host_version.as_deref() {
        // 与安装端 update::parse_version 同口径（见本文件 parse_version
        // 镜像）——安装端「提示不拦截」，旧的严格数字段校验会拦下安装端本可
        // 接受的 "1.2-beta" / "1.0.x" 等写法（能装却打不出包）。非纯数字
        // 点分形式只作创作规范提示，不拦截。
        let segs = parse_version(v);
        let strict = v
            .trim()
            .trim_start_matches(['v', 'V'])
            .split('.')
            .all(|seg| !seg.is_empty() && seg.chars().all(|c| c.is_ascii_digit()));
        if !strict {
            eprintln!(
                "提示：min_host_version \"{}\" 不是纯数字点分形式（如 \"1.0.5\"）——安装端将按 {:?} 解析",
                v, segs
            );
        }
    }
    // 窗口默认值归一化镜像（安装端 loader.rs 加载时钳制：宽高 [1,10000]、
    // opacity 非有限/越界回落 [0.1,1.0]、zoom [0.5,2.0] 非有限归 1.0、
    // refresh_seconds ≤24h、snap_gap ≤200）：打包不改包内容，但声明值会被钳
    // 时提示创作者「安装生效值 ≠ 声明值」（所见即所得；归一化非拒绝，无放行分歧）
    {
        let w = &manifest.window;
        let cw = w.width.clamp(1, 10000);
        let ch = w.height.clamp(1, 10000);
        let cop = if w.opacity.is_finite() {
            w.opacity.clamp(0.1, 1.0)
        } else {
            1.0
        };
        let czoom = if w.zoom.is_finite() {
            w.zoom.clamp(0.5, 2.0)
        } else {
            1.0
        };
        let crs = w.refresh_seconds.map(|s| s.min(86400));
        let cgap = w.snap_gap.min(200);
        let mut notes = Vec::new();
        if cw != w.width {
            notes.push(format!("width {} → {}", w.width, cw));
        }
        if ch != w.height {
            notes.push(format!("height {} → {}", w.height, ch));
        }
        if cop != w.opacity {
            notes.push(format!("opacity {} → {}", w.opacity, cop));
        }
        if czoom != w.zoom {
            notes.push(format!("zoom {} → {}", w.zoom, czoom));
        }
        if crs != w.refresh_seconds {
            notes.push(format!(
                "refresh_seconds {:?} → {:?}",
                w.refresh_seconds, crs
            ));
        }
        if cgap != w.snap_gap {
            notes.push(format!("snap_gap {} → {}", w.snap_gap, cgap));
        }
        // 两真归一化（安装端 loader.rs：always_on_top=true ⇒ on_desktop 强制
        // false——作者只写 always_on_top 时 serde default_true 会补出两真，
        // 双写同真同样命中；与安装生效值对齐的同款提示哲学）
        if w.always_on_top && w.on_desktop {
            notes.push("always_on_top=true ⇒ on_desktop 归一化为 false（两真归一）".to_string());
        }
        if !notes.is_empty() {
            eprintln!(
                "提示：window 默认值超出范围，安装端加载时将归一化为：{}",
                notes.join("、")
            );
        }
    }

    // 收集文件（排序保证可复现）；目录/条目读取错误汇总后一并报出
    let mut files = Vec::new();
    let mut errs = Vec::new();
    collect(&skin_dir, &skin_dir, &mut files, &mut errs);
    if !errs.is_empty() {
        fail(&format!("收集文件时出错：\n  {}", errs.join("\n  ")));
    }
    if files.is_empty() {
        fail("皮肤文件夹是空的");
    }
    files.sort();

    // 与安装端一致的安全上限：超限的包即使打出也装不上，直接拦下
    if files.len() > MAX_FILES {
        fail(&format!(
            "文件数超过安装上限：{} 个（上限 {} 个）",
            files.len(),
            MAX_FILES
        ));
    }
    let mut total_bytes: u64 = 0;
    for rel in &files {
        let len = fs::metadata(skin_dir.join(rel))
            .unwrap_or_else(|e| fail(&format!("读取文件信息失败 {}：{}", rel.display(), e)))
            .len();
        total_bytes += len;
    }
    if total_bytes > MAX_TOTAL_BYTES {
        fail(&format!(
            "文件总体积超过安装上限：{:.1} MB（上限 {} MB）",
            total_bytes as f64 / 1024.0 / 1024.0,
            MAX_TOTAL_BYTES / 1024 / 1024
        ));
    }

    let out_dir = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    if let Err(e) = fs::create_dir_all(&out_dir) {
        fail(&format!("无法创建输出目录：{}", e));
    }
    let base = match version {
        Some(v) => format!("{}-{}", id, v),
        None => id.to_string(),
    };
    let out_path = out_dir.join(format!("{}.dskin", base));

    // 写 zip（deflate 压缩；非 ASCII 文件名自动置 UTF-8 标志）
    let file =
        fs::File::create(&out_path).unwrap_or_else(|e| fail(&format!("无法创建输出文件：{}", e)));
    let mut zw = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for rel in &files {
        // zip 内路径统一用正斜杠
        let rel_unix = rel.to_string_lossy().replace('\\', "/");
        zw.start_file(&rel_unix, opts)
            .unwrap_or_else(|e| fail(&format!("写入失败：{}", e)));
        let data = fs::read(skin_dir.join(rel))
            .unwrap_or_else(|e| fail(&format!("读取文件失败 {}：{}", rel_unix, e)));
        zw.write_all(&data)
            .unwrap_or_else(|e| fail(&format!("写入失败：{}", e)));
    }
    zw.finish()
        .unwrap_or_else(|e| fail(&format!("写入失败：{}", e)));

    let size = fs::metadata(&out_path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_PACKAGE_BYTES {
        let _ = fs::remove_file(&out_path); // 超限包装不上，不留残次品
        fail(&format!(
            "压缩包体积超过安装上限：{:.1} MB（上限 {} MB）—— 请精简皮肤资源",
            size as f64 / 1024.0 / 1024.0,
            MAX_PACKAGE_BYTES / 1024 / 1024
        ));
    }

    println!("打包完成：{}", out_path.display());
    println!(
        "  皮肤：{}（{}{}）",
        name,
        id,
        version.map(|v| format!(" v{}", v)).unwrap_or_default()
    );
    println!("  文件：{} 个，{:.1} KB", files.len(), size as f64 / 1024.0);
}
