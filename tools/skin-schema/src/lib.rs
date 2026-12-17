//! `skin-schema` —— 皮肤清单（`skin.json`）与打包契约的**唯一事实源**。
//!
//! 这里放的是宿主（`src-tauri`，安装/运行端）与 `tools/pack-skin`（创作者打包端）
//! 必须逐字一致的那一层：清单数据结构与安全上限、与平台无关的校验内核、打包排除
//! 清单、只读图片头探尺寸、版本段解析。两端各自依赖本 crate，「打包放行 ≠ 安装放行」
//! 这类漂移从此在类型层面不存在——旧解法是手工镜像加一支对拍脚本（历史依据见
//! AGENTS.md 约定 #2 与 docs/关键机制.md），现由共享 crate 取代。
//!
//! 边界：只有**无平台依赖**的东西进本 crate。带 i18n 的报错文案、WebView2/Win32 交互、
//! 注册表与安装路径都留在宿主侧——本 crate 只交出判定结果与数据结构。

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::Path;

// ─── skin.json 清单形状 ──────────────────────────────────────────────
/// Skin manifest — read from skin.json, never written back
///
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinManifest {
    /// 皮肤唯一 ID（小写字母/数字/中划线）。打包分发（.dskin）时必填，
    /// 决定安装文件夹名与用户数据的归属键；文件夹直装缺省时按文件夹名派生。
    #[serde(default)]
    pub id: Option<String>,
    /// 中文皮肤名：界面中文时优先显示；为空/缺省时回退 name_en。对称命名
    /// 一改前的旧字段名 `name` 经 serde alias 继续被接受——存量皮肤零迁移
    /// （两个名字同时写会解析报 duplicate field，创作者二选一）。
    /// 单语言英文皮肤可不写本字段、只填 name_en（选取规则见 display_name）
    #[serde(default, alias = "name")]
    pub name_zh: Option<String>,
    /// 英文皮肤名：界面英文时优先显示；界面中文且 name_zh 缺失/为空时回退
    /// 到它——单语言皮肤（只填一种语言）在两种界面语言下都显示创作者提供
    /// 的语言
    #[serde(default)]
    pub name_en: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
    /// 最低宿主版本要求（可选，形如 "1.0.5"）：宿主版本低于它时安装向导
    /// 提示「部分功能可能不可用」（不拦截安装）；皮肤运行期可经桥烘焙的
    /// __DESK_PP__.hostVersion 自行探测降级。
    #[serde(default)]
    pub min_host_version: Option<String>,
    /// 中文简介（旧字段名 `description` 经 alias 继续被接受，同 name_zh）
    #[serde(default, alias = "description")]
    pub description_zh: Option<String>,
    /// 英文简介（同 name_en 的选取规则）
    #[serde(default)]
    pub description_en: Option<String>,
    #[serde(default = "default_entry")]
    pub entry: String,
    #[serde(default)]
    pub window: WindowDefaults,
    /// 敏感能力声明（13 种："registry" / "shell" / "system" / "clipboard" /
    /// "mic" / "file_system" / "control" / "media" / "notify" / "print" /
    /// "sys_info" / "network" / "open_link"，对应 skin_api 的 PERM_* 常量）。皮肤调用对应的
    /// 后端命令前必须在此声明，否则后端拒绝并返回 PermissionDenied。
    /// 未知名一律忽略；皮肤自身目录内的文件读写（沙箱隔离）与自己 schema 的
    /// 设置读写等免权限基线不需要声明。
    #[serde(default)]
    pub permissions: Vec<String>,
    /// Declarative custom settings; the manager renders one control per entry
    #[serde(default)]
    pub settings: Vec<SkinSettingDef>,
}

impl SkinManifest {
    /// 显示名/简介选取：界面语言优先取对应语言字段，缺失（None 或空串）
    /// 回退另一语言——单语言皮肤（只填 name_zh 或只填 name_en）在中/英
    /// 界面下都显示创作者提供的那种语言；两个都填 = 双语皮肤随界面切换。
    /// 任何字段组合都是合法状态，无声明开关（前端 dom.js dispName/dispDesc
    /// 同款规则，两边勿漂移）。全缺归一为空串，调用方不用二次判空。
    pub fn display_name(&self, lang: &str) -> String {
        pick_skin_text(lang, self.name_zh.as_deref(), self.name_en.as_deref())
    }

    pub fn display_description(&self, lang: &str) -> Option<String> {
        let d = pick_skin_text(
            lang,
            self.description_zh.as_deref(),
            self.description_en.as_deref(),
        );
        // 简介是全空时不下发（前端按 falsy 决定渲染不渲染）
        if d.is_empty() {
            None
        } else {
            Some(d)
        }
    }
}

/// 皮肤文案选取器（display_name/display_description 共用的单向回退链）：
/// 英文界面 en 优先回退 zh；中文界面 zh 优先回退 en。
pub fn pick_skin_text(lang: &str, zh: Option<&str>, en: Option<&str>) -> String {
    let zh = zh.filter(|s| !s.is_empty());
    let en = en.filter(|s| !s.is_empty());
    let pick = if lang == "en" { en.or(zh) } else { zh.or(en) };
    pick.unwrap_or("").to_string()
}

/// One option of a "select" setting.  `label_zh` falls back to `value` in the UI
/// (旧字段名 `label` 经 alias 继续被接受，同 SkinManifest::name_zh).
#[derive(ts_rs::TS)]
#[ts(export, export_to = "../../src/js/types/gen/")]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinSettingOption {
    pub value: String,
    #[serde(default, alias = "label")]
    pub label_zh: Option<String>,
    /// 英文显示名：界面英文时优先显示；缺失/为空时回退 label_zh（单语言
    /// 皮肤只填一种语言即可，见 SkinManifest::display_name 的选取规则）
    #[serde(default)]
    pub label_en: Option<String>,
}

#[derive(ts_rs::TS)]
#[ts(export, export_to = "../../src/js/types/gen/")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkinSettingKind {
    /// 单选开关
    Boolean,
    /// 数字输入（min/max/step）
    Number,
    /// 数字步进器（−/＋ 按钮按 step 增减，min/max 可选夹取）
    Stepper,
    /// 短文本
    Text,
    /// 长文本（多行）
    LongText,
    /// 24 小时时间，值 "HH:MM" 或 "HH:MM:SS"
    Time,
    /// 日期，值 "YYYY-MM-DD"
    Date,
    /// 调色板（预设色块 + 取色器 + 透明度），值 "#rrggbb" 或 "#rrggbbaa"
    Palette,
    /// 下拉选择
    Select,
    /// 多选开关组，值 = options 子集数组
    MultiSelect,
    /// 互斥开关组，值 = options 之一
    Radio,
    /// 星期多选，值 = ["mon","wed",...]（固定周一至周日）
    Weekdays,
    /// 系统字体选择，值 = 字体族名字符串
    Font,
    /// 通用滑动条（min/max/step，缺省 0/100/1）
    Slider,
    /// 时间范围，值 {"start": "YYYY-MM-DD HH:MM:SS", "end": "..."}，空串 = 未设
    TimeRange,
    /// 任务列表，值 = 字符串数组（上限 500 条，不对用户暴露）
    TaskList,
    /// 待办任务列表，值 = [{"text": "...", "done": bool}]（上限同 TaskList）
    TodoList,
    /// 日期时间（单点），值 "YYYY-MM-DD HH:MM:SS"，空串 = 未设
    DateTime,
    /// 密码输入（掩码显示），值 = 字符串（≤256 字符，存储同 text）
    Password,
    /// 日期任务列表，值 = [{"time": "YYYY-MM-DD HH:MM:SS", "text": "..."}]
    DateTaskList,
    /// 文件选择器（管理器弹系统打开对话框），值 = 绝对路径字符串，空串 = 未选
    File,
    /// 文件夹选择器，值 = 绝对路径字符串，空串 = 未选
    Directory,
    /// GPU 适配器选择器（管理器运行时枚举本机 GPU 生成下拉项），
    /// 值 = 适配器 LUID 字符串（"0xHHHHHHHH_0xLLLLLLLL"），空串 = 首项（自动）
    #[serde(rename = "gpu_adapter")]
    // 显式 rename：lowercase 规则会生成 gpuadapter，保留下划线名
    GpuAdapter,
    /// 打印机选择器（管理器运行时枚举本机打印机生成下拉项），
    /// 值 = 打印机名（与 skin_print 的 `printer` 入参同形），空串 = 系统默认
    Printer,
}

/// A custom setting declared by the skin author in skin.json "settings".
#[derive(ts_rs::TS)]
#[ts(export, export_to = "../../src/js/types/gen/")]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkinSettingDef {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: SkinSettingKind,
    #[serde(default, alias = "label")]
    pub label_zh: Option<String>,
    /// 英文控件标题：界面英文时优先显示；缺失/为空时回退 label_zh（选取
    /// 规则同 SkinManifest::display_name）
    #[serde(default)]
    pub label_en: Option<String>,
    /// 控件下方的说明文字，展示在配置面板（旧字段名 `description` 经
    /// alias 继续被接受）
    #[serde(default, alias = "description")]
    pub description_zh: Option<String>,
    /// 英文说明文字（同 label_en 的选取规则）
    #[serde(default)]
    pub description_en: Option<String>,
    /// 分组名：同组控件在「皮肤设置」页归为一张卡片（旧字段名 `group`
    /// 经 alias 继续被接受）
    #[serde(default, alias = "group")]
    pub group_zh: Option<String>,
    /// 英文分组名（同 label_en 的选取规则）
    #[serde(default)]
    pub group_en: Option<String>,
    #[serde(default)]
    #[ts(type = "unknown")]
    pub default: Option<serde_json::Value>,
    /// Number / stepper settings only: inclusive bounds applied on save.
    #[serde(default)]
    pub min: Option<f64>,
    #[serde(default)]
    pub max: Option<f64>,
    /// Number / slider / stepper settings only: step between values (default 1).
    #[serde(default)]
    pub step: Option<f64>,
    /// Select / multiselect / radio / palette settings only.
    #[serde(default)]
    pub options: Vec<SkinSettingOption>,
    /// file 选择器专用：允许的扩展名列表（不含点，如 ["png","jpg"]）；
    /// 空数组 = 不过滤。directory 与其他控件忽略此字段
    #[serde(default)]
    pub filters: Vec<String>,
}

pub fn default_entry() -> String {
    "index.html".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct WindowDefaults {
    #[serde(default = "default_width")]
    pub width: u32,
    #[serde(default = "default_height")]
    pub height: u32,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default = "default_true")]
    pub transparent: bool,
    /// "always_on_top" and "on_desktop" are mutually exclusive and exactly
    /// one is always on.  The default placement is on-desktop.
    #[serde(default)]
    pub always_on_top: bool,
    #[serde(default = "default_true")]
    pub on_desktop: bool,
    #[serde(default)]
    pub resizable: bool,
    /// 缩放比例默认值（0.5–2.0）；实际窗口 = 基础尺寸 × zoom，内容同倍
    /// 缩放。「窗口」页可覆盖。默认必须回 1.0——落 0.0 会把窗口乘没。
    #[serde(default = "default_zoom")]
    pub zoom: f64,
    /// 网页皮肤（entry 为 http(s) URL）的自动刷新间隔（秒）；0/缺省 = 不自动
    /// 刷新。仅网页皮肤有意义（本地皮肤的内容刷新走右键/热重载）。
    #[serde(default)]
    pub refresh_seconds: Option<u32>,
    /// 边缘吸附默认值：拖动窗口靠近屏幕边缘或其他皮肤窗口边缘时自动对齐
    ///（屏幕边缘优先）。仅作用于交互式拖动。「窗口」页可覆盖。
    #[serde(default)]
    pub edge_snap: bool,
    /// 吸附间距默认值（逻辑像素）：吸附后与屏幕边缘/其他窗口之间保留的空隙。
    #[serde(default)]
    pub snap_gap: u32,
}

/// entry 是否是网页皮肤入口（http/https URL）：网页皮肤的窗口直接加载
/// 站点页面，不走 skin:// 协议与桥注入。
pub fn is_url_entry(entry: &str) -> bool {
    let e = entry.trim_start();
    e.starts_with("https://") || e.starts_with("http://")
}

/// 窗口尺寸/不透明度钳制的单一锚点（审查 G7：字面量曾散落 commands / factory / loader / protocol 多处——
/// 改阈值只许动这里）。
pub const MAX_DIMENSION: u32 = 10000;
pub const MIN_OPACITY: f64 = 0.1;

/// settings 声明条数上限（安装端与打包端同一道闸）：超量声明会卡管理器设置页
/// 渲染（2026-09 全库审查 B-7）。
pub const MAX_SETTINGS_COUNT: usize = 200;

/// 缩放比例上下限（「窗口」页滑块同范围）。与 MAX_DIMENSION/MIN_OPACITY
/// 同层收口（2026-09 审查：此前住 commands.rs，下层 loader.rs 反向引用
/// 顶层——依赖方向违反）。
pub const MIN_ZOOM: f64 = 0.5;
pub const MAX_ZOOM: f64 = 2.0;

/// 把缩放比例钳制到支持范围；NaN/无穷回落 1.0。
pub fn clamp_zoom(z: f64) -> f64 {
    if z.is_finite() {
        z.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

pub fn default_width() -> u32 {
    300
}
pub fn default_height() -> u32 {
    200
}
pub fn default_opacity() -> f64 {
    1.0
}
pub fn default_zoom() -> f64 {
    1.0
}
pub fn default_true() -> bool {
    true
}

// ─── 校验内核 ────────────────────────────────────────────────────────

/// skin.json 体积上限：手写/打包的清单都是小文件，超限即视为异常
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024; // 1 MB

/// entry 字段校验：纯文件名，不含路径分隔符、".." 与冒号
pub fn is_valid_entry_name(entry: &str) -> bool {
    !entry.is_empty()
        && !entry.contains("..")
        && !entry.contains('/')
        && !entry.contains('\\')
        && !entry.contains(':')
}

/// 皮肤 id 形状判定内核（**双侧唯一实现**）：安装端 `loader::validate_skin_id` 与打包端
/// CLI 共用，只有报错文案分层不同（安装端过 i18n，打包端自有措辞）。
/// 规则：非空、≤64、仅小写字母/数字/中划线、以字母或数字开头、非 Windows 保留设备名。
pub fn skin_id_shape_ok(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && !is_reserved_device_name(id)
}

pub fn is_reserved_device_name(id: &str) -> bool {
    let base = id.split('.').next().unwrap_or(id).to_ascii_lowercase();
    matches!(
        base.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

// ─── 包体安全上限与排除清单 ──────────────────────────────────────────
/// 安全上限：防恶意/损坏包耗尽磁盘（宿主安装端与打包端同用这一组常量）。
pub const MAX_PACKAGE_BYTES: u64 = 256 * 1024 * 1024; // 压缩包 256 MB
pub const MAX_TOTAL_BYTES: u64 = 1024 * 1024 * 1024; // 解压后合计 1 GB
pub const MAX_FILES: usize = 10000;

/// 创作者自带预览图的尺寸上限（像素）。解码内存 = 宽×高×4B 驻留管理器
/// 渲染进程（列表里每张可见预览各一份），112px 高的卡片用不到巨型原图。
/// 与 capture.rs 的截图降采样（640px）口径不同是刻意的：那边服务列表
/// 缩略，这里允许创作者保留更精细的原始预览。
pub const MAX_PREVIEW_DIMENSION: u32 = 1280;

/// loader.rs 认的预览文件名（三者只生效其一，查找顺序即此顺序）
pub const PREVIEW_FILE_NAMES: [&str; 3] = ["preview.png", "preview.jpg", "preview.jpeg"];

// settings.json* 是用户的设置值数据（运行时生成），不打进分发包；
// *.dskin 是旧打包产物防滚进新包。比较大小写不敏感（全小写常量）
pub const SKIP_FILES: [&str; 6] = [
    ".ds_store",
    "thumbs.db",
    "desktop.ini",
    "settings.json",
    "settings.json.bak",
    "settings.json.tmp",
];
// 版本控制与依赖目录不属于皮肤资源
pub const SKIP_DIRS: [&str; 3] = [".git", ".svn", "node_modules"];

/// 打包排除判定（**双侧唯一实现**）：`*.dskin` 是旧打包产物，防滚进新包；
/// 比较按调用方传入的小写文件名。
pub fn is_excluded_package_file(lower_name: &str) -> bool {
    SKIP_FILES.contains(&lower_name) || lower_name.ends_with(".dskin")
}

// ─── 只读图片头探尺寸 ────────────────────────────────────────────────
/// 只读图片头取尺寸（PNG 看 IHDR，JPEG 扫 SOF 段），不解码像素。
/// 安装端校验自带预览、打包端提示超限都调它——两侧同一实现。
pub fn image_dimensions(path: &Path) -> Option<(u32, u32)> {
    // 前 512KB 探测窗：PNG 的 IHDR 恒在前 24 字节；JPEG 的 SOF 在帧头
    // 段链里，EXIF 再大 512KB 也兜得住。截断读防单文件 probing 放大
    // （此时解压总量上限还没兜住「单个巨型预览」的情形）
    const PROBE_BYTES: u64 = 512 * 1024;
    let mut head = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(PROBE_BYTES)
        .read_to_end(&mut head)
        .ok()?;
    png_dimensions(&head).or_else(|| jpeg_dimensions(&head))
}

pub fn png_dimensions(head: &[u8]) -> Option<(u32, u32)> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if head.len() < 24 || head[..8] != SIG {
        return None;
    }
    // IHDR 恒为首个 chunk：长度(4) + 类型(4) + 宽(4) + 高(4)
    if &head[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes(head[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(head[20..24].try_into().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

pub fn jpeg_dimensions(head: &[u8]) -> Option<(u32, u32)> {
    if head.len() < 4 || head[0] != 0xff || head[1] != 0xd8 {
        return None;
    }
    let mut i = 2;
    while i + 9 < head.len() {
        if head[i] != 0xff {
            i += 1;
            continue;
        }
        let marker = head[i + 1];
        i += 2;
        // 无长度段的独立标记：SOI/EOI/RSTn/TEM，跳过一个字节继续找
        if marker == 0xd8 || marker == 0xd9 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        // SOS 之后才是扫描数据，SOF 必然在其前——走到这说明头被截断或损坏
        if marker == 0xda {
            return None;
        }
        if i + 2 > head.len() {
            return None;
        }
        let seg_len = u16::from_be_bytes([head[i], head[i + 1]]) as usize;
        if seg_len < 2 {
            return None;
        }
        // SOF0–SOF15（C0–CF）的载荷是帧头；C4(DHT)/C8(JPG)/CC(DAC) 同名异义
        if (0xc0..=0xcf).contains(&marker) && marker != 0xc4 && marker != 0xc8 && marker != 0xcc {
            if i + 7 > head.len() {
                return None;
            }
            // 段布局：长度(2) + 精度(1) + 高(2) + 宽(2) + 分量数(1)…
            let h = u16::from_be_bytes([head[i + 3], head[i + 4]]) as u32;
            let w = u16::from_be_bytes([head[i + 5], head[i + 6]]) as u32;
            return (w > 0 && h > 0).then_some((w, h));
        }
        i += seg_len;
    }
    None
}

// ─── 版本段解析 ──────────────────────────────────────────────────────
pub fn parse_version(s: &str) -> Vec<u64> {
    s.trim()
        .trim_start_matches(['v', 'V'])
        .split('.')
        .map(|part| {
            part.chars()
                .take_while(|c| c.is_ascii_digit())
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
        .collect()
}
