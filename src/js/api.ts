/**
 * api.ts — Tauri IPC wrapper
 * Uses @tauri-apps/api v2 for all communication with the Rust backend.
 */
import { invoke } from '@tauri-apps/api/core';

const API = {
  // Skin discovery
  listSkins(): Promise<SkinInfo[]> {
    return invoke<SkinInfo[]>('list_skins');
  },

  getSkinDetail(skinId: string): Promise<SkinDetail> {
    return invoke<SkinDetail>('get_skin_detail', { skinId });
  },

  // Skin lifecycle
  loadSkin(skinId: string): Promise<void> {
    return invoke<void>('load_skin', { skinId });
  },

  unloadSkin(skinId: string): Promise<void> {
    return invoke<void>('unload_skin', { skinId });
  },

  reloadSkin(skinId: string): Promise<void> {
    return invoke<void>('reload_skin', { skinId });
  },

  // 组批量加载/卸载：单命令整批并发（窗口同批亮相/淡出），返回 { ok, failed }
  loadSkins(skinIds: string[]): Promise<BatchOutcome> {
    return invoke<BatchOutcome>('load_skins', { skinIds });
  },

  unloadSkins(skinIds: string[]): Promise<BatchOutcome> {
    return invoke<BatchOutcome>('unload_skins', { skinIds });
  },

  // Configuration
  setOpacity(skinId: string, opacity: number): Promise<void> {
    return invoke<void>('set_skin_opacity', { skinId, opacity });
  },

  setPlacement(skinId: string, placement: string): Promise<void> {
    return invoke<void>('set_skin_placement', { skinId, placement });
  },

  setClickThrough(skinId: string, on: boolean): Promise<void> {
    return invoke<void>('set_skin_click_through', { skinId, on });
  },

  setPositionLocked(skinId: string, locked: boolean): Promise<void> {
    return invoke<void>('set_skin_position_locked', { skinId, locked });
  },

  setResizable(skinId: string, resizable: boolean): Promise<void> {
    return invoke<void>('set_skin_resizable', { skinId, resizable });
  },

  // 缩放比例：整体缩放窗口与内容（0.5–2.0）
  setZoom(skinId: string, zoom: number): Promise<void> {
    return invoke<void>('set_skin_zoom', { skinId, zoom });
  },

  // 边缘吸附开关：拖动靠近屏幕/其他皮肤窗口边缘时自动对齐
  setEdgeSnap(skinId: string, on: boolean): Promise<void> {
    return invoke<void>('set_skin_edge_snap', { skinId, on });
  },

  // 吸附间距（逻辑像素）
  setSnapGap(skinId: string, gap: number): Promise<void> {
    return invoke<void>('set_skin_snap_gap', { skinId, gap });
  },

  setPosition(skinId: string, x: number, y: number): Promise<void> {
    return invoke<void>('set_skin_position', { skinId, x, y });
  },

  // 复位到屏幕内：完全出屏才移动，返回是否发生了移动（布尔）
  bringOnscreen(skinId: string): Promise<boolean> {
    return invoke<boolean>('bring_skin_onscreen', { skinId });
  },

  setSize(skinId: string, width: number, height: number): Promise<void> {
    return invoke<void>('set_skin_size', { skinId, width, height });
  },

  setSkinCustomSetting(skinId: string, key: string, value: unknown): Promise<void> {
    return invoke<void>('set_skin_custom_setting', { skinId, key, value });
  },

  // 皮肤设置页 file/directory 控件：管理器弹系统选择器；mode = 'file' | 'directory'，
  // filters 为扩展名列表（不含点，仅 file 用）；取消返回 null
  pickPath(mode: string, filters?: string[] | null): Promise<string | null> {
    return invoke<string | null>('pick_path', { mode, filters: filters && filters.length ? filters : null });
  },

  // 重置皮肤全部持久化数据（窗口配置 + 自定义设置），恢复 skin.json 默认值
  resetSkinConfig(skinId: string): Promise<void> {
    return invoke<void>('reset_skin_config', { skinId });
  },

  // 皮肤包安装（.dskin）
  pickSkinPackage(): Promise<string | null> {
    return invoke<string | null>('pick_skin_package');
  },

  /** 打包导出字段覆盖（后端 package::PackageOverrides，camelCase）：只影响写进
   *  .dskin 的那份 skin.json，磁盘上的皮肤不动；空串 = 删除该字段；id 不在其列 */
  packageSkin(
    skinId: string,
    overrides?: {
      nameZh?: string;
      nameEn?: string;
      author?: string;
      version?: string;
      descriptionZh?: string;
      descriptionEn?: string;
    },
  ): Promise<string | null> {
    return invoke<string | null>('package_skin', { skinId, overrides });
  },

  inspectSkinPackage(packagePath: string): Promise<PackageInfo> {
    return invoke<PackageInfo>('inspect_skin_package', { packagePath });
  },

  installSkinPackage(packagePath: string): Promise<SkinInfo> {
    return invoke<SkinInfo>('install_skin_package', { packagePath });
  },

  // 双击 .dskin 冷启动时后端暂存的待安装包路径（消费型，只取到一次）
  // 待安装包 / 待打开皮肤配置 / 启动自动更新检测闸门（管理器销毁重建期间的
  // 事件暂存与每进程一次约定，详见后端同名命令）
  takePendingPackageInstall(): Promise<string | null> {
    return invoke<string | null>('take_pending_package_install');
  },

  takePendingOpenConfig(): Promise<string | null> {
    return invoke<string | null>('take_pending_open_config');
  },

  takeUpdateAutoChecked(): Promise<boolean> {
    return invoke<boolean>('take_update_auto_checked');
  },

  // 专注模式（面板读态 / 切换 / 白名单 / 动作档 / 全屏自动）
  getFocusModeState(): Promise<FocusModeInfo> {
    return invoke<FocusModeInfo>('get_focus_mode_state');
  },

  toggleFocusMode(): Promise<boolean> {
    return invoke<boolean>('toggle_focus_mode');
  },

  setFocusExempt(skinId: string, on: boolean): Promise<void> {
    return invoke<void>('set_focus_exempt', { skinId, on });
  },

  setFocusModeAction(action: string): Promise<void> {
    return invoke<void>('set_focus_mode_action', { action });
  },

  setFocusModeAutoFullscreen(on: boolean): Promise<void> {
    return invoke<void>('set_focus_mode_auto_fullscreen', { on });
  },

  removeSkin(skinId: string): Promise<void> {
    return invoke<void>('remove_skin', { skinId });
  },

  // Preview
  capturePreview(skinId: string): Promise<void> {
    return invoke<void>('capture_skin_preview', { skinId });
  },

  /** 皮肤预览图 URL（<img> 用）：assetProtocol 已删，改走 skin:// 协议直出
   * （处理器自带 settings.json 拦截与 canonicalize 防护）。
   *  preview 路径形如 <skins_dir>/<皮肤文件夹>/preview.<ext>，协议按皮肤
   *  文件夹下的相对路径取文件，故取路径末两段拼 URL。
   *  自定义协议在 WebView2/wry 下以 http://<scheme>.localhost 形式代理
   *  （skin:// 在子资源加载里不可解析），故固定 http 形态：应用只出 Windows 包，
   *  这里刻意不留按平台分支的回退臂（AGENTS：非 Windows 回退层已整层拆除）。 */
  assetUrl(filePath: string): string {
    const segments = String(filePath).split(/[\\/]/).filter(Boolean);
    return `http://skin.localhost/${segments.slice(-2).join('/')}`;
  },

  // App config
  getAppConfig(): Promise<AppConfig> {
    return invoke<AppConfig>('get_app_config');
  },

  // Settings
  setAutostart(on: boolean): Promise<void> {
    return invoke<void>('set_autostart', { on });
  },

  getAutostart(): Promise<boolean> {
    return invoke<boolean>('get_autostart');
  },

  setTheme(theme: string): Promise<void> {
    return invoke<void>('set_theme', { theme });
  },

  setLanguage(language: string): Promise<void> {
    return invoke<void>('set_language', { language });
  },

  // 管理器显隐单个皮肤（编辑器「隐藏/显示皮肤」与组批量操作共用）：
  // visible=false 隐藏窗口，true 显示（后端只显示不抢焦点）
  setSkinVisibility(skinId: string, visible: boolean): Promise<void> {
    return invoke<void>('set_skin_visibility', { skinId, visible });
  },

  // 皮肤分组整体写：前端持有完整状态，组操作后整体回写
  //（groups = [{id,name,collapsed}] 有序数组；map = {皮肤id: 组id}）
  setSkinGroups(groups: SkinGroup[], map: Record<string, string>): Promise<void> {
    return invoke<void>('set_skin_groups', { groups, map });
  },

  // 布局方案：捕获当前桌面为命名方案（overwriteId 给定时覆盖既有方案）
  captureLayout(name: string, overwriteId?: string | null): Promise<LayoutPreset> {
    return invoke<LayoutPreset>('capture_layout', { name, overwriteId: overwriteId ?? null });
  },

  // 应用布局方案，返回 {applied: number, skipped: string[]}
  applyLayout(layoutId: string): Promise<LayoutApplyOutcome> {
    return invoke<LayoutApplyOutcome>('apply_layout', { layoutId });
  },

  // 布局方案整体写（重命名/删除/排序统一入口）
  setLayouts(layouts: LayoutPreset[]): Promise<void> {
    return invoke<void>('set_layouts', { layouts });
  },

  // 皮肤多开：克隆为新 id + 新名称的独立皮肤，返回新皮肤 SkinInfo
  duplicateSkin(skinId: string): Promise<SkinInfo> {
    return invoke<SkinInfo>('duplicate_skin', { skinId });
  },

  // 从源同步副本：用源文件夹重放副本（设置值与窗口配置保留），返回源当前版本号
  syncSkinCopy(skinId: string): Promise<string> {
    return invoke<string>('sync_skin_copy', { skinId });
  },

  // 全局快捷键（空串 = 禁用）
  setHotkey(hotkey: string): Promise<void> {
    return invoke<void>('set_hotkey', { hotkey });
  },

  // 皮肤专属显隐热键（空串 = 清除）：切换该皮肤窗口显隐
  setSkinHotkey(skinId: string, hotkey: string): Promise<void> {
    return invoke<void>('set_skin_hotkey', { skinId, hotkey });
  },

  // 启动时快捷键注册失败的组合（消费型，只取到一次）
  takeHotkeyError(): Promise<string | null> {
    return invoke<string | null>('take_hotkey_error');
  },

  // 布局备份：导出 config/ + skins/ 为 zip（返回保存路径，取消为 null）；
  // 导入分两段——inspectBackup 选包并返回包内皮肤清单与权限声明（取消为
  // null），importConfig(path) 在审查确认后执行导入
  exportConfig(): Promise<string | null> {
    return invoke<string | null>('export_config');
  },

  inspectBackup(): Promise<BackupInspection | null> {
    return invoke<BackupInspection | null>('inspect_backup');
  },

  // skinIds 为空数组/null = 全量替换式导入；非空 = 选择性合并导入
  //（只导入勾选的 skin id）。返回 {imported: string[], skipped: string[]}
  importConfig(path: string, skinIds?: string[] | null): Promise<ImportOutcome> {
    return invoke<ImportOutcome>('import_config', { path, skinIds: skinIds && skinIds.length ? skinIds : null });
  },

  // 皮肤热重载开关（仅开发构建生效）
  setHotReload(on: boolean): Promise<void> {
    return invoke<void>('set_hot_reload', { on });
  },

  // 更新检测：查 GitHub 最新 release（网络失败 reject，调用方静默处理）；
  // 开关持久化；「前往下载」打开后端固定的最新 release 页
  checkUpdate(): Promise<UpdateCheckResult> {
    return invoke<UpdateCheckResult>('check_update');
  },

  setUpdateCheck(on: boolean): Promise<void> {
    return invoke<void>('set_update_check', { on });
  },

  // 标题栏警告徽标：检测态查询（{running_elevated, webview2_below_floor}，
  // 静态事实建窗查一次）/ 显示开关持久化
  getTitlebarWarnings(): Promise<TitlebarWarnings> {
    return invoke<TitlebarWarnings>('get_titlebar_warnings');
  },

  setTitlebarWarnings(on: boolean): Promise<void> {
    return invoke<void>('set_titlebar_warnings', { on });
  },
  setPauseRenderingWhenHidden(on: boolean): Promise<void> {
    return invoke<void>('set_pause_rendering_when_hidden', { on });
  },
  cliUndoAction(id: number): Promise<string> {
    return invoke<string>('cli_undo_action', { id });
  },

  setCliControl(on: boolean): Promise<void> {
    return invoke<void>('set_cli_control', { on });
  },

  setShareRendererProcess(on: boolean): Promise<void> {
    return invoke<void>('set_share_renderer_process', { on });
  },
  takeRendererFallbackNotice(): Promise<boolean> {
    return invoke<boolean>('take_renderer_fallback_notice');
  },
  setSkinFrozen(skinId: string, on: boolean): Promise<void> {
    return invoke<void>('set_skin_frozen', { skinId, on });
  },

  openReleasePage(): Promise<void> {
    return invoke<void>('open_release_page');
  },

  // 打开公开仓库主页（关于页；URL 后端固定）
  openRepoPage(): Promise<void> {
    return invoke<void>('open_repo_page');
  },

  // 最终用户协议全文（关于页「查看」；与安装器许可页同一份文件）
  getUserAgreement(): Promise<string> {
    return invoke<string>('get_user_agreement');
  },

  // 自动下载新版安装包（多源竞速 + 分段并行提速；sha256 = check_update
  // 带回的官方哈希，有它镜像源才参与、落盘哈希不符即废；完成才 resolve
  // 出路径——网络失败 reject，前端降级为「前往下载」）
  downloadUpdate(url: string, version: string, sha256?: string | null): Promise<string> {
    return invoke<string>('download_update', { url, version, sha256 });
  },

  // 立即安装：启动已下载的安装包并整站退出
  installUpdate(): Promise<void> {
    return invoke<void>('install_update');
  },

  // 打开日志窗口（已开着则提到前台；窗口由后端创建，label "log"）
  openLogWindow(): Promise<void> {
    return invoke<void>('open_log_window');
  },

  // Utility
  openSkinsFolder(): Promise<void> {
    return invoke<void>('open_skins_folder');
  },

  listSystemFonts(): Promise<string[]> {
    return invoke<string[]>('list_system_fonts');
  },

  listGpuAdapters(): Promise<GpuAdapterItem[]> {
    return invoke<GpuAdapterItem[]>('list_gpu_adapters');
  },

  listPrinters(): Promise<PrinterItem[]> {
    return invoke<PrinterItem[]>('list_printers');
  },

  openSkinFolder(skinId: string): Promise<void> {
    return invoke<void>('open_skin_folder', { skinId });
  },
};

export default API;
