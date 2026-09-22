use crate::skin::types::AppConfig;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

const CONFIG_FILENAME: &str = "config.json";

/// 当前生效主题（"light" / "dark"）：config.theme 为 auto 时按本地小时折算
///（06–18 浅色，否则深色——与前端 settings.js timeBasedTheme 同规则）。
/// 桥烘焙（protocol.rs serve）与 set_theme 推送共用此解析。
/// 落点 = 本模块（2026-09 审查：此前住 commands.rs，协议层 protocol.rs
/// 反向引用命令层——依赖方向违反；主题解析只读 config + 本地小时）。
pub(crate) fn current_theme(state: &crate::AppState) -> String {
    let configured = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .theme
        .clone();
    match configured.as_str() {
        "light" | "dark" => configured,
        _ => {
            let hour = local_hour();
            if (6..18).contains(&hour) {
                "light".to_string()
            } else {
                "dark".to_string()
            }
        }
    }
}

/// 本地小时（0–23）：Windows 走 GetLocalTime；非 Windows 仅作编译占位
///（按 UTC 折算，本应用只发布 Windows 版）
fn local_hour() -> u32 {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::System::SystemInformation::GetLocalTime;
        let st = unsafe { GetLocalTime() };
        st.wHour as u32
    }
    #[cfg(not(target_os = "windows"))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        ((secs / 3600) % 24) as u32
    }
}

/// Load app config from disk. Returns default on missing/corrupt file.
pub fn load_config(config_dir: &Path) -> AppConfig {
    let path = config_dir.join(CONFIG_FILENAME);

    if !path.exists() {
        return AppConfig::default();
    }

    match fs::read_to_string(&path) {
        Ok(content) => {
            // Strip a UTF-8 BOM if present (Windows editors often save one);
            // otherwise serde_json rejects the file and the config would be
            // wrongly judged corrupt and reset.
            let content = content.trim_start_matches('\u{feff}');
            match serde_json::from_str::<AppConfig>(content) {
                Ok(mut config) => {
                    // language 字段加载路径归一化（与 set_language 命令的
                    // normalize 同口径）：手改/导入的 config.json 里它是自由
                    // 字符串，而该值会被烘焙进每个皮肤页面的注入桥 <script>——
                    // 不归一 = 脚本注入向量（审查 B-F1；桥侧另有 </ 转义兜底）
                    let norm = crate::i18n::normalize(&config.language);
                    if config.language != norm {
                        config.language = norm.to_string();
                    }
                    if normalize_mode_flags(&mut config) {
                        // 迁移结果立即落盘：否则 wallpaper_layer=true 会留到
                        // 下次偶然保存，每次启动都重复触发迁移与重绘。
                        if let Err(e) = save_config(config_dir, &config) {
                            log::warn!("Failed to persist migrated config: {}", e);
                        }
                        // 壁纸层迁移：旧版皮肤的壁纸表面可能留有黑色破洞
                        // （旧版无自愈），一次性强制重绘兜底（见
                        // normalize_mode_flags 注释）。
                        crate::desktop::repaint_wallpaper_surfaces_once();
                    }
                    config
                }
                Err(e) => {
                    // Corrupt — back up and start fresh
                    let backup = config_dir.join("config.json.bak");
                    let _ = fs::rename(&path, &backup);
                    log::warn!("Config corrupt, backed up: {}", e);
                    AppConfig::default()
                }
            }
        }
        Err(e) => {
            log::error!("Cannot read config: {}", e);
            AppConfig::default()
        }
    }
}

/// "always_on_top" / "on_desktop" are mutually exclusive and exactly one
/// must be on.  Older configs could persist an invalid combination;
/// normalize any non-single-true state to the default placement
/// (on-desktop).
///
/// 历史字段迁移：`wallpaper_layer`（壁纸层，已随本版本移除）为 true 的
/// 旧配置一律归一化为贴桌面，并清掉该标志（下次保存即恒为 false）。
/// 返回是否有条目发生了壁纸层迁移——仅启动加载路径关心：旧版壁纸层
/// 用户的壁纸表面可能留有黑色破洞，需要一次性强制重绘兜底（见
/// desktop.rs `repaint_wallpaper_surfaces_once`）。
pub(crate) fn normalize_mode_flags(config: &mut AppConfig) -> bool {
    let mut migrated_wallpaper = false;
    for skin_cfg in config.skin_settings.values_mut() {
        #[allow(deprecated)]
        if skin_cfg.wallpaper_layer {
            skin_cfg.wallpaper_layer = false;
            skin_cfg.always_on_top = false;
            skin_cfg.on_desktop = true;
            migrated_wallpaper = true;
        }
        let trues = [skin_cfg.always_on_top, skin_cfg.on_desktop]
            .iter()
            .filter(|b| **b)
            .count();
        if trues != 1 {
            skin_cfg.always_on_top = false;
            skin_cfg.on_desktop = true;
        }
    }
    migrated_wallpaper
}

/// Drop persisted entries (skin_settings / loaded_skins) for skins that no
/// longer exist on disk — folder deleted outside the app, or the author
/// changed the id — otherwise residue accumulates in config.json forever.
/// 分组归属表（skin_group_map）里的孤儿皮肤 id 一并清理；指向已消失组的
/// 条目同清（皮肤回落「未分组」语义）。
/// `exempt_ids` = 「有 skin.json 但解析失败」文件夹的派生 id（loader 的
/// unparseable_manifest_fallback_ids）——manifest 暂时损坏不等于皮肤不存
/// 在，其条目豁免清理（2026-09 全库审查 A-2；自定义 id + manifest 损坏的
/// 残余缝隙见该函数头注）。
/// Returns how many entries were removed.  Called at startup (lib.rs setup)
/// and after a backup import (backup.rs).
pub fn prune_stale_entries(
    config: &mut AppConfig,
    skins: &[crate::skin::types::Skin],
    exempt_ids: &[String],
) -> usize {
    let valid: std::collections::HashSet<&str> = skins
        .iter()
        .map(|s| s.id.as_str())
        .chain(exempt_ids.iter().map(|s| s.as_str()))
        .collect();
    let before =
        config.skin_settings.len() + config.loaded_skins.len() + config.skin_group_map.len();
    config
        .skin_settings
        .retain(|id, _| valid.contains(id.as_str()));
    config.loaded_skins.retain(|id| valid.contains(id.as_str()));
    let group_ids: std::collections::HashSet<&str> =
        config.skin_groups.iter().map(|g| g.id.as_str()).collect();
    config
        .skin_group_map
        .retain(|sid, gid| valid.contains(sid.as_str()) && group_ids.contains(gid.as_str()));
    before - config.skin_settings.len() - config.loaded_skins.len() - config.skin_group_map.len()
}

/// Save config to disk atomically (write temp, then rename)
pub fn save_config(config_dir: &Path, config: &AppConfig) -> Result<(), String> {
    fs::create_dir_all(config_dir).map_err(|e| format!("Cannot create config dir: {}", e))?;

    let final_path = config_dir.join(CONFIG_FILENAME);
    let temp_path = config_dir.join(format!("{}.tmp", CONFIG_FILENAME));

    let json =
        serde_json::to_string_pretty(config).map_err(|e| format!("Serialization error: {}", e))?;

    let mut tmp =
        fs::File::create(&temp_path).map_err(|e| format!("Cannot create temp file: {}", e))?;
    tmp.write_all(json.as_bytes())
        .map_err(|e| format!("Cannot write config: {}", e))?;
    tmp.sync_all()
        .map_err(|e| format!("Cannot sync config: {}", e))?;

    fs::rename(&temp_path, &final_path).map_err(|e| format!("Cannot finalize config: {}", e))?;

    Ok(())
}

/// v1 → v2 迁移：「皮肤设置」页用户值从 config.json 的 skin_settings[id].custom
/// 迁到各皮肤文件夹的 settings.json（见 skin/settings.rs）。
///
/// 在扫描皮肤之后、load_config 之前调用。规则：
/// - version >= 2 或文件缺失/损坏 → 直接返回（损坏由 load_config 兜底处理）。
/// - 逐个非空 custom：若目标 settings.json 已存在则以现有文件为准（不覆盖），
///   否则原子写入；成功后从原始 JSON 抹掉该 custom。
/// - 全部成功 → version 升为 2 并原子写回；某皮肤写入失败 → 保留其 custom 且
///   不升版本号，下次启动重试（防数据丢失）。已成功的条目照常写回。
/// - 孤儿条目（皮肤已不存在）：custom 直接随版本升级丢弃——与启动时 prune
///   删除孤儿条目的语义一致。`exempt_ids`（manifest 解析失败文件夹的派生
///   id）不算孤儿：保留 custom 且不升版本号，修好 manifest 后重试（同写
///   入失败的保守语义，2026-09 全库审查 A-2）。
pub fn migrate_v1_custom_settings(
    config_dir: &Path,
    skin_dirs: &[(String, PathBuf)],
    exempt_ids: &[String],
) {
    let path = config_dir.join(CONFIG_FILENAME);
    let Ok(raw) = fs::read_to_string(&path) else {
        return; // 缺失或不可读：无需迁移（损坏交给 load_config 备份重置）
    };
    let Ok(mut json) =
        serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
    else {
        return; // 损坏：由 load_config 备份重置
    };
    // 合法 JSON 但非对象（如 `[]`）：结构不符，同样交给 load_config 兜底。
    // 不能往下走——末尾的 json["version"]=... 对非对象会 panic。
    if !json.is_object() {
        return;
    }
    let version = json.get("version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version >= 2 {
        return;
    }

    let mut all_ok = true;
    if let Some(skin_settings) = json
        .get_mut("skin_settings")
        .and_then(|v| v.as_object_mut())
    {
        for (id, entry) in skin_settings.iter_mut() {
            let custom = entry.get_mut("custom").and_then(|c| c.as_object_mut());
            let Some(custom) = custom else { continue };
            if custom.is_empty() {
                entry.as_object_mut().unwrap().remove("custom");
                continue;
            }
            match skin_dirs.iter().find(|(sid, _)| sid == id) {
                Some((_, dir)) => {
                    let target = dir.join(crate::skin::settings::SETTINGS_FILENAME);
                    // 已存在的 settings.json 以现有文件为准，不覆盖
                    let migrated = target.exists() || {
                        let values: serde_json::Map<String, serde_json::Value> = custom.clone();
                        match crate::skin::settings::save_skin_settings(dir, &values) {
                            Ok(()) => true,
                            Err(e) => {
                                log::warn!("Failed to migrate custom settings for '{}': {}", id, e);
                                false
                            }
                        }
                    };
                    if migrated {
                        entry.as_object_mut().unwrap().remove("custom");
                    } else {
                        all_ok = false; // 保留 custom，下次启动重试
                    }
                }
                None => {
                    if exempt_ids.iter().any(|e| e == id) {
                        // manifest 解析失败的文件夹：皮肤大概率还在，保留
                        // custom 不升版本号——修好后下次启动重试（勿回归：
                        // 此处曾直接丢弃，见函数头注 A-2）
                        all_ok = false;
                        continue;
                    }
                    // 孤儿条目：皮肤已不存在，custom 随版本升级丢弃
                    entry.as_object_mut().unwrap().remove("custom");
                }
            }
        }
    }

    if all_ok {
        json["version"] = serde_json::json!(2);
    }
    if let Err(e) = write_raw_config(config_dir, &json) {
        log::warn!("Failed to write back migrated config: {}", e);
    }
}

/// 把迁移后的原始 JSON 原子写回 config.json（tmp + rename + sync，同 save_config）
fn write_raw_config(config_dir: &Path, json: &serde_json::Value) -> Result<(), String> {
    let final_path = config_dir.join(CONFIG_FILENAME);
    let temp_path = config_dir.join(format!("{}.tmp", CONFIG_FILENAME));

    let text =
        serde_json::to_string_pretty(json).map_err(|e| format!("Serialization error: {}", e))?;

    let mut tmp =
        fs::File::create(&temp_path).map_err(|e| format!("Cannot create temp file: {}", e))?;
    tmp.write_all(text.as_bytes())
        .map_err(|e| format!("Cannot write config: {}", e))?;
    tmp.sync_all()
        .map_err(|e| format!("Cannot sync config: {}", e))?;

    fs::rename(&temp_path, &final_path).map_err(|e| format!("Cannot finalize config: {}", e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_config_normalizes_language_field() {
        // B-F1：language 会烘焙进皮肤桥 <script>——加载路径必须归一化，
        // 手改/导入的 config.json 携带的自由字符串不得直通
        let dir = std::env::temp_dir().join(format!(
            "driftlet-lang-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        // AppConfig 的 version / loaded_skins / skin_settings 是无默认值的
        // 必填字段——只写 language 的极简 JSON 会被判损坏重置（本机恰为中文
        // 环境时 default_language() 兜底成 zh-CN 而假性通过，英文 CI 露馅）。
        // 必须写完整结构才真正走到归一化路径
        fs::write(
            dir.join(CONFIG_FILENAME),
            r#"{"version":2,"loaded_skins":[],"skin_settings":{},"language":"zh</script><script>alert(1)</script>"}"#,
        )
        .unwrap();
        let config = load_config(&dir);
        assert_eq!(config.language, "zh-CN", "非法 language 必须归一化");
        assert!(!config.language.contains("</"), "注入序列不得存活");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_config_tolerates_utf8_bom() {
        let dir = std::env::temp_dir().join(format!(
            "driftlet-bom-config-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();

        let json = serde_json::to_string(&AppConfig {
            theme: "dark".to_string(),
            ..AppConfig::default()
        })
        .unwrap();
        // Windows editors often save UTF-8 with a BOM.
        fs::write(dir.join(CONFIG_FILENAME), format!("\u{feff}{}", json)).unwrap();

        let config = load_config(&dir);
        assert_eq!(config.theme, "dark", "BOM'd config must parse, not reset");
        assert!(
            !dir.join("config.json.bak").exists(),
            "BOM'd config must not be judged corrupt"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    fn unique_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "driftlet-migrate-{}-{}-{}",
            tag,
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn read_raw(dir: &Path) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(dir.join(CONFIG_FILENAME)).unwrap()).unwrap()
    }

    #[test]
    fn migrate_moves_custom_to_settings_json() {
        let dir = unique_dir("move");
        let skin_dir = unique_dir("move-skin");
        fs::write(
            dir.join(CONFIG_FILENAME),
            r##"{"version":1,"skin_settings":{"my-skin":{"opacity":0.8,"custom":{"accent":"#00ff00"}}}}"##,
        )
        .unwrap();

        migrate_v1_custom_settings(&dir, &[("my-skin".to_string(), skin_dir.clone())], &[]);

        // 值写入皮肤文件夹，config.json 抹掉 custom 并升版本
        let values = crate::skin::settings::load_skin_settings(&skin_dir);
        assert_eq!(values["accent"], "#00ff00");
        let raw = read_raw(&dir);
        assert_eq!(raw["version"], 2);
        assert!(raw["skin_settings"]["my-skin"].get("custom").is_none());
        // 窗口页数据原样保留
        assert_eq!(raw["skin_settings"]["my-skin"]["opacity"], 0.8);

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&skin_dir);
    }

    #[test]
    fn migrate_keeps_existing_settings_file() {
        let dir = unique_dir("keep");
        let skin_dir = unique_dir("keep-skin");
        // settings.json 已存在 → 以现有文件为准，不覆盖
        fs::write(skin_dir.join("settings.json"), r##"{"accent":"#ffffff"}"##).unwrap();
        fs::write(
            dir.join(CONFIG_FILENAME),
            r##"{"version":1,"skin_settings":{"my-skin":{"custom":{"accent":"#00ff00"}}}}"##,
        )
        .unwrap();

        migrate_v1_custom_settings(&dir, &[("my-skin".to_string(), skin_dir.clone())], &[]);

        let values = crate::skin::settings::load_skin_settings(&skin_dir);
        assert_eq!(
            values["accent"], "#ffffff",
            "existing settings.json must win"
        );
        let raw = read_raw(&dir);
        assert_eq!(raw["version"], 2);
        assert!(raw["skin_settings"]["my-skin"].get("custom").is_none());

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&skin_dir);
    }

    #[test]
    fn migrate_drops_orphan_custom_and_bumps_version() {
        let dir = unique_dir("orphan");
        fs::write(
            dir.join(CONFIG_FILENAME),
            r#"{"version":1,"skin_settings":{"gone-skin":{"custom":{"a":1}}}}"#,
        )
        .unwrap();

        migrate_v1_custom_settings(&dir, &[], &[]);

        let raw = read_raw(&dir);
        assert_eq!(raw["version"], 2);
        assert!(raw["skin_settings"]["gone-skin"].get("custom").is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_retries_failed_skin_without_bumping_version() {
        let dir = unique_dir("retry");
        // 皮肤目录路径上是一个普通文件 → 写入必然失败
        let blocker = unique_dir("retry-block");
        let bad_dir = blocker.join("not-a-dir");
        fs::write(&bad_dir, b"file, not a directory").unwrap();
        fs::write(
            dir.join(CONFIG_FILENAME),
            r##"{"version":1,"skin_settings":{"my-skin":{"custom":{"accent":"#00ff00"}}}}"##,
        )
        .unwrap();

        migrate_v1_custom_settings(&dir, &[("my-skin".to_string(), bad_dir)], &[]);

        // 写入失败：custom 保留、版本不升，下次启动重试
        let raw = read_raw(&dir);
        assert_eq!(raw["version"], 1);
        assert_eq!(
            raw["skin_settings"]["my-skin"]["custom"]["accent"],
            "#00ff00"
        );

        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&blocker);
    }

    #[test]
    fn migrate_skips_v2_config() {
        let dir = unique_dir("v2");
        let original =
            r##"{"version":2,"skin_settings":{"my-skin":{"custom":{"accent":"#00ff00"}}}}"##;
        fs::write(dir.join(CONFIG_FILENAME), original).unwrap();

        migrate_v1_custom_settings(&dir, &[], &[]);

        // v2 直接返回，文件一字节不动（custom 键如出现也原样保留，
        // serde 读入 AppConfig 时会忽略它）
        assert_eq!(
            fs::read_to_string(dir.join(CONFIG_FILENAME)).unwrap(),
            original
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrate_ignores_non_object_config() {
        let dir = unique_dir("nonobj");
        // 合法 JSON 但非对象：不得 panic（此前 json["version"]=... 会崩），
        // 文件原样保留，交给 load_config 备份重置
        fs::write(dir.join(CONFIG_FILENAME), "[]").unwrap();

        migrate_v1_custom_settings(&dir, &[], &[]);

        assert_eq!(fs::read_to_string(dir.join(CONFIG_FILENAME)).unwrap(), "[]");

        let _ = fs::remove_dir_all(&dir);
    }

    /// 2026-09 全库审查 A-2 回归：manifest 解析失败文件夹的派生 id 在豁免
    /// 清单里时，prune 不得删其条目；不在豁免清单（真孤儿）才删。
    #[test]
    fn prune_exempts_unparseable_manifest_fallback_ids() {
        let mut cfg = AppConfig {
            loaded_skins: vec!["broken-skin".to_string(), "gone-skin".to_string()],
            ..AppConfig::default()
        };
        cfg.skin_settings.insert(
            "broken-skin".to_string(),
            crate::skin::types::SkinRuntimeConfig::default(),
        );
        cfg.skin_settings.insert(
            "gone-skin".to_string(),
            crate::skin::types::SkinRuntimeConfig::default(),
        );
        cfg.skin_group_map
            .insert("broken-skin".to_string(), "grp".to_string());
        cfg.skin_groups.push(crate::skin::types::SkinGroup {
            id: "grp".to_string(),
            name: "g".to_string(),
            collapsed: false,
        });

        let removed = prune_stale_entries(&mut cfg, &[], &["broken-skin".to_string()]);

        // 真孤儿 gone-skin 被清；豁免的 broken-skin 三类条目全留
        assert!(cfg.skin_settings.contains_key("broken-skin"));
        assert!(cfg.loaded_skins.iter().any(|s| s == "broken-skin"));
        assert_eq!(
            cfg.skin_group_map.get("broken-skin"),
            Some(&"grp".to_string())
        );
        assert!(!cfg.skin_settings.contains_key("gone-skin"));
        assert!(!cfg.loaded_skins.iter().any(|s| s == "gone-skin"));
        assert!(removed > 0);
    }

    /// 2026-09 全库审查 A-2 回归：v1 迁移遇到豁免 id（manifest 损坏）时
    /// 保留 custom 且不升版本号（修好后重试），不是当孤儿丢弃。
    #[test]
    fn migrate_keeps_custom_for_exempt_broken_manifest() {
        let dir = unique_dir("exempt");
        fs::write(
            dir.join(CONFIG_FILENAME),
            r##"{"version":1,"skin_settings":{"broken-skin":{"custom":{"accent":"#00ff00"}}}}"##,
        )
        .unwrap();

        migrate_v1_custom_settings(&dir, &[], &["broken-skin".to_string()]);

        let raw = read_raw(&dir);
        assert_eq!(
            raw["version"], 1,
            "exempt id must hold the version back for retry"
        );
        assert_eq!(
            raw["skin_settings"]["broken-skin"]["custom"]["accent"],
            "#00ff00"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
