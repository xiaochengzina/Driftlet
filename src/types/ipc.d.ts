// 前端可见 IPC 载荷的类型镜像。
//
// **唯一事实源是 Rust**：每个接口都标了对应结构体的文件与名字，改后端字段时必须同步
// 这里（serde 规则：Option<T> → T | null，Vec<T> → T[]，HashMap<String,T> →
// Record<string, T>，数值类型一律 number）。长期正解是用 ts-rs / specta 从 Rust 生成，
// 见 AGENTS「别把 .js 直接改名 .ts」条目里对项目化的说明。
//
// 这些声明放在全局（无 import/export），JS 侧可直接在 JSDoc 里按名字引用。

interface SkinInfo {
  id: string;
  name_zh: string;
  name_en: string | null;
  author: string | null;
  version: string | null;
  description_zh: string | null;
  description_en: string | null;
  loaded: boolean;
  /** 真实窗口可见性（IsWindowVisible），不是快捷键簿记 */
  hidden: boolean;
  /** 演示层定格中（运行时状态，不持久化） */
  frozen: boolean;
  preview: string | null;
}

// src-tauri/src/skin/types.rs::SkinRuntimeConfig
interface SkinRuntimeConfig {
  opacity: number;
  always_on_top: boolean;
  on_desktop: boolean;
  x: number | null;
  y: number | null;
  width: number;
  height: number;
  position_locked: boolean;
  resizable: boolean | null;
  zoom: number | null;
  click_through: boolean;
  edge_snap: boolean | null;
  snap_gap: number | null;
  hotkey: string;
  focus_exempt: boolean;
  hotkey_conflict?: string | null;
}

// src-tauri/src/skin/types.rs::SkinSettingDef（settings schema 的一项）
interface SkinSettingDef {
  key: string;
  type: string;
  label?: string;
  label_zh?: string;
  label_en?: string;
  description?: string;
  description_zh?: string;
  description_en?: string;
  group?: string;
  group_zh?: string;
  group_en?: string;
  default?: unknown;
  min?: number;
  max?: number;
  step?: number;
  filters?: string[];
  options?: SkinSettingOption[];
}

interface SkinSettingOption {
  value: string;
  label?: string;
  label_zh?: string;
  label_en?: string;
}

// src-tauri/src/skin/types.rs::SkinDetail
interface SkinDetail {
  id: string;
  name_zh: string;
  name_en: string | null;
  author: string | null;
  version: string | null;
  description_zh: string | null;
  description_en: string | null;
  directory: string;
  loaded: boolean;
  hidden: boolean;
  frozen: boolean;
  permissions: string[];
  config: SkinRuntimeConfig;
  settings_schema: SkinSettingDef[];
  settings_values: Record<string, unknown>;
  origin: string | null;
  origin_name: string | null;
  origin_update: string | null;
  preview?: string | null;
  group_id?: string | null;
}

// src-tauri/src/skin/types.rs::SkinGroup
interface SkinGroup {
  id: string;
  name: string;
  collapsed: boolean;
}

// src-tauri/src/skin/types.rs::LayoutSkin / LayoutPreset
interface LayoutSkin {
  x: number | null;
  y: number | null;
  width: number;
  height: number;
  visible: boolean;
  loaded?: boolean;
}

interface LayoutPreset {
  id: string;
  name: string;
  skins: Record<string, LayoutSkin>;
}

// src-tauri/src/commands.rs::FocusModeInfo
interface FocusModeInfo {
  active: boolean;
  /** 用户偏好档：只驱动动作选择器高亮 */
  action: string;
  /** 本次进入时生效档（未激活为空串） */
  entry_action: string;
  auto_fullscreen: boolean;
  exempt: string[];
  affected_count: number;
}

// src-tauri/src/commands.rs::GpuAdapterItem
interface GpuAdapterItem {
  name: string;
  luid: string;
  gpu_type: string;
  usage: number;
}

// src-tauri/src/commands.rs::PrinterItem
interface PrinterItem {
  name: string;
  driver: string;
  port: string;
  is_default: boolean;
  offline: boolean;
}

// src-tauri/src/skin/types.rs::AppConfig（前端读到的子集，缺字段即补）
interface AppConfigPayload {
  version: number;
  loaded_skins: string[];
  autostart: boolean;
  theme: string;
  language: string;
  skin_groups: SkinGroup[];
  layouts: LayoutPreset[];
  hotkey_toggle_skins: string;
  hot_reload: boolean;
  update_check: boolean;
  titlebar_warnings: boolean;
  pause_rendering_when_hidden: boolean;
  share_renderer_process: boolean;
  focus_mode_action: string;
  focus_mode_auto_fullscreen: boolean;
}

// src-tauri/src/commands.rs::LayoutApplyOutcome
interface LayoutApplyOutcome {
  applied: number;
  skipped: string[];
}
