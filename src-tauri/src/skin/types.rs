use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

// 清单数据结构与安全上限已上提到 `skin-schema`（宿主 GUI 与 CLI 共用，杜绝双侧漂移）——
// 这里原样 re-export，宿主内 `crate::skin::types::X` 的既有引用路径保持不变。
pub use skin_schema::{
    MAX_DIMENSION, MAX_SETTINGS_COUNT, MIN_OPACITY, SkinManifest, SkinSettingDef, SkinSettingKind,
    clamp_zoom, is_url_entry,
};

/// 皮肤窗口入场/出场淡入淡出时长（毫秒，入场略慢于出场）。单一锚点：
/// 桥 CSS 烘焙（protocol.rs bridge_css 的 deskFadeIn）、运行时 eval
///（window/factory.rs fade_in_js/fade_out_js）、网页皮肤初始化脚本
///（web_fade_in_script）、销毁前阻塞等待（fade_out_for_destroy）四处
/// 共用——销毁等待必须覆盖动画时长，字面量散落会改一处漏其余
///（2026-09 审查 B 面）。
pub const FADE_IN_MS: u64 = 180;
pub const FADE_OUT_MS: u64 = 150;

/// Full runtime representation of a skin
#[derive(Debug, Clone, Serialize)]
pub struct Skin {
    pub id: String,
    pub manifest: SkinManifest,
    pub directory: PathBuf,
    /// 副本来源标记（skin.json 的 `x-driftlet-origin`，形如 "<源id>@<创建时源版本>"）。
    /// loader 单独从 manifest 文本提取——不放进 SkinManifest（它是宿主与打包端
    /// 共用的清单契约，副本元数据只归宿主）。非副本皮肤为 None。
    pub origin: Option<String>,
}

/// Lightweight info sent to frontend for listing
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize)]
pub struct SkinInfo {
    pub id: String,
    /// 中文皮肤名（manifest 的 name_zh——旧字段名 name 经 alias 解析进这里；
    /// 前端 dom.ts dispName 按界面语言选取，缺失/为空回退 name_en）
    pub name_zh: String,
    /// 英文皮肤名（同 name_zh 的选取规则）
    pub name_en: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    /// 中文简介（manifest 的 description_zh，旧字段名 description 经 alias）
    pub description_zh: Option<String>,
    /// 英文简介（同 name_en 的选取规则）
    pub description_en: Option<String>,
    pub loaded: bool,
    /// 已加载但窗口当前不可见（全局快捷键/托盘/Alt+F4 隐藏）——真实窗口
    /// 状态（IsWindowVisible），不是「按没按过热键」的簿记
    pub hidden: bool,
    /// 已手动冻结（演示层定格显示中；运行时状态，不持久化）
    pub frozen: bool,
    /// Absolute path to preview image (preview.png / preview.jpg) if present
    pub preview: Option<String>,
}

/// Full detail for config panel
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize)]
pub struct SkinDetail {
    pub id: String,
    /// 同 SkinInfo.name_zh 的口径
    pub name_zh: String,
    /// 英文皮肤名（同 SkinInfo.name_en 的选取规则）
    pub name_en: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    /// 同 SkinInfo.description_zh 的口径
    pub description_zh: Option<String>,
    /// 英文简介（同 name_en 的选取规则）
    pub description_en: Option<String>,
    pub directory: String,
    pub loaded: bool,
    /// 同 SkinInfo.hidden：已加载但窗口当前不可见（真实窗口状态）
    pub hidden: bool,
    /// 冻结显示中（手动冻结 ∪ 专注模式冻结；运行时状态，不持久化）——
    /// 徽标与全部入口（托盘 / 右键 / 编辑器）统一口径；用户解冻优先
    pub frozen: bool,
    /// skin.json 声明的敏感权限（原样透传，前端按分级展示）
    pub permissions: Vec<String>,
    pub config: SkinRuntimeConfig,
    /// Custom settings schema declared in skin.json
    pub settings_schema: Vec<SkinSettingDef>,
    /// Effective custom setting values (schema defaults merged with persisted
    /// overrides), keyed by setting key
    #[cfg_attr(test, ts(type = "Record<string, unknown>"))]
    pub settings_values: serde_json::Map<String, serde_json::Value>,
    /// 副本来源标记原串（"<源id>@<创建时源版本>"；非副本为 None）
    pub origin: Option<String>,
    /// 源皮肤显示名（供「副本 · 源自 X」展示；源已删除为 None）
    pub origin_name: Option<String>,
    /// 源当前版本号——仅当与 origin 记录版本不同时为 Some（= 可同步）；
    /// 源不存在或与记录一致时为 None
    pub origin_update: Option<String>,
}

/// Per-skin runtime configuration (persisted)
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinRuntimeConfig {
    pub opacity: f64,
    pub always_on_top: bool,
    pub on_desktop: bool,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub position_locked: bool,
    /// 拖拽边框缩放开关：None = 跟随 skin.json 的 window.resizable（老配置
    /// 升级后字段缺失即 None）；Some(v) = 用户在「窗口」页的显式选择。
    #[serde(default)]
    pub resizable: Option<bool>,
    /// 缩放比例：None = 跟随 skin.json 的 window.zoom（老配置缺失即 None）；
    /// Some(v) = 用户在「窗口」页的显式选择（0.5–2.0）。实际窗口尺寸 =
    /// 基础尺寸 × zoom，内容经 WebView2 ZoomFactor 同倍缩放。
    #[serde(default)]
    pub zoom: Option<f64>,
    /// 鼠标穿透开关：开启后皮肤窗口不再响应鼠标（点击直达下层窗口/桌面），
    /// 交互（拖动、点按）只能先回管理器关闭。实现机制见 docs/关键机制.md
    /// 「鼠标穿透」——tao 的 set_ignore_cursor_events 给顶层窗口置
    /// WS_EX_TRANSPARENT|WS_EX_LAYERED，无边框子类按 HWND 登记放行这两位。
    #[serde(default)]
    pub click_through: bool,
    /// 边缘吸附开关：None = 跟随 skin.json 的 window.edge_snap（老配置
    /// 升级后字段缺失即 None）；Some(v) = 用户在「窗口」页/右键快捷段的
    /// 显式选择。（与 resizable/zoom 同一 Option 跟随模式——审查 F2-A：
    /// 裸 bool 让旧持久化条目永不跟随 manifest 新声明）
    #[serde(default)]
    pub edge_snap: Option<bool>,
    /// 吸附间距（逻辑像素）：None = 跟随 manifest 默认；Some(v) = 用户显式选择。
    #[serde(default)]
    pub snap_gap: Option<u32>,
    /// 皮肤专属显隐热键（"" = 未设置）：按下切换该皮肤窗口显隐——
    /// 注册表常驻（hotkey.rs 的 SKIN_HOTKEYS），皮肤未加载时按下静默
    /// 无效果（无窗可切），不需加载/卸载钩子。
    #[serde(default)]
    pub hotkey: String,
    /// 专注模式白名单（豁免）：专注模式进入时不隐藏/不卸载该皮肤。
    /// 专注模式面板集中管理。
    #[serde(default)]
    pub focus_exempt: bool,
    // 「皮肤设置」页的用户值存在皮肤文件夹的 settings.json 里，不在此结构
    // （旧配置的 custom 键由 v1→v2 迁移处理，serde 读入时自动忽略）。
}

impl SkinRuntimeConfig {
    /// 按 skin.json 的 window 默认值构造（尚未持久化过配置的皮肤）：
    /// 位置 x/y 与用户覆盖项（resizable/zoom 等）保持未设，跟随默认值。
    pub fn from_manifest(manifest: &SkinManifest) -> Self {
        Self {
            opacity: manifest.window.opacity,
            always_on_top: manifest.window.always_on_top,
            on_desktop: manifest.window.on_desktop,
            x: None,
            y: None,
            width: manifest.window.width,
            height: manifest.window.height,
            position_locked: false,
            resizable: None,
            zoom: None,
            click_through: false,
            // 边缘吸附：None = 跟随 manifest（皮肤可声明开启，如屿族六张）
            edge_snap: None,
            snap_gap: None,
            hotkey: String::new(),
            focus_exempt: false,
        }
    }
}

impl Default for SkinRuntimeConfig {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            // Mutually exclusive with on_desktop; the default placement is
            // on-desktop, so a fresh skin starts pinned, not topmost.
            always_on_top: false,
            on_desktop: true,
            x: None,
            y: None,
            width: 300,
            height: 200,
            position_locked: false,
            resizable: None,
            zoom: None,
            click_through: false,
            edge_snap: None,
            snap_gap: None,
            hotkey: String::new(),
            focus_exempt: false,
        }
    }
}

/// Global application config persisted to disk
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub version: u32,
    pub loaded_skins: Vec<String>,
    pub skin_settings: HashMap<String, SkinRuntimeConfig>,
    /// Launch on system startup
    #[serde(default)]
    pub autostart: bool,
    /// 允许命令行控制本机 Driftlet（`driftlet.exe load/install/...`）。
    /// **默认关**：开着等于给本机同用户进程开放写操作面（含 import-backup
    /// 整体覆盖状态），所以只读命令随时可用、写命令必须显式打开此开关。
    #[serde(default)]
    pub cli_control_enabled: bool,
    /// UI theme: "auto", "light", or "dark"
    #[serde(default = "default_theme")]
    pub theme: String,
    /// UI language: "zh-CN" or "en"
    #[serde(default = "default_language")]
    pub language: String,
    /// 皮肤分组（有序数组 = 显示顺序）。未在 skin_group_map 中出现的
    /// 皮肤归属内置虚拟组「未分组」（不落盘、恒在末尾）。
    #[serde(default)]
    pub skin_groups: Vec<SkinGroup>,
    /// 皮肤 id → 组 id 的归属表；指向已删除组的条目在保存时归一剔除
    #[serde(default)]
    pub skin_group_map: HashMap<String, String>,
    /// 布局方案（有序数组 = 显示顺序）：命名的「桌面布置」快照——
    /// 加载集 + 各皮肤几何（位置/尺寸）+ 显隐。皮肤行为配置
    ///（透明度/缩放/层级等）不属于布局，仍归 skin_settings 各皮肤自管。
    #[serde(default)]
    pub layouts: Vec<LayoutPreset>,
    /// Global hotkey that hides/shows all skin windows ("Ctrl+Alt+D"
    /// style; empty string = disabled).
    #[serde(default = "default_hotkey_toggle_skins")]
    pub hotkey_toggle_skins: String,
    /// Skin hot reload while developing (debug builds only — release builds
    /// never start the watcher).  Default off; skin authors enable it in the
    /// settings panel while developing.
    #[serde(default = "default_hot_reload")]
    pub hot_reload: bool,
    /// 启动时自动检测 GitHub 新版本（默认开）。设置页可关；更新弹窗里勾选
    /// 「不再提示更新」后取消也会关掉它。
    #[serde(default = "default_update_check")]
    pub update_check: bool,
    /// 允许提权运行（持久放行标记）：降级失败/降无可降（真 Administrator）
    /// 时用户在明示框选「继续」后写入——后续启动直接跳过降级不再提示
    ///（elevation.rs 的 should_demote 读它）。
    #[serde(default)]
    pub allow_elevated: bool,
    /// WebView2 地板提醒已弹过（一次性标记；此后由标题栏黄色徽标常驻
    /// 提示——webview2.rs 的 runtime_floor_notice / get_titlebar_warnings）。
    /// 必须是 AppConfig 字段而非游离键：config 保存按结构体重写整个文件，
    /// 游离键会在下一次保存时被冲掉（allow_elevated 同款教训）。
    #[serde(default)]
    pub webview2_floor_noticed: bool,
    /// 标题栏警告徽标总开关（默认开）：红 = 提权运行（在前），黄 =
    /// WebView2 运行时低于渲染地板（在后）。设置页「通用」可关。
    #[serde(default = "default_titlebar_warnings")]
    pub titlebar_warnings: bool,
    /// 隐藏皮肤时暂停渲染（默认开）：隐藏落地后 SetIsVisible(false)，页面按
    /// 后台标签页节流（rAF/动画停、定时器降频 1/s，隐藏 >5 分钟后 intensive
    /// throttling 降至 1/min——计时器类到点提醒在该窗口内最晚约晚 1 分钟）。
    /// 关闭则隐藏皮肤照常全速渲染（兼容依赖隐藏期精确计时的场景）。
    #[serde(default = "default_pause_rendering_when_hidden")]
    pub pause_rendering_when_hidden: bool,
    /// 实验：共享皮肤渲染进程（**默认开**，**完全退出应用重启后生效**）。
    /// 开启后所有窗口的 WebView2 参数追加 `--process-per-site`——同源皮肤
    ///（都走 http://skin.localhost）合并到一个 renderer，省掉每个 renderer
    /// 的进程固定开销（本机 7 皮肤实测：renderer 8→2、WebView 私有内存 −27%、
    /// 工作集 −40%）。代价：皮肤之间失去崩溃/卡死隔离（一张崩/卡会波及全部）
    /// ——由 ProcessFailed 自愈 + 频繁崩溃自动回退兜底（window/recovery.rs）。
    /// WebView2 官方把 browser flags 定位为开发/诊断用途、不保证长期支持
    ///（上游移除即静默退回每皮肤独立 renderer，fail-safe），故保留实验标注。
    /// 设置页「通用」（实验区）。显式存过 false 的老配置保持关闭（serde
    /// default 只兜缺键）。
    #[serde(default = "default_share_renderer_process")]
    pub share_renderer_process: bool,
    /// 一次性通知标记：共享档因渲染进程频繁崩溃被自动回退关闭时置位
    ///（recovery.rs 的预算耗尽分支），管理器下次就绪经
    /// take_renderer_fallback_notice 读取并清除后 toast 告知用户。
    /// 用户手动改开关（set_share_renderer_process）时一并清除——用户已接管。
    #[serde(default)]
    pub share_renderer_auto_disabled: bool,
    /// 内置族皮肤首装种子已落（安装包打包的 isles-* 已装进 skins 目录并归入
    /// 「默认皮肤」组）：一次性标记——用户删过的皮肤不复活、组被删过不重建。
    #[serde(default)]
    pub bundled_skins_seeded: bool,
    /// 专注模式动作偏好（"hide" | "freeze" | "unload"）：隐藏档秒回不回收内存；
    /// 冻结档画面定格、CPU 大降、皮肤仍在；卸载档回收内存但运行时状态丢失。
    /// 默认隐藏（老用户的热键习惯无感）。
    #[serde(default = "default_focus_mode_action")]
    pub focus_mode_action: String,
    /// 全屏时自动进入专注模式（默认关——升级用户不被打扰）。
    #[serde(default)]
    pub focus_mode_auto_fullscreen: bool,
    /// 专注模式态（config.json 持久化，崩溃安全）：模式激活期间应用退出/
    /// 崩溃后下次启动按快照动作恢复并清除（隐藏档无需恢复动作——隐藏不落盘
    /// loaded_skins，重启后照常全部加载显示）。启动 = 全新桌面，不带着模式复活。
    #[serde(default)]
    pub focus_mode: FocusModeState,
}

fn default_hot_reload() -> bool {
    false
}

fn default_update_check() -> bool {
    true
}

fn default_titlebar_warnings() -> bool {
    true
}

fn default_pause_rendering_when_hidden() -> bool {
    true
}

/// 共享皮肤渲染进程默认开（1.2.8 为默认关——自愈与自动回退落地后转默认开）。
fn default_share_renderer_process() -> bool {
    true
}

/// 专注模式默认动作档：隐藏（老用户的热键体验与旧版逐字节一致）。
fn default_focus_mode_action() -> String {
    "hide".to_string()
}

/// 专注模式态（config.json 持久化，崩溃安全）：active 标志 + 进入时生效的
/// 动作档 + 受影响皮肤快照。用户偏好档在 AppConfig.focus_mode_action；模式
/// 期间改档不影响本次模式的还原口径（退出按进入档还原）。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct FocusModeState {
    #[serde(default)]
    pub active: bool,
    #[serde(default = "default_focus_mode_action")]
    pub action: String,
    #[serde(default)]
    pub snapshot: Vec<String>,
}

/// Default toggle-visibility hotkey. Rarely taken by other apps; users can
/// rebind or clear it in the settings panel.
fn default_hotkey_toggle_skins() -> String {
    "Ctrl+Shift+Alt+D".to_string()
}

fn default_theme() -> String {
    "auto".to_string()
}

/// 皮肤分组。`collapsed` 持久化折叠态；组顺序 = AppConfig.skin_groups 数组序
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinGroup {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub collapsed: bool,
}

/// 布局方案（命名的桌面布置快照）：加载集 + 几何 + 显隐。
/// 数组序 = 面板/托盘菜单的显示顺序。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutPreset {
    pub id: String,
    pub name: String,
    /// 皮肤 id → 布置快照
    #[serde(default)]
    pub skins: HashMap<String, LayoutSkin>,
}

/// 布局里单个皮肤的布置快照：位置（None = 未记录位置，应用时居中/默认）、
/// 基础尺寸（100% 基准；应用时按当前有效 zoom 折算实际尺寸）与显隐。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutSkin {
    #[serde(default)]
    pub x: Option<i32>,
    #[serde(default)]
    pub y: Option<i32>,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
    #[serde(default = "default_layout_visible")]
    pub visible: bool,
}

fn default_layout_visible() -> bool {
    true
}

/// 首次启动的默认语言（随 OS UI 语言）。pub(crate)：elevation.rs 的
/// 提权降权失败提示框在 AppState 建立之前也要它兜底语言。
pub(crate) fn default_language() -> String {
    // First-run default follows the OS UI language: Chinese systems get
    // "zh-CN", everything else "en" — mirroring the NSIS installer's
    // automatic language selection (zh → SimpChinese, fallback English)
    // so the app starts in the same language the installer ran in.
    #[cfg(windows)]
    {
        use windows::Win32::Globalization::GetUserDefaultUILanguage;
        // LANGID primary language id = low 10 bits; LANG_CHINESE = 0x04
        let primary = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
        if primary == 0x04 { "zh-CN" } else { "en" }.to_string()
    }
    #[cfg(not(windows))]
    "en".to_string() // 非 Windows 无 UI 语言探测，按「everything else en」
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            version: 2,
            loaded_skins: Vec::new(),
            skin_settings: HashMap::new(),
            autostart: false,
            cli_control_enabled: false,
            theme: "auto".to_string(),
            language: default_language(),
            skin_groups: Vec::new(),
            skin_group_map: HashMap::new(),
            layouts: Vec::new(),
            hotkey_toggle_skins: default_hotkey_toggle_skins(),
            hot_reload: default_hot_reload(),
            update_check: default_update_check(),
            allow_elevated: false,
            webview2_floor_noticed: false,
            titlebar_warnings: default_titlebar_warnings(),
            pause_rendering_when_hidden: default_pause_rendering_when_hidden(),
            share_renderer_process: default_share_renderer_process(),
            share_renderer_auto_disabled: false,
            bundled_skins_seeded: false,
            focus_mode_action: default_focus_mode_action(),
            focus_mode_auto_fullscreen: false,
            focus_mode: FocusModeState::default(),
        }
    }
}
