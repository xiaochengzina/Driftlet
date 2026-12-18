import { $, $button, $input } from './dom';
/**
 * app.ts — 主入口
 */
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getVersion } from '@tauri-apps/api/app';
import { listen } from '@tauri-apps/api/event';
import API from './api';
import showToast from './toast';
import SkinList from './skin-list';
import SkinEditor from './skin-editor';
import InstallWizard from './install-wizard';
import LayoutPanel from './layouts';
import AboutPanel from './about';
import FocusPanel from './focus';
import Settings, { initTheme, refreshOpenSettings, applyTheme } from './settings';
import { initUpdateCheck } from './update-check';
import { t, initI18n } from './i18n';
import type { ToastType } from './toast';

window.__app = null;

// WebView2 在窗口隐藏时不发 mouseleave，重显后按「最后已知光标位置」
// 重算 :hover——那个位置还停在刚点过的按钮上，按钮残留移入样式；合成
// 事件清不掉（非可信输入），只有真实 pointermove 能让它拿到真实光标
// 位置。改为：隐藏前摘除 body.hover-ok 禁用悬停样式（CSS 门控），
// 重显后等第一次真实 pointermove 再恢复；按钮同时 blur 掉键盘焦点，
// 避免重显后残留 :focus-visible 描边。
function setHoverEnabled(on: boolean): void {
  document.body.classList.toggle('hover-ok', on);
}

/**
 * 专注模式变更事件载荷（后端 focus.rs 用 json! 现拼，非 Serialize 结构体，
 * ts-rs 生成不到）：action 三档、trigger 为 fullscreen / manual / 空串（退出时）。
 */
type FocusChanged = {
  active: boolean;
  action: 'hide' | 'freeze' | 'unload';
  trigger: string;
  affected: number;
  restored: number;
  skipped: number;
};

/**
 * 命令行写操作的通知载荷（后端 cli_server.rs 用 json! 现拼，非 Serialize
 * 结构体，ts-rs 生成不到）：undoId 为 null 表示该操作没有可靠逆操作，不给撤销。
 */
type CliAction = {
  op: string;
  target: string;
  undoId: number | null;
};

class App {
  skinList: SkinList | null = null;
  skinEditor: SkinEditor | null = null;
  /** reload 连发事件的 80ms 合并计时器（按皮肤 id 分键，见 onLoadStateChange） */
  _loadStateTimers = new Map<string, number>();
  /** 侧栏搜索行展开态（收起是默认态；有查询词时强制展开，见 bindSearch） */
  searchOpen = false;
  /** 拖放安装队列：多包逐个进安装引导（引导页关闭后继续下一个） */
  _installQueue: string[] = [];
  wizard: InstallWizard | null = null;
  layoutPanel: LayoutPanel | null = null;
  about: AboutPanel | null = null;
  focusPanel: FocusPanel | null = null;
  appVersion: string | null = null;
  _openSearch: (() => void) | null = null;

  constructor() {
    window.__app = this;
    void this.init();
  }

  async init(): Promise<void> {
    // 先确定界面语言，再做首次渲染
    await initI18n();
    this.renderShell();
    this.bindGlobalGuards();
    this.bindWindowControls();
    this.skinList = new SkinList(
      document.getElementById('skin-list-container'),
      {
        onSelect: (skinId) => this.onSkinSelect(skinId),
      }
    );
    // 分组数据随启动取到的 config 下发（之后由 SkinList 自持，
    // 组操作整体回写 config——单窗口写者，无需重复拉取）
    const appConfig = await API.getAppConfig().catch(() => null);
    this.skinList.setGroups(appConfig?.skin_groups, appConfig?.skin_group_map);
    this.skinEditor = new SkinEditor(document.getElementById('main-panel'));
    this.wizard = new InstallWizard({
      onClose: (result) => this.onWizardClose(result),
    });
    // 布局方案面板：应用成功后刷新列表（加载/卸载/显隐已变，列表与徽标
    // 需对齐真实状态；编辑器若开着也重灌）
    this.layoutPanel = new LayoutPanel({
      onApplied: async () => {
        await this.skinList.refresh();
        if (this.skinEditor.skinId) {
          await this.skinEditor.load(this.skinEditor.skinId);
        }
      },
    });
    this.about = new AboutPanel();
    this.focusPanel = new FocusPanel();
    this.bindToolbar();
    this.bindSearch();
    this.bindBackendEvents();
    this._paintVersion();
    this._paintTitlebarWarnings();
    // 设置页开关切换 → 即时重绘徽标（同窗口事件，不经后端往返）
    window.addEventListener('driftlet:titlebar-warnings-changed', () => this._paintTitlebarWarnings());
    await initTheme();
    await this.skinList.refresh();

    // 专注模式信标初态（模式激活时常亮）
    API.getFocusModeState().then(s => this.updateFocusBeacon(s.active)).catch(() => {});

    // 双击 .dskin 冷启动：后端暂存的待安装包，取出来进入安装引导
    try {
      const pending = await API.takePendingPackageInstall();
      if (pending) this.wizard.open(pending);
    } catch (err) {
      console.error('takePendingPackageInstall failed:', err);
    }

    // 管理器销毁重建期间点过皮肤右键「打开皮肤配置」：事件已在页面就绪前
    // 丢失，后端暂存的待选皮肤在这里幂等拉取（与待安装包同一约定）
    try {
      const pendingSkin = await API.takePendingOpenConfig();
      if (pendingSkin) this.skinList.select(pendingSkin);
    } catch (err) {
      console.error('takePendingOpenConfig failed:', err);
    }

    // 启动时全局快捷键被其他程序占用：只记日志用户无感知，取出后 toast 提醒
    try {
      const badHotkey = await API.takeHotkeyError();
      if (badHotkey) showToast(t('app.hotkeyFailed', { hotkey: badHotkey }), 'error');
    } catch (err) {
      console.error('takeHotkeyError failed:', err);
    }

    // 共享渲染进程实验档因频繁崩溃被自动回退关闭：一次性拉取（取走即清
    // 标记），命中即 toast 告知——开关状态以设置页为准，这里负责解释
    try {
      if (await API.takeRendererFallbackNotice()) {
        showToast(t('app.rendererFallback'), 'error');
      }
    } catch (err) {
      console.error('takeRendererFallbackNotice failed:', err);
    }

    // 启动更新检测（默认开；内部自行处理失败与弹窗，不阻塞首屏）
    initUpdateCheck();

    // 主题切换钮图标随 data-theme 实态自动同步（设置页三态钮、系统
    // 主题变化（auto 模式）、本钮点击，任何来源的属性变化都命中）
    new MutationObserver(() => this.updateThemeToggleIcon())
      .observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] });
  }

  /** 按当前生效主题填充主题切换钮的图标与标题（亮显月亮→深、暗显太阳→浅）。
      只换 .nav-ico 内的图标——按钮上还有静态文字标签，不能动 innerHTML */
  updateThemeToggleIcon(): void {
    const ico = $('#btn-theme-toggle .nav-ico');
    if (!ico) return;
    const dark = document.documentElement.dataset.theme === 'dark';
    // 官方 Feather moon / sun（全量官方化后的图标纪律）
    ico.innerHTML = dark
      ? '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="5"/><line x1="12" y1="1" x2="12" y2="3"/><line x1="12" y1="21" x2="12" y2="23"/><line x1="4.22" y1="4.22" x2="5.64" y2="5.64"/><line x1="18.36" y1="18.36" x2="19.78" y2="19.78"/><line x1="1" y1="12" x2="3" y2="12"/><line x1="21" y1="12" x2="23" y2="12"/><line x1="4.22" y1="19.78" x2="5.64" y2="18.36"/><line x1="18.36" y1="5.64" x2="19.78" y2="4.22"/></svg>'
      : '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79z"/></svg>';
    const btn = document.getElementById('btn-theme-toggle');
    if (btn) btn.title = t(dark ? 'app.themeToLight' : 'app.themeToDark');
  }

  // Backend-originated events: the skin right-click menu and the tray can
  // change load state or ask us to open a skin's config page while this
  // window is open, so keep the list and the editor in sync.
  bindBackendEvents(): void {
    listen<string>('open-skin-config', async (event) => {
      // 先消费后端暂存（旧暂存不随事件自动作废——不清掉的话管理器下次
      // 销毁重建 init 会拉到它再跳一次「幽灵配置页」，2026-09 全库审查 A-4）；
      // 事件载荷更新鲜，一律以事件为准
      await API.takePendingOpenConfig().catch(() => null);
      this.skinList.select(event.payload);
    });
    // 双击 .dskin 热启动（第二实例转发）：进入安装引导。同样先消费暂存
    //（热双击时暂存与事件并存——不取走则下次重建 init 拉到同一暂存再弹
    // 一次「幽灵向导」，2026-09 全库审查 A-1）
    listen<string>('open-skin-package', async (event) => {
      const pending = await API.takePendingPackageInstall().catch(() => null);
      this.wizard.open(pending || event.payload);
    });
    listen<string>('skin-loaded', async (event) => {
      await this.skinList.refresh();
      await this.onLoadStateChange(event.payload);
    });
    listen<string>('skin-unloaded', async (event) => {
      await this.skinList.refresh();
      await this.onLoadStateChange(event.payload);
    });
    // 命令行写操作的通知：让用户在桌面上被改动时看得见，并提供撤销。
    // 撤销只在后端记了逆操作时给按钮（load/unload 有；install/remove 等没有）。
    listen<CliAction>('cli-action', (event) => {
      const d = event.payload;
      if (!d || !d.op) return;
      const desc = t('app.cliAction', { op: d.op, target: d.target });
      if (d.undoId) {
        showToast(desc, 'info', {
          action: {
            label: t('app.cliUndo'),
            onClick: async () => {
              try {
                const msg = await API.cliUndoAction(d.undoId);
                showToast(msg, 'success');
              } catch (err) {
                showToast(t('common.setFailed') + String(err), 'error');
              }
            },
          },
        });
      } else {
        showToast(desc, 'info');
      }
    });

    // 皮肤可见性变化（全局热键 / 托盘勾选 / Alt+F4 降级隐藏，后端
    // sync_tray_toggle_item 漏斗发出）：刷新列表与配置页徽标——
    // hidden 状态以后端真实窗口可见性为准，不靠前端热键簿记
    listen('skins-visibility-changed', async () => {
      await this.skinList.refresh();
      if (this.skinEditor.skinId) {
        await this.skinEditor.load(this.skinEditor.skinId);
      }
    });
    // 专注模式变更（热键/托盘/全屏/面板同一事件单点）：toast 统一在这里
    // 弹（面板内操作不再各自弹，双通道会双 toast）；导航项激活态与开着
    // 的面板联动刷新
    listen<FocusChanged>('focus-mode-changed', (event) => {
      const p: Partial<FocusChanged> = event.payload || {};
      const active = p.active === true;
      this.updateFocusBeacon(active);
      const count = active ? (p.affected ?? 0) : (p.restored ?? 0);
      // 动作档三分支（隐藏/冻结/卸载）——冻结档此前落入隐藏文案（审查 A-4）
      const enteredKey = p.action === 'unload' ? 'focus.enteredUnload'
        : p.action === 'freeze' ? 'focus.enteredFreeze' : 'focus.enteredHide';
      const exitedKey = p.action === 'unload' ? 'focus.exitedUnload'
        : p.action === 'freeze' ? 'focus.exitedFreeze' : 'focus.exitedHide';
      if (active) {
        if (count === 0) showToast(t('focus.enteredEmpty'), 'info');
        else if (p.trigger === 'fullscreen') showToast(t('focus.enteredAuto', { count }), 'info');
        else showToast(t(enteredKey, { count }), 'info');
      } else {
        // toast 是单例（新提示替换旧提示）——成功提示与 skipped 提示必须
        // 合并成一条，否则后者会把主结果顶掉（审查 A-6）
        const skipped = p.skipped ?? 0;
        showToast(
          skipped > 0
            ? t(exitedKey, { count }) + ' · ' + t('focus.exitedSkipped', { count: skipped })
            : t(exitedKey, { count }),
          'success',
        );
      }
      this.focusPanel?.refreshState();
    });
  }

  /** 导航栏「专注模式」激活态常亮（模式激活 = 信标；与面板开关无关） */
  updateFocusBeacon(active: boolean): void {
    document.getElementById('btn-focus')?.classList.toggle('focus-active', active);
  }

  renderShell(): void {
    document.getElementById('app').innerHTML = `
      <div class="titlebar" data-tauri-drag-region="deep">
        <div class="brand">
          <!-- 应用 logo：容器已带圆角与裁切，直接铺满即可 -->
          <div class="brand-logo" id="brand-logo">
            <img src="/logo.png" alt="Driftlet" draggable="false" />
          </div>
          <span class="brand-name">Driftlet</span>
          <span class="brand-sub">${t('app.subtitle')}</span>
          <span class="brand-version" id="brand-version"></span>
          <!-- 状态警告徽标（红 = 提权运行在前，黄 = WebView2 运行时过旧在
               后；设置页「通用」开关门控）——由 _paintTitlebarWarnings 填充 -->
          <span class="brand-warnings" id="brand-warnings"></span>
        </div>
        <div class="win-btns">
          <button id="btn-minimize" title="${t('app.minimize')}" class="win-btn"><svg width="12" height="12" viewBox="0 0 12 12"><line x1="2" y1="6" x2="10" y2="6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></button>
          <button id="btn-maximize" title="${t('app.maximize')}" class="win-btn"><svg width="12" height="12" viewBox="0 0 12 12"><rect x="2" y="2" width="8" height="8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg></button>
          <button id="btn-close" title="${t('common.close')}" class="win-btn win-btn-close"><svg width="12" height="12" viewBox="0 0 12 12"><line x1="2.5" y1="2.5" x2="9.5" y2="9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><line x1="9.5" y1="2.5" x2="2.5" y2="9.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg></button>
        </div>
      </div>
      <div class="app-body">
        <!-- 导航栏（图标 + 文字标签）：全局功能入口自上而下，主题/设置
             钉底（.nav-bottom 起）。新小功能的落位规则：导航项 + 功能面板
             是默认答案；列表级操作（刷新/打开文件夹）在侧栏头部，不进导航栏 -->
        <nav class="nav-rail">
          <button id="btn-layouts" class="nav-item" title="${t('layout.title')}">
            <span class="nav-ico"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="12 2 2 7 12 12 22 7 12 2"/><polyline points="2 17 12 22 22 17"/><polyline points="2 12 12 17 22 12"/></svg></span>
            <span class="nav-label">${t('layout.title')}</span>
          </button>
          <!-- 专注模式（feather target 准星；模式激活时常亮，见
               updateFocusBeacon / focus-mode-changed） -->
          <button id="btn-focus" class="nav-item" title="${t('focus.title')}">
            <span class="nav-ico"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><circle cx="12" cy="12" r="6"/><circle cx="12" cy="12" r="2"/></svg></span>
            <span class="nav-label">${t('focus.navLabel')}</span>
          </button>
          <!-- 亮暗主题快速切换：亮显月亮（→深）、暗显太阳（→浅）。图标由
               updateThemeToggleIcon 按 data-theme 实态填充；标签静态「主题」，
               与设置同钉底 -->
          <button id="btn-theme-toggle" class="nav-item nav-bottom">
            <span class="nav-ico"></span>
            <span class="nav-label">${t('app.theme')}</span>
          </button>
          <button id="btn-about" class="nav-item" title="${t('about.title')}">
            <span class="nav-ico"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/></svg></span>
            <span class="nav-label">${t('about.title')}</span>
          </button>
          <button id="btn-settings" class="nav-item" title="${t('settings.title')}">
            <!-- feathericons.dev 现行官方 settings 齿轮（维护者提供路径替换）：
                 库内旧路径是手写近似的异版（单弧扫描齿形，与官方双弧齿形不同——
                 齿缘渲染毛糙的根因）；官方路径 + 官方 stroke 2 -->
            <span class="nav-ico"><svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 0 1 0 2.83 2 2 0 0 1-2.83 0l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-2 2 2 2 0 0 1-2-2v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 0 1-2.83 0 2 2 0 0 1 0-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1-2-2 2 2 0 0 1 2-2h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 0 1 0-2.83 2 2 0 0 1 2.83 0l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 2-2 2 2 0 0 1 2 2v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 0 1 2.83 0 2 2 0 0 1 0 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 2 2 2 2 0 0 1-2 2h-.09a1.65 1.65 0 0 0-1.51 1z"/></svg></span>
            <span class="nav-label">${t('settings.title')}</span>
          </button>
        </nav>
        <aside class="sidebar">
          <div class="sidebar-header">
            <div class="sidebar-heading">
              <span class="sidebar-eyebrow">HARBOR</span>
              <span class="sidebar-title">${t('app.skins')}</span>
            </div>
            <div class="sidebar-tools">
              <span class="sidebar-count" id="skin-count"></span>
              <!-- 列表级操作回到列表身边（原在导航栏，语义割裂）：刷新 /
                   打开文件夹 / 搜索三枚同族小图标钮（.tool-btn 共享基样式） -->
              <button id="btn-refresh" class="tool-btn" title="${t('app.refreshList')}">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="23 4 23 10 17 10"/><path d="M20.49 15a9 9 0 1 1-2.12-9.36L23 10"/></svg>
              </button>
              <button id="btn-open-folder" class="tool-btn" title="${t('app.openFolder')}">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/></svg>
              </button>
              <button id="skin-search-toggle" class="tool-btn search-toggle" title="${t('list.searchToggle')}">
                <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
              </button>
            </div>
          </div>
          <!-- 可收起搜索行：平时只占头部一个放大镜钮（零占位），点击或
               Ctrl/Cmd+F 展开；有查询词时强制保持展开，清空后 Esc/再点收起 -->
          <div class="sidebar-search">
            <svg class="search-icon" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="8"/><line x1="21" y1="21" x2="16.65" y2="16.65"/></svg>
            <input id="skin-search" type="text" placeholder="${t('list.searchPlaceholder')}" autocomplete="off" spellcheck="false"
                   aria-label="${t('list.searchPlaceholder')}" />
            <button id="skin-search-clear" class="search-clear" title="${t('list.searchClear')}">
              <svg width="10" height="10" viewBox="0 0 12 12"><line x1="2" y1="2" x2="10" y2="10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><line x1="10" y1="2" x2="2" y2="10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
            </button>
          </div>
          <div class="skin-list" id="skin-list-container">
            <div class="list-empty"><p>${t('app.loadingSkins')}</p></div>
          </div>
          <div class="sidebar-footer">
            <button id="btn-add-skin" class="btn-add" title="${t('app.addSkinTitle')}">
              <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><line x1="6" y1="1" x2="6" y2="11"/><line x1="1" y1="6" x2="11" y2="6"/></svg>
              ${t('app.addSkin')}
            </button>
          </div>
        </aside>
        <main class="main-panel" id="main-panel">
          <div class="panel-empty">
            <div class="panel-empty-inner">
              <div class="panel-empty-scene">
                <div class="panel-empty-icon">
                  <svg width="34" height="34" viewBox="0 0 48 48" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="20" y="3" width="8" height="5.5" rx="1.4"/><path d="M21 8.5V13c0 2.4-3.2 2.8-3.2 6v20.5a4.5 4.5 0 0 0 4.5 4.5h3.4a4.5 4.5 0 0 0 4.5-4.5V19c0-3.2-3.2-3.6-3.2-6V8.5"/><rect x="20.6" y="24" width="6.8" height="9.5" rx="1.5"/><path d="M22.4 27.2h3.2M22.4 30.2h3.2"/></svg>
                </div>
                <svg class="drift-wake" width="196" height="24" viewBox="0 0 196 24" fill="none" stroke="currentColor" stroke-width="1.2" stroke-linecap="round"><path d="M4 12 C 19.7 5.3, 35.3 5.3, 51 12 S 82.3 18.7, 98 12 S 129.3 5.3, 145 12 S 176.3 18.7, 192 12" stroke-dasharray="4 5"/><circle cx="4" cy="12" r="2.2" fill="currentColor" stroke="none"/></svg>
              </div>
              <div class="panel-empty-title">${t('app.noSelection')}</div>
              <div class="panel-empty-hint">${t('app.noSelectionHint')}</div>
            </div>
          </div>
        </main>
      </div>
      <!-- 拖放安装的悬停反馈遮罩（拖入窗口时 .show，drop/leave 摘除） -->
      <div class="drop-mask" id="drop-mask">
        <div class="drop-mask-inner">
          <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><line x1="16.5" y1="9.4" x2="7.5" y2="4.21"/><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><polyline points="3.27 6.96 12 12.01 20.73 6.96"/><line x1="12" y1="22.08" x2="12" y2="12"/></svg>
          <span>${t('app.dropHint')}</span>
        </div>
      </div>`;
  }

  // 一次性全局监听：右键屏蔽、悬停门控、最大化图标联动。
  // 与 bindWindowControls 分离——外壳重绘（语言切换）后只需重绑按钮，
  // 这些文档/窗口级监听不能重复注册。
  bindGlobalGuards(): void {
    const win = getCurrentWindow();

    // Disable right-click context menu
    document.addEventListener('contextmenu', e => e.preventDefault());

    // Ctrl/Cmd+F 展开并聚焦皮肤搜索框（输入控件内不劫持；弹层开着不聚焦幕后）
    document.addEventListener('keydown', (e) => {
      if (!(e.ctrlKey || e.metaKey) || e.shiftKey || e.altKey || e.key.toLowerCase() !== 'f') return;
      const tag = document.activeElement?.tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
      // 任意弹层开着都不聚焦幕后（此前只查设置页，确认框/安装向导漏）
      if ($('#settings-overlay, .confirm-overlay, .wizard-overlay')) return;
      const box = document.getElementById('skin-search');
      if (!box) return;
      e.preventDefault();
      if (this.searchOpen) box.focus();
      else this._openSearch?.();
    });

    document.addEventListener('pointermove', () => setHoverEnabled(true), { capture: true });
    document.addEventListener('visibilitychange', () => { if (document.hidden) setHoverEnabled(false); });
    win.onFocusChanged(({ payload: focused }) => { if (!focused) setHoverEnabled(false); });

    // 拖放安装 .dskin：窗口级 onDragDropEvent 拿真实路径（HTML5 drop 在
    // WebView2 拿不到全路径）；HTML5 两侧 preventDefault 防止 WebView2
    // 把拖入的文件当导航目标就地打开。与「+ 添加皮肤」/双击同一安装链路
    win.onDragDropEvent((event) => {
      const mask = document.getElementById('drop-mask');
      const p = event.payload;
      if (p.type === 'enter' || p.type === 'over') {
        mask?.classList.add('show');
      } else if (p.type === 'leave') {
        mask?.classList.remove('show');
      } else if (p.type === 'drop') {
        mask?.classList.remove('show');
        this.handleDroppedPackages(p.paths);
      }
    });
    document.addEventListener('dragover', (e) => e.preventDefault());
    document.addEventListener('drop', (e) => e.preventDefault());

    // 最大化/还原时切换图标（按钮随外壳重建，按 id 现查）
    win.onResized(async () => {
      const btn = document.getElementById('btn-maximize');
      if (!btn) return;
      const isMaxed = await win.isMaximized();
      btn.innerHTML = isMaxed
        ? '<svg width="12" height="12" viewBox="0 0 12 12"><rect x="4.5" y="4.5" width="6" height="6" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.5"/><rect x="1.5" y="1.5" width="6" height="6" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>'
        : '<svg width="12" height="12" viewBox="0 0 12 12"><rect x="2" y="2" width="8" height="8" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>';
    });
  }

  // 绑定标题栏按钮（外壳每次重绘后都需重绑）
  bindWindowControls(): void {
    const win = getCurrentWindow();

    const minimizeBtn = document.getElementById('btn-minimize');
    const maximizeBtn = document.getElementById('btn-maximize');
    const closeBtn = document.getElementById('btn-close');

    if (minimizeBtn) {
      minimizeBtn.onclick = () => { minimizeBtn.blur(); setHoverEnabled(false); win.minimize(); };
    }

    if (maximizeBtn) {
      maximizeBtn.onclick = () => win.toggleMaximize();
    }

    if (closeBtn) {
      // close（非直接 hide）：走后端 CloseRequested 统一漏斗——管理器
      // 关窗即销毁回收内存（~80MB 渲染进程），唤回时重建（机制见
      // lib.rs create_manager_window 头注）
      closeBtn.onclick = () => { closeBtn.blur(); setHoverEnabled(false); win.close(); };
    }
  }

  // 语言切换后的全量重绘：重建外壳，再让各组件在新容器上按新语言重绘
  rerender(): void {
    this.renderShell();
    this.bindWindowControls();
    this.bindToolbar();
    this.bindSearch();
    this._paintVersion();
    this._paintTitlebarWarnings();
    // 外壳重建后容器元素已更换，重新挂接再重绘
    this.skinList.container = document.getElementById('skin-list-container');
    this.skinList.bindScrollFade();
    this.skinList.render();
    this.skinEditor.container = document.getElementById('main-panel');
    this.skinEditor.render();
    refreshOpenSettings();
  }

  // 标题栏版本号：取自 tauri.conf.json；失败留空，CSS 对空徽章自动隐藏
  async _paintVersion(): Promise<void> {
    try {
      if (!this.appVersion) this.appVersion = await getVersion();
      const el = document.getElementById('brand-version');
      if (el) el.textContent = `v${this.appVersion}`;
    } catch { /* 留空 */ }
  }

  // 标题栏警告徽标：红 = 提权运行（在前），黄 = WebView2 运行时低于渲染
  // 地板（在后）；设置页「通用」开关门控（关掉 = 整体不渲染）。检测态是
  // 进程/系统级静态事实，建窗查一次即可；开关切换经
  // driftlet:titlebar-warnings-changed 事件触发重绘。
  async _paintTitlebarWarnings(): Promise<void> {
    const box = document.getElementById('brand-warnings');
    if (!box) return;
    try {
      const [config, w] = await Promise.all([API.getAppConfig(), API.getTitlebarWarnings()]);
      // 默认开：仅显式存了 false 才视为关闭（与后端 serde default 一致）
      const enabled = config.titlebar_warnings !== false;
      const mk = (level: 'red' | 'yellow', label: string, hint: string) => {
        const s = document.createElement('span');
        s.className = `brand-warn brand-warn-${level}`;
        s.title = hint;
        s.tabIndex = 0;                 // 说明只在 title 里，不可聚焦就等于没有
        s.setAttribute('aria-label', hint);
        // 警告三角（feather alert-triangle，静态无插值）+ 文字
        s.innerHTML = '<svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg>';
        s.appendChild(document.createTextNode(label));
        return s;
      };
      const badges: HTMLElement[] = [];
      if (enabled && w.running_elevated) {
        badges.push(mk('red', t('app.warnElevated'), t('app.warnElevatedHint')));
      }
      if (enabled && w.webview2_below_floor) {
        badges.push(mk('yellow', t('app.warnWebview2'), t('app.warnWebview2Hint')));
      }
      box.replaceChildren(...badges);
    } catch { box.replaceChildren(); /* 查询失败 = 不显示，不打扰 */ }
  }

  bindToolbar(): void {
    const addBtn = document.getElementById('btn-add-skin');
    const refreshBtn = document.getElementById('btn-refresh');
    const openBtn = document.getElementById('btn-open-folder');
    const settingsBtn = document.getElementById('btn-settings');

    // 「添加皮肤」直接安装 .dskin 皮肤包
    if (addBtn) {
      addBtn.onclick = () => this.installFromPackage();
    }

    // 亮暗主题快速切换：按当前生效主题（data-theme 实态——auto 模式下
    // 就是系统解析结果）切到反方显式模式；图标与标题随属性自动同步
    //（MutationObserver 盯 data-theme，设置页改动/系统自动切换同样命中）
    const themeBtn = $button('#btn-theme-toggle');
    if (themeBtn) {
      themeBtn.onclick = async () => {
        const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
        themeBtn.disabled = true;
        try {
          await API.setTheme(next);
          applyTheme(next);
        } catch (err) {
          this.showToast(t('common.setFailed') + String(err), 'error');
        } finally {
          themeBtn.disabled = false;
        }
      };
      this.updateThemeToggleIcon();
    }

    // 布局方案面板（保存/应用/管理命名布局）
    const layoutsBtn = document.getElementById('btn-layouts');
    if (layoutsBtn) {
      layoutsBtn.onclick = () => this.layoutPanel.open();
    }

    if (refreshBtn) {
      refreshBtn.onclick = async () => {
        this.showToast(t('app.refreshing'), 'info');
        // refresh 返回成败（失败时其内部已弹错误 toast——再弹「已刷新」是
        // 矛盾双 toast）
        const ok = await this.skinList.refresh();
        if (ok) this.showToast(t('app.refreshed'), 'info');
      };
    }

    if (openBtn) {
      openBtn.onclick = async () => {
        try {
          await API.openSkinsFolder();
          this.showToast(t('app.folderOpened'), 'success');
        } catch (err) {
          console.error(err);
          this.showToast(t('common.openFailed') + String(err), 'error');
        }
      };
    }

    if (settingsBtn) {
      settingsBtn.onclick = async () => {
        // 防叠开由 settings.ts 模块级 openSettings 负责，此处无需簿记
        await new Settings().open();
      };
    }

    // 关于面板（版本/仓库/协议/检查更新）
    const aboutBtn = document.getElementById('btn-about');
    if (aboutBtn) {
      aboutBtn.onclick = () => this.about.open();
    }

    // 专注模式面板（状态卡 + 动作档 + 全屏自动 + 白名单集中一处）
    const focusBtn = document.getElementById('btn-focus');
    if (focusBtn) {
      focusBtn.onclick = () => this.focusPanel.open();
    }
  }

  // 搜索框绑定（外壳重绘后需重绑）。查询状态存在 SkinList.query、
  // 展开态存在 App.searchOpen（均不随外壳重建丢失）。收起只允许发生在
  // 无查询时——有词过滤中行必须可见；不做 blur 自动收起（blur 时列表
  // 还在原位，收起导致行高变化会让 click 落到错误卡片上）
  bindSearch(): void {
    const input = $input('#skin-search');
    const clearBtn = document.getElementById('skin-search-clear');
    const toggle = document.getElementById('skin-search-toggle');
    const row = $('.sidebar-search');
    if (!input || !clearBtn || !toggle || !row || !this.skinList) return;

    const hasQuery = () => input.value.length > 0;
    const applyVisibility = () => {
      const open = this.searchOpen || hasQuery();
      row.classList.toggle('open', open);
      toggle.classList.toggle('active', open);
    };
    const open = (focus = true) => {
      this.searchOpen = true;
      applyVisibility();
      if (focus) input.focus();
    };
    const close = () => {
      this.searchOpen = false;
      applyVisibility();
    };
    const sync = () => {
      clearBtn.classList.toggle('show', hasQuery());
      this.skinList.setQuery(input.value);
      applyVisibility();
    };
    this._openSearch = () => open(true);

    // 语言重绘后恢复：查询词在 SkinList、展开态在 App（不抢焦点）
    input.value = this.skinList.query;
    clearBtn.classList.toggle('show', hasQuery());
    applyVisibility();

    toggle.onclick = () => {
      if (this.searchOpen) {
        if (hasQuery()) input.focus(); else close();
      } else {
        open();
      }
    };
    input.oninput = sync;
    clearBtn.onclick = () => { input.value = ''; sync(); input.focus(); };
    // Esc：有词清词（保持展开），无词收起并交还焦点
    input.onkeydown = (e) => {
      if (e.key !== 'Escape') return;
      if (hasQuery()) { input.value = ''; sync(); } else { close(); }
      input.blur();
    };
  }

  // 安装皮肤包：选完文件统一走安装引导页（与双击 .dskin 同一入口），
  // 引导页自带包校验、状态确认、权限声明展示与安装/加载流程，
  // 关闭时经 onWizardClose 刷新皮肤库与编辑器。
  async installFromPackage(): Promise<void> {
    let packagePath;
    try {
      packagePath = await API.pickSkinPackage();
    } catch (err) {
      this.showToast(t('app.pickerFailed') + String(err), 'error');
      return;
    }
    if (!packagePath) return;
    this.wizard.open(packagePath);
  }

  // 拖放安装：过滤出 .dskin 进队列（多包逐个开引导页；引导页开着时
  // 入队不打断当前流程，onWizardClose 里 drain 继续）。非 .dskin 明确拒绝
  handleDroppedPackages(paths?: string[]): void {
    const pkgs = (paths || []).filter(p => /\.dskin$/i.test(p));
    if (pkgs.length === 0) {
      this.showToast(t('app.dropInvalid'), 'error');
      return;
    }
    this._installQueue.push(...pkgs);
    this._drainInstallQueue();
  }

  _drainInstallQueue(): void {
    if (this.wizard?.overlay) return; // 引导页开着，等它关闭
    const next = this._installQueue.shift();
    if (next) this.wizard.open(next);
  }

  // 安装引导页关闭后：刷新皮肤库；若编辑器正开着该皮肤则同步刷新；
  // 队列里还有拖入的包则继续下一个
  async onWizardClose(result: { skinId: string } | null): Promise<void> {
    await this.skinList.refresh();
    if (result?.skinId && this.skinEditor.skinId === result.skinId) {
      await this.skinEditor.load(result.skinId);
    }
    this._drainInstallQueue();
  }

  async onSkinSelect(skinId: string | null | undefined): Promise<void> {
    if (!skinId) {
      this.skinEditor.clear();
      return;
    }
    await this.skinEditor.load(skinId);
  }

  // 编辑器随加载/卸载刷新的事件单一路径：后端 load/unload 命令（含前端
  // 自己发起的）都会 emit skin-loaded / skin-unloaded（commands.rs），
  // 列表按钮不再直连 editor.load，避免两路并发双调。
  // 删除选中的皮肤走 onSelect(null) → onSkinSelect → editor.clear()
  // reload 路径（重新加载/热重载）会连发 unloaded + loaded 两个事件，
  // 按皮肤各自 80ms 合并为一次刷新（否则整页连着重绘两遍；计时器必须
  // 按皮肤分键——「全部重载」连发多皮肤事件，共享一个计时器会让先到的
  // 皮肤刷新被后到者挤掉）。层级原位翻转（置顶↔正常）不再 reload、
  // 不发这两个事件，面板选中态由点击处理就地迁移
  onLoadStateChange(skinId: string): void {
    clearTimeout(this._loadStateTimers.get(skinId));
    this._loadStateTimers.set(skinId, setTimeout(() => {
      this._loadStateTimers.delete(skinId);
      if (this.skinEditor.skinId === skinId) {
        // 去重（2026-09 全库审查 F5）：编辑器按钮成功分支刚直调过 load
        // （ts 在 1s 窗口内）时，本事件路径不再重复整页重建
        const last = this.skinEditor._lastLoadAt;
        if (last?.id === skinId && Date.now() - last.ts < 1000) return;
        this.skinEditor.load(skinId);
      }
    }, 80));
  }

  showToast(msg: string, type?: ToastType): void {
    showToast(msg, type);
  }
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', () => new App());
} else {
  new App();
}
