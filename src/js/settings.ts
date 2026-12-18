/**
 * settings.ts — 设置面板（页签布局，与皮肤编辑器 cfg-tabs 同一套视觉：
 *               通用[自启动/更新检测/标题栏警告标识] + 外观[主题/语言] + 高级[备份/日志/开发模式]）
 *               （全局快捷键设置已迁入专注模式面板，见 focus.ts）
 */
import API from './api';
import showToast from './toast';
import { t, getLang, applyLang } from './i18n';
import { esc, escAttr, confirmDialog, dispName, $, $$, $input, $button, inputOf } from './dom';
import { renderPermChipsHTML } from './perms';

// 当前打开的设置面板实例（供语言切换后原地重绘；关闭时清空）
let openSettings: Settings | null = null;

/** 语言切换后重绘已打开的设置面板（未打开则无操作） */
export function refreshOpenSettings(): void {
  if (!openSettings) return;
  // 重绘直接丢弃旧 DOM、不经过 close() 的清理
  document.getElementById('settings-overlay')?.remove();
  openSettings.render();
}

/** 设置面板的三张页签（data-tab 的取值域） */
type SettingsTab = 'general' | 'appearance' | 'advanced';
const TABS: SettingsTab[] = ['general', 'appearance', 'advanced'];

export default class Settings {
  autostart = false;
  theme = 'auto';
  hotReload = false;
  updateCheck = true;
  titlebarWarnings = true;
  pauseRenderingHidden = true;
  shareRendererProcess = false;
  /** 命令行控制面开关（默认关，见 commands.rs::set_cli_control） */
  cliControl = false;
  activeTab: SettingsTab = 'general';

  async open(): Promise<void> {
    // Load current state
    this.autostart = await API.getAutostart().catch(() => false);
    const config = await API.getAppConfig().catch(() => null);
    this.theme = config?.theme || 'auto';
    this.hotReload = config?.hot_reload === true;
    // 默认开：仅显式存了 false 才视为关闭（与后端 serde default 一致）
    this.updateCheck = config?.update_check !== false;
    this.titlebarWarnings = config?.titlebar_warnings !== false;
    // 默认开：仅显式存了 false 才视为关闭（与后端 serde default 一致）
    this.pauseRenderingHidden = config?.pause_rendering_when_hidden !== false;
    // 默认开：仅显式存了 false 才视为关闭（与后端 serde default 一致）
    this.shareRendererProcess = config?.share_renderer_process !== false;
    this.cliControl = config?.cli_control_enabled === true;

    this.render();
  }

  render(): void {
    // 防叠开：已有面板（可能来自另一实例）先移除
    if (document.getElementById('settings-overlay')) {
      document.getElementById('settings-overlay').remove();
    }
    openSettings = this;

    const overlay = document.createElement('div');
    overlay.className = 'settings-overlay';
    overlay.id = 'settings-overlay';

    const tab = this.activeTab;
    overlay.innerHTML = `
      <div class="panel settings-panel" role="dialog" aria-modal="true"
         aria-label="${escAttr(t('settings.title'))}">
        <div class="panel-head">
          <h2>${t('settings.title')}</h2>
          <button class="panel-close" title="${t('common.close')}">
            <svg width="11" height="11" viewBox="0 0 12 12"><line x1="2" y1="2" x2="10" y2="10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/><line x1="10" y1="2" x2="2" y2="10" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
          </button>
        </div>

        <div class="cfg-tabs panel-tabs">
          <button class="cfg-tab ${tab === 'general' ? 'active' : ''}" data-tab="general">${t('settings.tabGeneral')}</button>
          <button class="cfg-tab ${tab === 'appearance' ? 'active' : ''}" data-tab="appearance">${t('settings.tabAppearance')}</button>
          <button class="cfg-tab ${tab === 'advanced' ? 'active' : ''}" data-tab="advanced">${t('settings.tabAdvanced')}</button>
        </div>

        <div class="panel-body">
        <div class="settings-page" data-page="general" ${tab !== 'general' ? 'style="display:none"' : ''}>
          <div class="settings-row">
            <div>
              <label>${t('settings.autostart')}</label>
              <div class="hint">${t('settings.autostartHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-autostart" ${this.autostart ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.updateCheck')}</label>
              <div class="hint">${t('settings.updateCheckHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-updatecheck" ${this.updateCheck ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.titlebarWarnings')}</label>
              <div class="hint">${t('settings.titlebarWarningsHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-tbwarnings" ${this.titlebarWarnings ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.pauseRenderingHidden')}</label>
              <div class="hint">${t('settings.pauseRenderingHiddenHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-prh" ${this.pauseRenderingHidden ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.shareRenderer')}</label>
              <div class="hint">${t('settings.shareRendererHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-shr" ${this.shareRendererProcess ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
        </div>

        <div class="settings-page" data-page="appearance" ${tab !== 'appearance' ? 'style="display:none"' : ''}>
          <div class="settings-row">
            <div>
              <label>${t('settings.theme')}</label>
              <div class="hint">${t('settings.themeHint')}</div>
            </div>
            <div class="theme-options">
              <button class="theme-btn ${this.theme === 'auto' ? 'active' : ''}" data-theme="auto">${t('settings.themeAuto')}</button>
              <button class="theme-btn ${this.theme === 'light' ? 'active' : ''}" data-theme="light">${t('settings.themeLight')}</button>
              <button class="theme-btn ${this.theme === 'dark' ? 'active' : ''}" data-theme="dark">${t('settings.themeDark')}</button>
            </div>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.language')}</label>
              <div class="hint">${t('settings.languageHint')}</div>
            </div>
            <div class="theme-options">
              <button class="theme-btn ${getLang() === 'zh-CN' ? 'active' : ''}" data-lang="zh-CN">${t('settings.langZh')}</button>
              <button class="theme-btn ${getLang() === 'en' ? 'active' : ''}" data-lang="en">${t('settings.langEn')}</button>
            </div>
          </div>
        </div>

        <div class="settings-page" data-page="advanced" ${tab !== 'advanced' ? 'style="display:none"' : ''}>
          <div class="settings-row">
            <div>
              <label>${t('settings.backup')}</label>
              <div class="hint">${t('settings.backupHint')}</div>
            </div>
            <div class="btn-cluster">
              <button class="action-btn" id="cfg-export">${t('settings.backupExport')}</button>
              <button class="action-btn" id="cfg-import">${t('settings.backupImport')}</button>
            </div>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.log')}</label>
              <div class="hint">${t('settings.logHint')}</div>
            </div>
            <div class="btn-cluster">
              <button class="action-btn" id="cfg-open-log">${t('settings.logOpen')}</button>
            </div>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.hotReload')}</label>
              <div class="hint">${t('settings.hotReloadHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-hotreload" ${this.hotReload ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
          <div class="settings-row">
            <div>
              <label>${t('settings.cliControl')}</label>
              <div class="hint">${t('settings.cliControlHint')}</div>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-cli" ${this.cliControl ? 'checked' : ''}>
              <span class="slider"></span>
            </label>
          </div>
        </div>
        </div>
      </div>
    `;

    document.body.appendChild(overlay);

    // 页签切换（与皮肤编辑器 cfg-tabs 同一模式：按钮 active + 页 display）
    $$('.cfg-tab', overlay).forEach(btn => {
      btn.onclick = () => {
        // 页签键按面板里真实存在的三档校验，不硬 cast 三元组
        const next = TABS.find((x) => x === btn.dataset.tab);
        if (!next) return;
        this.activeTab = next;
        $$('.cfg-tab', overlay).forEach(b => b.classList.toggle('active', b === btn));
        $$('.settings-page', overlay).forEach(page => {
          page.style.display = page.dataset.page === this.activeTab ? '' : 'none';
        });
      };
    });

    // Auto-start toggle
    $input('#cfg-autostart', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setAutostart(on);
        showToast(on ? t('settings.autostartOn') : t('settings.autostartOff'), on ? 'success' : 'info');
      } catch (err) {
        // 保存失败回滚勾选态（对齐皮肤编辑器开关的回滚语义）
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 更新检测开关（仅持久化；下次启动生效）
    $input('#cfg-updatecheck', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setUpdateCheck(on);
        showToast(on ? t('settings.updateCheckOn') : t('settings.updateCheckOff'), on ? 'success' : 'info');
      } catch (err) {
        // 保存失败回滚勾选态（对齐皮肤编辑器开关的回滚语义）
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 标题栏警告徽标开关（持久化 + 即时重绘：通知 app.ts 重取检测态渲染）
    $input('#cfg-tbwarnings', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setTitlebarWarnings(on);
        window.dispatchEvent(new CustomEvent('driftlet:titlebar-warnings-changed'));
        showToast(on ? t('settings.titlebarWarningsOn') : t('settings.titlebarWarningsOff'), on ? 'success' : 'info');
      } catch (err) {
        // 保存失败回滚勾选态（对齐皮肤编辑器开关的回滚语义）
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 隐藏时暂停渲染开关（仅持久化；已隐藏的皮肤随下次显隐循环生效）
    $input('#cfg-prh', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setPauseRenderingWhenHidden(on);
        showToast(on ? t('settings.pauseRenderingHiddenOn') : t('settings.pauseRenderingHiddenOff'), on ? 'success' : 'info');
      } catch (err) {
        // 保存失败回滚勾选态（对齐皮肤编辑器开关的回滚语义）
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 实验：共享皮肤渲染进程（仅落盘；WebView2 浏览器参数在环境创建时定型，
    // 运行期改会造出参数不一致的窗口——必须完全退出应用重启才生效）
    $input('#cfg-shr', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setShareRendererProcess(on);
        showToast(on ? t('settings.shareRendererOn') : t('settings.shareRendererOff'), on ? 'success' : 'info');
      } catch (err) {
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 命令行控制面：默认关。开着即把"改状态"的 CLI 命令开放给本机同用户进程，
    // 所以文案里明确写出包含 backup-import 整体覆盖（见 i18n 的 hint）。
    $input('#cfg-cli', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setCliControl(on);
        this.cliControl = on;
        showToast(on ? t('settings.cliControlOn') : t('settings.cliControlOff'), on ? 'info' : 'success');
      } catch (err) {
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // Theme buttons
    let themeBusy = false;
    $$('.theme-btn[data-theme]', overlay).forEach(btn => {
      btn.onclick = async () => {
        if (themeBusy) return; // 连点串行化：UI 态由最后 resolve 者定、后端由最后落盘写定，会分叉
        const theme = btn.dataset.theme;
        if (!theme) return;
        themeBusy = true;
        try {
          await API.setTheme(theme);
          applyTheme(theme);
          this.theme = theme;
          $$('.theme-btn[data-theme]', overlay).forEach(b => b.classList.remove('active'));
          btn.classList.add('active');
          showToast(t('settings.themeSwitched', { theme: btn.textContent }), 'success');
        } catch (err) {
          showToast(t('common.setFailed') + String(err), 'error');
        } finally {
          themeBusy = false;
        }
      };
    });

    // Language buttons：applyLang 会触发全量重绘（含本面板，见 refreshOpenSettings）
    $$('.theme-btn[data-lang]', overlay).forEach(btn => {
      btn.onclick = () => {
        const lang = btn.dataset.lang;
        if (!lang || lang === getLang()) return;
        applyLang(lang);
        showToast(t('settings.langSwitched'), 'success');
      };
    });

    // 打开日志窗口（已开着则后端把它提到前台）；成功后设置页自动关闭
    $button('#cfg-open-log', overlay).onclick = async () => {
      try {
        await API.openLogWindow();
        close();
      } catch (err) {
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 开发模式开关（热重载仅 debug 构建的 watcher 读取该标志；DevTools 解锁
    // 由 open_skin_devtools 实时读同一标志，全构建生效）
    $input('#cfg-hotreload', overlay).onchange = async (e) => {
      const on = inputOf(e).checked;
      try {
        await API.setHotReload(on);
        showToast(on ? t('settings.hotReloadOn') : t('settings.hotReloadOff'), 'info');
      } catch (err) {
        // 保存失败回滚勾选态（对齐皮肤编辑器开关的回滚语义）
        inputOf(e).checked = !on;
        showToast(t('common.setFailed') + String(err), 'error');
      }
    };

    // 布局备份：导出为一个 zip；导入会覆盖全部配置与皮肤，先弹危险确认，
    // 成功后整页 reload——语言/主题/皮肤列表/配置缓存一次全部重建
    const exportBtn = $button('#cfg-export', overlay);
    const importBtn = $button('#cfg-import', overlay);
    exportBtn.onclick = async () => {
      // 原生保存对话框弹出期间禁止重复点击，否则会叠开多个文件选择器
      exportBtn.disabled = true;
      try {
        const path = await API.exportConfig();
        if (path) showToast(t('settings.backupExported', { path }), 'success');
        else showToast(t('common.canceled'), 'info');
      } catch (err) {
        showToast(t('common.setFailed') + String(err), 'error');
      } finally {
        exportBtn.disabled = false;
      }
    };
    importBtn.onclick = async () => {
      // 导入两段式（复审 A-M2）：先选包并审查内容（后端解包校验 + 返回
      // 皮肤清单与权限声明），确认框与安装引导页同口径展示权限后才执行——
      // 备份导入不再绕过权限审查
      importBtn.disabled = true;
      let info = null;
      try {
        info = await API.inspectBackup();
      } catch (err) {
        showToast(t('common.setFailed') + String(err), 'error');
        importBtn.disabled = false;
        return;
      }
      if (!info) {
        showToast(t('common.canceled'), 'info');
        importBtn.disabled = false;
        return;
      }
      // 含高危权限声明时正文顶部加警示行（确认框本身恒为危险样式——
      // 覆盖全部配置与皮肤）
      const hasHigh = info.skins.some(s =>
        (s.permissions || []).some(p => ['shell', 'system', 'file_system'].includes(p)));
      const highWarn = hasHigh
        ? `<p class="backup-review-highwarn">${t('settings.backupReviewHighWarn')}</p>`
        : '';
      // 行内信息收敛为三件：名称（双语随管理器语言）+ 版本号 + 权限胶囊；
      // 文件夹 id 属实现细节，不进审查视图。每行带勾选（默认全选 = 全量导入；
      // 取消任意勾选转选择性合并导入——只换勾选皮肤，其余与全局不动）
      const skinRows = info.skins.length === 0
        ? `<p class="backup-review-empty">${t('settings.backupReviewEmpty')}</p>`
        : info.skins.map(s => `<div class="backup-skin-row">
            <label class="backup-skin-row-label">
              <span class="backup-skin-main">
                <span class="backup-skin-name">${esc(dispName(s))}${s.version ? `<span class="backup-skin-ver">v${esc(s.version)}</span>` : ''}</span>
                ${renderPermChipsHTML(s.permissions)}
              </span>
              <input type="checkbox" class="backup-skin-check" data-skin-id="${escAttr(s.id)}" checked>
            </label>
          </div>`).join('');
      // 选中态在弹窗外的可变对象上跟踪：confirmDialog 确认即销毁 overlay，
      // onConfirm 时 DOM 已不可查
      const sel: { total: number; ids: string[] } = { total: info.skins.length, ids: info.skins.map(s => s.id) };
      confirmDialog({
        title: t('settings.backupImportTitle'),
        bodyHtml: `${t('settings.backupImportBody')}
          ${highWarn}
          <div class="backup-review-list">${skinRows}</div>
          ${info.skins.length ? `<div class="backup-select-bar">
            <span class="backup-select-hint" id="backup-import-hint">${t('settings.backupImportHint')}</span>
            <span class="backup-select-actions">
              <button class="backup-select-toggle" data-act="all">${t('settings.backupSelectAll')}</button>
              <button class="backup-select-toggle" data-act="none">${t('settings.backupSelectNone')}</button>
            </span>
          </div>` : ''}`,
        confirmText: t('settings.backupImport'),
        // 内容型确认（皮肤清单 + 权限胶囊）用宽档；图标/按钮语义色跟内容走
        //（含高危权限才 danger 红，否则 accent 蓝——与删除确认页语义一致）
        wide: true,
        danger: hasHigh,
        onCancel: () => { importBtn.disabled = false; },
        onConfirm: async () => {
          const selective = sel.ids.length < sel.total;
          // 确认后导入流程进行中，按钮保持禁用直至结束
          let keepDisabled = false;
          try {
            const res = await API.importConfig(info.path, selective ? sel.ids : null);
            if (!selective) {
              // 全量替换：语言/主题/皮肤/配置全变，整页重载重建一切
              showToast(t('settings.backupImported'), 'success');
              keepDisabled = true; // 成功即 reload：800ms 窗口内不得二次提交导入
              setTimeout(() => location.reload(), 800);
            } else {
              // 选择性合并：全局项未动，刷新皮肤列表即可。
              // toast 是单例替换制——成功与跳过合成一条，否则后者顶掉前者
              if (res.skipped.length) {
                showToast(`${t('settings.backupImportedSelective', { count: res.imported.length })} · ${t('settings.backupImportSkipped', { ids: res.skipped.join(', ') })}`, 'info');
              } else {
                showToast(t('settings.backupImportedSelective', { count: res.imported.length }), 'success');
              }
              await window.__app?.skinList?.refresh();
            }
          } catch (err) {
            showToast(t('common.setFailed') + String(err), 'error');
          } finally {
            if (!keepDisabled) importBtn.disabled = false;
          }
        },
      });
      // 弹窗创建后接线勾选交互：提示语随全选/子选切换、零选中禁用确认键
      const cOverlay = $('.confirm-overlay');
      const hintEl = (cOverlay ? $('#backup-import-hint', cOverlay) : null);
      const confirmBtn = (cOverlay ? $button('.confirm-btn:not(.cancel)', cOverlay) : null);
      const syncSel = () => {
        const boxes = $$('.backup-skin-check', cOverlay)
          .filter((b): b is HTMLInputElement => b instanceof HTMLInputElement);
        const ids: string[] = [];
        for (const b of boxes) if (b.checked && b.dataset.skinId) ids.push(b.dataset.skinId);
        sel.ids = ids;
        if (hintEl) {
          hintEl.textContent = sel.ids.length === boxes.length
            ? t('settings.backupImportHint')
            : t('settings.backupSelectiveHint');
        }
        if (confirmBtn) confirmBtn.disabled = boxes.length > 0 && sel.ids.length === 0;
      };
      // 接线必须整体挂在「审查浮层确实建起来了」这个前提上：原先写成
      // `(cOverlay ? $$… : null).forEach(…)`，浮层缺失时等于 null.forEach
      // 直接抛 TypeError（strictNullChecks 关掉才没被闸门看见）
      if (cOverlay) {
        $$('.backup-skin-check', cOverlay).forEach(b => b.addEventListener('change', syncSel));
        $$('.backup-select-toggle', cOverlay).forEach(btn => btn.addEventListener('click', (e) => {
          e.preventDefault();
          const on = btn.dataset.act === 'all';
          $$('.backup-skin-check', cOverlay).forEach((b) => {
            if (b instanceof HTMLInputElement) b.checked = on;
          });
          syncSel();
        }));
      }
    };

    const close = () => {
      overlay.remove();
      if (openSettings === this) openSettings = null;
    };

    // Close（右上角 ×；Esc 未绑——设置页历史约定走 ×/点遮罩）
    $button('.panel-close', overlay).onclick = close;

    // Click outside to close
    overlay.onclick = (e) => {
      if (e.target === overlay) close();
    };
  }
}

// ─── Theme engine ───

/**
 * Time-based auto theme:
 *   06:00 – 17:59 → light (day)
 *   18:00 – 05:59 → dark (night)
 */
function timeBasedTheme(): 'light' | 'dark' {
  const hour = new Date().getHours();
  return (hour >= 6 && hour < 18) ? 'light' : 'dark';
}

// Check every 5 minutes for time transition
let _themeCheckInterval: number | null = null;

export function applyTheme(theme: string): void {
  if (theme === 'auto') {
    document.documentElement.setAttribute('data-theme', timeBasedTheme());
  } else {
    document.documentElement.setAttribute('data-theme', theme);
  }
}

export async function initTheme(): Promise<void> {
  // Periodic check for time-based auto theme
  if (!_themeCheckInterval) {
    _themeCheckInterval = setInterval(async () => {
      const config = await API.getAppConfig().catch(() => null);
      if (!config?.theme || config.theme === 'auto') {
        applyTheme('auto');
      }
    }, 5 * 60 * 1000); // every 5 minutes
  }

  // Load saved theme
  const config = await API.getAppConfig().catch(() => null);
  applyTheme(config?.theme || 'auto');
}
