// 前端可见 IPC 载荷类型的**别名层**。
//
// 字段定义不在这里：`src/js/types/gen/*.ts` 由 ts-rs 从 Rust 结构体生成
// （`cargo test` 触发导出，见 src-tauri/src/skin/types.rs 与 commands.rs 的
// `#[cfg_attr(test, derive(ts_rs::TS))]`）。本文件只做「全局名 → 生成类型」的
// 一行映射，让模块里（含 JSDoc 注释）能直接写 `SkinInfo` 而不必带长 import 路径。
//
// 新增一个要暴露给前端的结构体 = 在 Rust 侧加派生 + 在这里加一行别名；
// 改字段则完全不用动前端——CI 会在生成物与入库文件不一致时失败。

export {};

declare global {
  type SkinInfo = import("../js/types/gen/SkinInfo").SkinInfo;
  type SkinDetail = import("../js/types/gen/SkinDetail").SkinDetail;
  type SkinRuntimeConfig = import("../js/types/gen/SkinRuntimeConfig").SkinRuntimeConfig;
  type SkinSettingDef = import("../js/types/gen/SkinSettingDef").SkinSettingDef;
  type SkinSettingOption = import("../js/types/gen/SkinSettingOption").SkinSettingOption;
  type SkinSettingKind = import("../js/types/gen/SkinSettingKind").SkinSettingKind;
  type SkinGroup = import("../js/types/gen/SkinGroup").SkinGroup;
  type LayoutSkin = import("../js/types/gen/LayoutSkin").LayoutSkin;
  type LayoutPreset = import("../js/types/gen/LayoutPreset").LayoutPreset;
  type LayoutApplyOutcome = import("../js/types/gen/LayoutApplyOutcome").LayoutApplyOutcome;
  type FocusModeInfo = import("../js/types/gen/FocusModeInfo").FocusModeInfo;
  type FocusModeState = import("../js/types/gen/FocusModeState").FocusModeState;
  type GpuAdapterItem = import("../js/types/gen/GpuAdapterItem").GpuAdapterItem;
  type PrinterItem = import("../js/types/gen/PrinterItem").PrinterItem;
  type AppConfig = import("../js/types/gen/AppConfig").AppConfig;
  type BatchOutcome = import("../js/types/gen/BatchOutcome").BatchOutcome;
  type ImportOutcome = import("../js/types/gen/ImportOutcome").ImportOutcome;
  type TitlebarWarnings = import("../js/types/gen/TitlebarWarnings").TitlebarWarnings;
  type PackageInfo = import("../js/types/gen/PackageInfo").PackageInfo;
  type BackupInspection = import("../js/types/gen/BackupInspection").BackupInspection;
  type BackupSkinInfo = import("../js/types/gen/BackupSkinInfo").BackupSkinInfo;
  type UpdateCheckResult = import("../js/types/gen/UpdateCheckResult").UpdateCheckResult;
  type LogEntry = import("../js/types/gen/LogEntry").LogEntry;
  type LogLevel = import("../js/types/gen/LogLevel").LogLevel;
}
