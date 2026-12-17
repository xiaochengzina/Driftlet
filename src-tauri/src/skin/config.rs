use crate::skin::types::AppConfig;
use std::fs;
use std::io::Write;
use std::path::Path;

const CONFIG_FILENAME: &str = "config.json";

/// 当前生效主题（"light" / "dark"）：config.theme 为 auto 时按本地小时折算
///（06–18 浅色，否则深色——与前端 settings.ts timeBasedTheme 同规则）。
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

/// 本地小时（0–23）：Windows 走 GetLocalTime
fn local_hour() -> u32 {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    st.wHour as u32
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
                    normalize_mode_flags(&mut config);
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
pub(crate) fn normalize_mode_flags(config: &mut AppConfig) {
    for skin_cfg in config.skin_settings.values_mut() {
        let trues = [skin_cfg.always_on_top, skin_cfg.on_desktop]
            .iter()
            .filter(|b| **b)
            .count();
        if trues != 1 {
            skin_cfg.always_on_top = false;
            skin_cfg.on_desktop = true;
        }
    }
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
}
