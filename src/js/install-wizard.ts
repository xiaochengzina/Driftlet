/**
 * install-wizard.ts — .dskin 双击安装的引导页
 *
 * 全窗覆盖层（盖住管理器界面与标题栏），状态机四态：
 *   检查中 → 确认 → 安装中 → 完成 / 失败
 * 检查或安装失败都进入失败态，给出后端返回的原因。
 */
import API from './api';
import { t } from './i18n';
import { esc, dispName, dispDesc, $, $button } from './dom';
import { renderPermsHTML } from './perms';

/**
 * 引导页销毁回调：安装成功过则带上 skinId，否则为 null。
 * 刻意标可选——构造允许 `new InstallWizard()`，缺省走空实现。
 */
export type WizardClose = (result: { skinId: string } | null) => void;

export default class InstallWizard {
  onClose: WizardClose = () => {};
  overlay: HTMLElement | null = null;
  installedSkinId: string | null = null;
  /** 安装进行中，禁止关闭 */
  busy = false;
  /** 代际计数：防止上一次异步流程的结果落进新向导 */
  _gen = 0;

  constructor({ onClose }: { onClose?: WizardClose } = {}) {
    this.onClose = onClose || (() => {});
  }

  /** 打开引导页。已打开时直接换包重新检查（不排队）。 */
  open(packagePath: string): void {
    this._gen++;
    this.close(true);
    this.busy = false; // 旧流程已被代际计数作废，busy 不带到新向导
    this.installedSkinId = null;

    this.overlay = document.createElement('div');
    this.overlay.className = 'wizard-overlay';
    this.overlay.setAttribute('role', 'dialog');
    this.overlay.setAttribute('aria-modal', 'true');
    this.overlay.setAttribute('aria-label', t('wizard.title'));
    this.overlay.innerHTML = `
      <div class="wizard-titlebar">
        <span class="wizard-title">${t('wizard.title')}</span>
        <button class="win-btn wizard-close" title="${t('common.cancel')}">
          <svg width="10" height="10"><line x1="1" y1="1" x2="9" y2="9" stroke="currentColor" stroke-width="1.2"/><line x1="9" y1="1" x2="1" y2="9" stroke="currentColor" stroke-width="1.2"/></svg>
        </button>
      </div>
      <div class="wizard-body" id="wizard-body"></div>`;
    // 挂 document.body（同 settings overlay）：app.ts rerender()（语言切换）
    // 会重写 #app.innerHTML，挂在里面会被静默销毁，detached DOM 继续空转
    document.body.appendChild(this.overlay);

    $button('.wizard-close', this.overlay).onclick = () => this.close();
    this._inspect(packagePath);
  }

  /** 关闭并销毁。安装进行中（busy）忽略关闭请求。 */
  close(silent = false): void {
    if (!this.overlay) return;
    if (this.busy && !silent) return;
    this.overlay.remove();
    this.overlay = null;
    // 换包场景（silent）也一样：done 页装完即应刷新列表——installedSkinId
    // 非空时 onClose 不得被静默丢弃（否则刚装好的皮肤不可见直至手动刷新）
    if (this.installedSkinId || !silent) {
      this.onClose(this.installedSkinId ? { skinId: this.installedSkinId } : null);
      this.installedSkinId = null;
    }
  }

  get body(): HTMLElement | null {
    return (this.overlay ? $('#wizard-body', this.overlay) : null);
  }

  // ── 状态 1：检查中 ──
  async _inspect(packagePath: string): Promise<void> {
    const gen = this._gen;
    const fileName = packagePath.split(/[\\/]/).pop();
    this._renderStatus(t('wizard.checking'), fileName);

    try {
      const info = await API.inspectSkinPackage(packagePath);
      if (!this.overlay || gen !== this._gen) return; // 等待期间被换下/关闭
      this._renderConfirm(info, packagePath);
    } catch (err) {
      if (!this.overlay || gen !== this._gen) return;
      this._renderFailure(t('wizard.invalid'), err);
    }
  }

  // ── 状态 2：确认 ──
  _renderConfirm(info: PackageInfo, packagePath: string): void {
    const versionText = (v?: string | null) => v ? `v${esc(v)}` : t('common.noVersion');
    let heading, statusLine, action, danger = false;
    switch (info.status) {
      case 'update':
        heading = t('app.updateSkin');
        statusLine = t('wizard.statusUpdate', { installed: versionText(info.installed_version), version: versionText(info.version) });
        action = t('common.update');
        break;
      case 'reinstall':
        heading = t('app.reinstall');
        statusLine = t('wizard.statusReinstall', { version: versionText(info.version) });
        action = t('common.reinstall');
        break;
      case 'downgrade':
        heading = t('app.downgrade');
        statusLine = t('wizard.statusDowngrade', { installed: versionText(info.installed_version), version: versionText(info.version) });
        action = t('common.downgrade');
        danger = true;
        break;
      default:
        heading = t('app.installSkin');
        statusLine = t('wizard.notInstalled');
        action = t('common.install');
    }
    const note = info.status === 'new' ? ''
      : `<p class="wizard-note">${t('app.settingsKept')}</p>`;

    this.body.innerHTML = `
      <div class="wizard-card">
        <div class="wizard-pkg-icon"><svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><line x1="16.5" y1="9.4" x2="7.5" y2="4.21"/><path d="M21 16V8a2 2 0 0 0-1-1.73l-7-4a2 2 0 0 0-2 0l-7 4A2 2 0 0 0 3 8v8a2 2 0 0 0 1 1.73l7 4a2 2 0 0 0 2 0l7-4A2 2 0 0 0 21 16z"/><polyline points="3.27 6.96 12 12.01 20.73 6.96"/><line x1="12" y1="22.08" x2="12" y2="12"/></svg></div>
        <h2 class="wizard-name">${esc(dispName(info))}</h2>
        <div class="wizard-meta">
          <span>${esc(info.id)}</span>
          ${info.version ? `<span>v${esc(info.version)}</span>` : ''}
          ${info.author ? `<span>${esc(info.author)}</span>` : ''}
        </div>
        ${dispDesc(info) ? `<p class="wizard-desc">${esc(dispDesc(info))}</p>` : ''}
        ${renderPermsHTML(info.permissions, { withTitle: true })}
        ${info.requires_host_version ? `<p class="wizard-note warn">${t('wizard.hostTooOld', { version: esc(info.requires_host_version) })}</p>` : ''}
        <div class="wizard-statusline ${danger ? 'danger' : ''}">
          <span class="wsl-ico">${danger
            ? '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg>'
            : '<svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="12" y1="16" x2="12" y2="12"/><line x1="12" y1="8" x2="12.01" y2="8"/></svg>'}</span>
          <span><strong>${heading}</strong> · ${statusLine}</span>
        </div>
        ${note}
        <div class="wizard-actions">
          <button class="confirm-btn cancel" data-act="cancel">${t('common.cancel')}</button>
          <button class="confirm-btn ${danger ? 'danger' : 'primary'}" data-act="go">${action}</button>
        </div>
      </div>`;

    $('[data-act="cancel"]', this.body).onclick = () => this.close();
    $('[data-act="go"]', this.body).onclick = () => this._install(packagePath, info);
  }

  // 权限声明列表的渲染已收编为 src/js/perms.ts 单一口源
  // （引导页与配置页权限分区共用 renderPermsHTML）。

  // ── 状态 3：安装中 ──
  async _install(packagePath: string, info: PackageInfo): Promise<void> {
    const gen = this._gen;
    this.busy = true;
    this._renderStatus(t('wizard.installing'), dispName(info));

    try {
      await API.installSkinPackage(packagePath);
      if (!this.overlay || gen !== this._gen) {
        // busy 中被新双击换包强制 close：安装仍在后台完成了，走 onClose
        // 让外壳刷新皮肤列表，否则新皮肤要等手动刷新才出现。
        // 注意 busy 属于当前代际（open() 已为新向导重置），过期结果不得改动
        this.onClose({ skinId: info.id });
        return;
      }
      this.busy = false;
      this.installedSkinId = info.id;
      this._renderDone(info);
    } catch (err) {
      if (!this.overlay || gen !== this._gen) return;
      this.busy = false;
      this._renderFailure(t('wizard.installFailed'), err);
    }
  }

  // ── 状态 4：完成 ──
  _renderDone(info: PackageInfo): void {
    this.body.innerHTML = `
      <div class="wizard-card">
        <div class="wizard-result-icon success">
          <svg width="30" height="30" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
        </div>
        <h2 class="wizard-name">${t('wizard.done')}</h2>
        <p class="wizard-desc">${t('wizard.doneDesc', { name: esc(dispName(info)) })}</p>
        <div class="wizard-actions">
          <button class="confirm-btn cancel" data-act="done">${t('common.done')}</button>
          <button class="confirm-btn primary" data-act="load">${t('wizard.loadNow')}</button>
        </div>
      </div>`;

    $('[data-act="done"]', this.body).onclick = () => this.close();
    const loadBtn = $button('[data-act="load"]', this.body);
    loadBtn.onclick = async () => {
      const gen = this._gen;
      loadBtn.disabled = true;
      loadBtn.textContent = t('wizard.loading');
      try {
        await API.loadSkin(info.id);
        loadBtn.textContent = t('wizard.loaded');
        // 引导任务已完成：短暂展示成功反馈后自动关闭
        // （gen 校验：期间若被新双击换包，不去关新向导）
        setTimeout(() => { if (gen === this._gen) this.close(); }, 500);
      } catch (err) {
        // 代际守卫（与 _install 同款）：在途 loadSkin 期间用户双击换包后，
        // 失败卡片不得渲染进新向导
        if (!this.overlay || gen !== this._gen) return;
        loadBtn.disabled = false;
        loadBtn.textContent = t('wizard.loadNow');
        this._renderFailure(t('wizard.loadFailed'), err);
      }
    };
  }

  // ── 失败态（检查 / 安装 / 加载共用）──
  _renderFailure(title: string, err: unknown): void {
    if (!this.overlay) return;
    this.body.innerHTML = `
      <div class="wizard-card">
        <div class="wizard-result-icon error">
          <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><line x1="18" y1="6" x2="6" y2="18"/><line x1="6" y1="6" x2="18" y2="18"/></svg>
        </div>
        <h2 class="wizard-name">${esc(title)}</h2>
        <p class="wizard-error-text">${esc(String(err))}</p>
        <div class="wizard-actions">
          <button class="confirm-btn primary" data-act="close">${t('common.close')}</button>
        </div>
      </div>`;
    $('[data-act="close"]', this.body).onclick = () => this.close();
  }

  _renderStatus(text: string, sub?: string): void {
    if (!this.overlay) return;
    this.body.innerHTML = `
      <div class="wizard-status">
        <div class="wizard-spinner"></div>
        <p>${esc(text)}</p>
        ${sub ? `<p class="wizard-status-sub">${esc(sub)}</p>` : ''}
      </div>`;
  }
}
