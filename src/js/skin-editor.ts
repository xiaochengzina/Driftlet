/**
 * skin-editor.ts — 皮肤配置面板
 *
 * 结构：顶部为皮肤信息；schema 非空时出现「窗口 / 皮肤设置」页签。
 * 「窗口」页 = 内置配置（外观/行为/位置大小/操作）；
 * 「皮肤设置」页 = 按 skin.json settings schema 自动生成的自定义控件，
 * 每种 type 对应一个渲染/绑定分支（新增控件需同步：tools/skin-schema 的
 * SkinSettingKind 枚举（宿主与打包端共用，AGENTS.md 硬性约定 2）、
 * loader.rs 兜底、commands.rs 校验，改完重建 tools/pack-skin.exe）。
 * 皮肤可经 skin_set_setting 命令写回自己的设置值；本面板监听后端广播的
 * skin-setting-changed 事件，把对应控件原地刷新（见 _syncCustomControl）。
 */
import API from './api';
import showToast from './toast';
import { listen } from '@tauri-apps/api/event';

// 吸附间距上限：上游事实源 = src-tauri/src/window/snap.rs 的 MAX_SNAP_GAP
//（跨进程镜像——改上游常量必须同步这里）
const SNAP_GAP_MAX = 200;
// 以下上限同样是与 src-tauri/src/skin/types.rs 的跨进程镜像（改上游必须同步）：
const MAX_DIMENSION = 10000;  // MAX_DIMENSION（宽高上限，px）
const MIN_ZOOM_PCT = 50;      // MIN_ZOOM（0.5）
const MAX_ZOOM_PCT = 200;     // MAX_ZOOM（2.0）
const MIN_OPACITY_PCT = 10;   // MIN_OPACITY（0.1）
import { t } from './i18n';
import { esc, dispName, skinStatus, confirmDialog, formDialog, bindHotkeyCapture, isFormElement, $, $$, $input, $button, buttonOf } from './dom';
import type { FormElement, HotkeyBinding } from './dom';
import type { ToastType } from './toast';
import { SkinControls } from './skin-controls';
import { renderPermChipsHTML } from './perms';




/**
 * 后端 emit 到管理器的四类变更载荷（均为 commands.rs / window/factory.rs /
 * skin_api/mod.rs 里 json! 现拼，不是 Serialize 结构体，ts-rs 生成不到）：
 * 位置尺寸是逻辑像素整数，value 为任意设置值。
 */
type SkinMoved = { skinId: string; x: number; y: number };
type SkinResized = { skinId: string; width: number; height: number };
type SkinSettingChanged = { skinId: string; key: string; value: unknown };
type WindowConfigChanged = { skinId: string; key: string; value: unknown };





export default class SkinEditor {
  container: HTMLElement;
  skinId: string | null = null;
  detail: SkinDetail | null = null;
  unlistenMoved: (() => void) | null = null;
  unlistenResized: (() => void) | null = null;
  unlistenSetting: (() => void) | null = null;
  unlistenWinCfg: (() => void) | null = null;
  activeTab = 'general';
  /** 代际计数：并发 load 时只有最新一代允许落 UI（同 install-wizard.ts） */
  _gen = 0;
  /** 最近一次 load 的 (皮肤, 时刻)——事件侧据此去重（见 app.ts onLoadStateChange） */
  _lastLoadAt: { id: string; ts: number } | null = null;
  systemFonts: string[] | null = null;
  gpuAdapters: GpuAdapterItem[] | null = null;
  printers: PrinterItem[] | null = null;
  _skinHotkeyCapture: HotkeyBinding | null = null;
  /** 皮肤设置页控件层（渲染 + 绑定），见 skin-controls.ts */
  controls = new SkinControls(this);

  constructor(container: HTMLElement) {
    this.container = container;
  }

  async load(skinId: string): Promise<void> {
    const gen = ++this._gen;
    // 加载时间戳（2026-09 全库审查 F5）：编辑器按钮成功分支直调 load 后，
    // 后端 skin-loaded/unloaded 事件经 app.ts onLoadStateChange 会再灌一次
    // ——事件侧按 (skinId, ts) 去重，刚 load 过的皮肤不重复整页重建
    this._lastLoadAt = { id: skinId, ts: Date.now() };

    // Unlisten previous skin if any
    if (this.unlistenMoved) {
      this.unlistenMoved();
      this.unlistenMoved = null;
    }
    if (this.unlistenResized) {
      this.unlistenResized();
      this.unlistenResized = null;
    }
    if (this.unlistenSetting) {
      this.unlistenSetting();
      this.unlistenSetting = null;
    }
    // window-config-changed 的句柄同样必须在重进前摘除——:194 会直接覆写
    // this.unlistenWinCfg，漏摘 = 每次 load 泄漏一个监听器（审查 A-5）
    if (this.unlistenWinCfg) {
      this.unlistenWinCfg();
      this.unlistenWinCfg = null;
    }

    // 切换皮肤时回到「窗口」页；同皮肤刷新 = 数据回灌，不播入场动画（防闪）
    const skinChanged = skinId !== this.skinId;
    if (skinChanged) this.activeTab = 'general';
    this.skinId = skinId;
    // 先取到局部变量，过代际校验后再写 this.detail：
    // 防止过期一代把旧皮肤的 detail 留在新 skinId 下
    let detail;
    try {
      detail = await API.getSkinDetail(skinId);
    } catch (err) {
      if (gen !== this._gen) return;
      this.detail = null; // 失败不落旧数据：render() 会走 clear()
      this.container.innerHTML = `<div class="panel-empty">${t('common.loadFailed')}${esc(String(err))}</div>`;
      return;
    }
    if (gen !== this._gen) return;
    this.detail = detail;
    // font 控件需要系统字体列表
    const schema = this.detail.settings_schema || [];
    if (schema.some(d => d.type === 'font')) {
      try {
        const fonts = await API.listSystemFonts();
        if (gen !== this._gen) return;
        this.systemFonts = fonts;
      } catch {
        // 失败也要过代际校验：旧代际的失败不得把新一代的 systemFonts 清成 []
        if (gen !== this._gen) return;
        this.systemFonts = [];
      }
    } else {
      this.systemFonts = null;
    }
    // gpu_adapter 控件需要本机 GPU 适配器清单（同字体模式：代际校验防旧代际覆盖）
    if (schema.some(d => d.type === 'gpu_adapter')) {
      try {
        const adapters = await API.listGpuAdapters();
        if (gen !== this._gen) return;
        this.gpuAdapters = adapters;
      } catch {
        if (gen !== this._gen) return;
        this.gpuAdapters = [];
      }
    } else {
      this.gpuAdapters = null;
    }
    // printer 控件需要本机打印机清单（同 GPU 模式：代际校验防旧代际覆盖）
    if (schema.some(d => d.type === 'printer')) {
      try {
        const printers = await API.listPrinters();
        if (gen !== this._gen) return;
        this.printers = printers;
      } catch {
        if (gen !== this._gen) return;
        this.printers = [];
      }
    } else {
      this.printers = null;
    }
    this.render(skinChanged);

    // Listen for position updates when the user drags the skin window.
    // The backend already persists the position on every Moved event
    // (debounced) — here we only refresh the X/Y inputs.
    // 每个 await listen 后都要过代际校验：过期一代拿到的解绑句柄立即调用，
    // 不得赋给 this.unlisten*——否则会被新一代覆盖，监听器永久泄漏。
    // listen 本身失败（IPC 异常）不得让 load 整体 reject：监听器缺失仅
    // 损失实时刷新，页面照常可用
    let unlistenMoved: (() => void) | null = null;
    try {
      unlistenMoved = await listen<SkinMoved>('skin-moved', (event) => {
        const { skinId: movedId, x, y } = event.payload;
        if (movedId === this.skinId) {
          this._updatePositionDisplay(x, y);
        }
      });
    } catch { /* 监听注册失败不阻断 */ }
    if (unlistenMoved) {
      if (gen !== this._gen) { unlistenMoved(); return; }
      this.unlistenMoved = unlistenMoved;
    }

    // Border-drag resize: backend persists (debounced) — refresh W/H inputs.
    let unlistenResized: (() => void) | null = null;
    try {
      unlistenResized = await listen<SkinResized>('skin-resized', (event) => {
        const { skinId: resizedId, width, height } = event.payload;
        if (resizedId === this.skinId) {
          this._updateSizeDisplay(width, height);
        }
      });
    } catch { /* 监听注册失败不阻断 */ }
    if (unlistenResized) {
      if (gen !== this._gen) { unlistenResized(); return; }
      this.unlistenResized = unlistenResized;
    }

    // Skin-originated setting writes (skin_set_setting): backend persists —
    // here we only refresh the affected control in the open custom page.
    let unlistenSetting: (() => void) | null = null;
    try {
      unlistenSetting = await listen<SkinSettingChanged>('skin-setting-changed', (event) => {
        const { skinId, key, value } = event.payload;
        if (skinId !== this.skinId || !this.detail) return;
        (this.detail.settings_values = this.detail.settings_values || {})[key] = value;
        this.controls.syncCustom(key, value);
      });
    } catch { /* 监听注册失败不阻断 */ }
    if (unlistenSetting) {
      if (gen !== this._gen) { unlistenSetting(); return; }
      this.unlistenSetting = unlistenSetting;
    }

    // 窗口属性变更广播（window-config-changed）：右键菜单快捷开关、皮肤自控
    // （skin_set_window_config）、面板回显同走后端单一汇聚点——打开中的编辑器
    // 实时同步，避免「实际状态 vs 面板显示」脱节。拖拽/边框缩放的位置尺寸走
    // 上面的 skin-moved/skin-resized，不经此通道。
    let unlistenWinCfg: (() => void) | null = null;
    try {
      unlistenWinCfg = await listen<WindowConfigChanged>('window-config-changed', (event) => {
        const { skinId, key, value } = event.payload || {};
        if (skinId !== this.skinId || !this.detail) return;
        this._syncWindowControl(key, value);
      });
    } catch { /* 监听注册失败不阻断 */ }
    if (unlistenWinCfg) {
      if (gen !== this._gen) { unlistenWinCfg(); return; }
      this.unlistenWinCfg = unlistenWinCfg;
    }
  }

  clear(): void {
    this._gen++; // 作废进行中的 load：其 await 返回后不得再落 UI
    this.skinId = null;
    this.detail = null;
    this.activeTab = 'general';
    if (this.unlistenMoved) {
      this.unlistenMoved();
      this.unlistenMoved = null;
    }
    if (this.unlistenResized) {
      this.unlistenResized();
      this.unlistenResized = null;
    }
    if (this.unlistenSetting) {
      this.unlistenSetting();
      this.unlistenSetting = null;
    }
    if (this.unlistenWinCfg) {
      this.unlistenWinCfg();
      this.unlistenWinCfg = null;
    }
    // 录制中的皮肤热键捕获一并摘除（bindHotkeyCapture 头注契约：宿主销毁/
    // 重绘/防叠开前必须 unbind——否则 window 级 capture 监听残留劫持键盘，
    // 2026-09 全库审查 F4：录制中删除皮肤后任意按键曾触发凭空保存 toast）
    this._skinHotkeyCapture?.unbind();
    this._skinHotkeyCapture = null;
    this.container.innerHTML = `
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
      </div>`;
  }

  // Update X/Y fields in the config panel without re-rendering
  _updatePositionDisplay(x: number, y: number): void {
    const elX = $input('#cfg-posx', this.container);
    const elY = $input('#cfg-posy', this.container);
    // 焦点保护：用户正在编辑该输入框时不冲掉进行中的内容
    if (elX && document.activeElement !== elX) elX.value = String(x);
    if (elY && document.activeElement !== elY) elY.value = String(y);
  }

  // Update W/H fields in the config panel without re-rendering
  _updateSizeDisplay(width: number, height: number): void {
    const elW = $input('#cfg-width', this.container);
    const elH = $input('#cfg-height', this.container);
    if (elW && document.activeElement !== elW) elW.value = String(width);
    if (elH && document.activeElement !== elH) elH.value = String(height);
  }

  // Reflect a window-property change (context menu / skin self-control
  // skin_set_window_config / panel echo — all funnel through the backend's
  // single "window-config-changed" broadcast) in the open editor, in place.
  // detail.config is always updated so a later full re-render shows the fresh
  // state; controls the user is currently editing keep their local content
  // (focus protection, same idiom as _updatePositionDisplay).
  _syncWindowControl(key: string, value: unknown): void {
    const cfg = this.detail.config;
    const unfocused = (el: Element | null): el is FormElement => !!el && isFormElement(el) && document.activeElement !== el;
    const setCheck = (sel: string, on: unknown) => { const el = $input(sel, this.container); if (el) el.checked = !!on; };
    switch (key) {
      case 'opacity': {
        const num = Number(value);
        cfg.opacity = num;
        const pct = Math.round(num * 100);
        const slider = $input('#cfg-opacity', this.container);
        if (unfocused(slider)) slider.value = String(pct);
        const label = $('#opacity-val', this.container);
        if (label) label.textContent = pct + '%';
        break;
      }
      case 'placement': {
        cfg.always_on_top = value === 'top';
        cfg.on_desktop = value === 'desktop';
        const top = $('#cfg-place-top', this.container);
        if (top) top.classList.toggle('active', value === 'top');
        const desk = $('#cfg-place-desktop', this.container);
        if (desk) desk.classList.toggle('active', value === 'desktop');
        break;
      }
      case 'click_through':
        cfg.click_through = value === true;
        setCheck('#cfg-clickthrough', value);
        break;
      case 'position_locked':
        cfg.position_locked = value === true;
        setCheck('#cfg-locked', value);
        break;
      case 'resizable':
        cfg.resizable = value === true;
        setCheck('#cfg-resizable', value);
        break;
      case 'zoom': {
        const num = Number(value);
        cfg.zoom = num;
        const pct = Math.round(num * 100);
        const slider = $input('#cfg-zoom', this.container);
        if (unfocused(slider)) slider.value = String(pct);
        const label = $('#zoom-val', this.container);
        if (label) label.textContent = pct + '%';
        break;
      }
      case 'edge_snap': {
        const on = value === true;
        cfg.edge_snap = on;
        setCheck('#cfg-edgesnap', value);
        // 间距输入框的可用态跟随开关（与渲染期口径一致：未加载或关 = 禁用）
        const gap = $input('#cfg-snapgap', this.container);
        if (gap) gap.disabled = !this.detail.loaded || !on;
        break;
      }
      case 'snap_gap': {
        const num = Number(value);
        cfg.snap_gap = num;
        const el = $input('#cfg-snapgap', this.container);
        if (unfocused(el)) el.value = String(num);
        break;
      }
      // position / size 的 value 是对象，形状由 commands.rs 的 json! 写定
      //（{x,y} / {width,height}）——这里是一次边界读取，读出的仍是数字
      case 'position': {
        const p = (value ?? {}) as { x?: number; y?: number };
        const x = Number(p.x ?? 0);
        const y = Number(p.y ?? 0);
        cfg.x = x;
        cfg.y = y;
        this._updatePositionDisplay(x, y);
        break;
      }
      case 'size': {
        const sz = (value ?? {}) as { width?: number; height?: number };
        const width = Number(sz.width ?? 0);
        const height = Number(sz.height ?? 0);
        cfg.width = width;
        cfg.height = height;
        this._updateSizeDisplay(width, height);
        break;
      }
      default:
        break; // 未知键：detail 已是最新数据源的事实在下次整灌时生效
    }
  }


  // animate 仅用于换肤/首次展示：同皮肤的数据回灌（开关、层级切换、
  // 后端事件同步）传 false 跳过入场动画，否则面板每次都闪一遍淡入
  render(animate = false): void {
    if (!this.detail) return this.clear();

    const d = this.detail;
    const cfg = d.config;
    const hasCustom = (d.settings_schema || []).length > 0;
    const opacityPct = Math.round((cfg.opacity || 1) * 100);
    const generalHidden = hasCustom && this.activeTab !== 'general';
    const customHidden = this.activeTab !== 'custom';
    const st = skinStatus(d);

    this.container.innerHTML = `
      <div class="config-panel" ${animate ? '' : 'style="animation:none"'}>
        <div class="cfg-header">
          <div class="cfg-header-main">
            <h2>${esc(dispName(d))}</h2>
            <div class="subtitle">${[d.author ? t('editor.byAuthor') + esc(d.author) : '', d.version ? `v${esc(d.version)}` : ''].filter(Boolean).join(' · ')}</div>
            <!-- 权限名称胶囊（perms.ts 单一口源）：只列名称，颜色分级 -->
            ${renderPermChipsHTML(d.permissions)}
            ${(d.origin_name || d.origin) ? `<div class="copy-origin">${t('editor.copyOrigin', { name: esc(d.origin_name || (d.origin || '').split('@')[0]) })}${d.origin_update ? ` · <span class="copy-origin-update">${t('editor.copyOriginUpdate', { version: esc(d.origin_update) })}</span>` : ''}</div>` : ''}
          </div>
          <span class="status-badge ${st.cls}"><span class="status-dot"></span>${t(st.textKey)}</span>
        </div>

        ${hasCustom ? `
        <div class="cfg-tabs">
          <button class="cfg-tab ${this.activeTab === 'general' ? 'active' : ''}" data-tab="general">${t('editor.tabWindow')}</button>
          <button class="cfg-tab ${this.activeTab === 'custom' ? 'active' : ''}" data-tab="custom">${t('editor.tabSkin')}</button>
        </div>` : ''}

        <div class="config-page" data-page="general" ${generalHidden ? 'style="display:none"' : ''}>
        <!-- 外观 -->
        <div class="config-section">
          <h3>${t('editor.appearance')}<span class="sec-en">APPEARANCE</span></h3>
          <div class="slider-row">
            <div class="slider-label">
              <span>${t('editor.opacity')}</span>
              <span class="slider-value" id="opacity-val">${opacityPct}%</span>
            </div>
            <input type="range" class="range-slider" id="cfg-opacity"
              min="${MIN_OPACITY_PCT}" max="100" value="${opacityPct}"
              ${!d.loaded ? 'disabled' : ''}>
          </div>
        </div>

        <!-- 行为 -->
        <div class="config-section">
          <h3>${t('editor.behavior')}<span class="sec-en">BEHAVIOR</span></h3>
          <div class="form-row">
            <div>
              <label>${t('editor.placement')}</label>
              <span class="hint">${t('editor.placementHint')}</span>
            </div>
            <div class="theme-options">
              <button class="theme-btn ${cfg.always_on_top ? 'active' : ''}" id="cfg-place-top"
                ${!d.loaded ? 'disabled' : ''}>${t('editor.placeTop')}</button>
              <button class="theme-btn ${cfg.on_desktop ? 'active' : ''}" id="cfg-place-desktop"
                ${!d.loaded ? 'disabled' : ''}>${t('editor.placeDesktop')}</button>
            </div>
          </div>

          <div class="form-row">
            <div>
              <label>${t('editor.lockPosition')}</label>
              <span class="hint">${t('editor.lockPositionHint')}</span>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-locked"
                ${cfg.position_locked ? 'checked' : ''}
                ${!d.loaded ? 'disabled' : ''}>
              <span class="slider"></span>
            </label>
          </div>

          <div class="form-row">
            <div>
              <label>${t('editor.clickThrough')}</label>
              <span class="hint">${t('editor.clickThroughHint')}</span>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-clickthrough"
                ${cfg.click_through ? 'checked' : ''}
                ${!d.loaded ? 'disabled' : ''}>
              <span class="slider"></span>
            </label>
          </div>

          <!-- 皮肤专属显隐热键：配置型设置（随皮肤存 skin_settings），
               注册表常驻、未加载时按下本就无效果——但录制钮随未加载禁用：
               给没运行的皮肤配热键没有即配即验的反馈，易配完即忘 -->
          <div class="form-row">
            <div>
              <label>${t('editor.hotkeyLabel')}</label>
              <span class="hint">${t('editor.hotkeyHint')}</span>
            </div>
            <div class="btn-cluster">
              <button class="action-btn hotkey-btn" id="cfg-skin-hotkey" ${!d.loaded ? 'disabled' : ''}>${esc(cfg.hotkey || '') || t('settings.hotkeyNone')}</button>
            </div>
          </div>
        </div>

        <!-- 位置和大小 -->
        <div class="config-section">
          <h3>${t('editor.geometry')}<span class="sec-en">GEOMETRY</span></h3>
          <div class="form-row">
            <div><label>${t('editor.position')}</label></div>
            <div class="num-inputs">
              <label>X <input type="number" id="cfg-posx"
                value="${cfg.x ?? 100}" ${!d.loaded ? 'disabled' : ''}></label>
              <label>Y <input type="number" id="cfg-posy"
                value="${cfg.y ?? 100}" ${!d.loaded ? 'disabled' : ''}></label>
            </div>
          </div>
          <div class="form-row">
            <div><label>${t('editor.size')}</label></div>
            <div class="num-inputs">
              <label>${t('editor.width')} <input type="number" id="cfg-width"
                value="${cfg.width}" min="1" max="${MAX_DIMENSION}"
                ${!d.loaded ? 'disabled' : ''}></label>
              <label>${t('editor.height')} <input type="number" id="cfg-height"
                value="${cfg.height}" min="1" max="${MAX_DIMENSION}"
                ${!d.loaded ? 'disabled' : ''}></label>
            </div>
          </div>

          <div class="form-row">
            <div>
              <label>${t('editor.resizable')}</label>
              <span class="hint">${t('editor.resizableHint')}</span>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-resizable"
                ${cfg.resizable ? 'checked' : ''}
                ${!d.loaded ? 'disabled' : ''}>
              <span class="slider"></span>
            </label>
          </div>

          <div class="slider-row">
            <div class="slider-label">
              <span>${t('editor.zoom')}</span>
              <span class="slider-value" id="zoom-val">${Math.round((cfg.zoom ?? 1) * 100)}%</span>
            </div>
            <span class="hint cfg-slider-hint">${t('editor.zoomHint')}</span>
            <input type="range" class="range-slider" id="cfg-zoom"
              min="${MIN_ZOOM_PCT}" max="${MAX_ZOOM_PCT}" step="5"
              value="${Math.round((cfg.zoom ?? 1) * 100)}"
              ${!d.loaded ? 'disabled' : ''}>
          </div>

          <div class="form-row">
            <div>
              <label>${t('editor.edgeSnap')}</label>
              <span class="hint">${t('editor.edgeSnapHint')}</span>
            </div>
            <label class="toggle">
              <input type="checkbox" id="cfg-edgesnap"
                ${cfg.edge_snap ? 'checked' : ''}
                ${!d.loaded ? 'disabled' : ''}>
              <span class="slider"></span>
            </label>
          </div>

          <div class="form-row">
            <div>
              <label>${t('editor.snapGap')}</label>
              <span class="hint">${t('editor.snapGapHint')}</span>
            </div>
            <div class="num-inputs">
              <!-- 单位后缀内嵌输入框右缘（与输入框是一个控件整体） -->
              <span class="num-suffix"><input type="number" id="cfg-snapgap"
                value="${cfg.snap_gap ?? 0}" min="0" max="${SNAP_GAP_MAX}"
                ${!d.loaded || !cfg.edge_snap ? 'disabled' : ''}><span class="suffix">px</span></span>
            </div>
          </div>
        </div>

        <!-- 操作：按语义分行——状态 / 维护 / 危险
             （旧版按钮平铺堆叠是被否的形态，勿回退） -->
        <div class="config-section">
          <h3>${t('editor.actions')}<span class="sec-en">ACTIONS</span></h3>
          <div class="action-group">
            <div class="action-row">
              ${d.loaded
                ? `<button class="action-btn" id="btn-unload">${t('editor.unloadSkin')}</button>`
                : `<button class="action-btn primary" id="btn-load">${t('editor.loadSkin')}</button>`
              }
              <!-- 显隐切换钮：与卸载同一坑位逻辑（当前状态取反），
                   skins-visibility-changed 事件路径重灌编辑器后标签自翻 -->
              ${d.loaded ? `<button class="action-btn" id="btn-toggle-visibility">${d.hidden ? t('editor.showSkin') : t('editor.hideSkin')}</button>` : ''}
              <!-- 冻结/解冻（运行时动作，不持久化）：标签随冻结态翻转；
                   后端经 sync_tray_toggle_item 发 skins-visibility-changed，
                   编辑器重灌后标签自翻（与显隐钮同一路径） -->
              ${d.loaded ? `<button class="action-btn" id="btn-freeze">${d.frozen ? t('editor.unfreeze') : t('editor.freeze')}</button>` : ''}
            </div>
            <div class="action-row">
              ${d.loaded ? `<button class="action-btn" id="btn-reload">${t('editor.reload')}</button>` : ''}
              ${d.loaded ? `<button class="action-btn" id="btn-capture">${t('editor.capture')}</button>` : ''}
              ${d.loaded ? `<button class="action-btn" id="btn-onscreen">${t('editor.bringOnscreen')}</button>` : ''}
              <button class="action-btn" id="btn-openfolder">${t('editor.openFolder')}</button>
              <button class="action-btn" id="btn-package">${t('editor.packageSkin')}</button>
              ${!d.loaded ? `<button class="action-btn" id="btn-duplicate">${t('editor.duplicate')}</button>` : ''}
              ${d.origin ? `<span class="sync-btn-wrap" title="${!d.origin_update ? t('editor.syncSourceUpToDate') : d.loaded ? t('list.unloadBeforeDelete') : ''}"><button class="action-btn" id="btn-sync-source" ${!d.origin_update || d.loaded ? 'disabled' : ''}>${t('editor.syncSource')}</button></span>` : ''}
            </div>
            <div class="action-row danger-row">
              <button class="action-btn danger" id="btn-reset">${t('editor.resetData')}</button>
              ${!d.loaded ? `<button class="action-btn danger" id="btn-delete">${t('common.deleteSkin')}</button>` : ''}
            </div>
          </div>
        </div>
        </div>

        ${hasCustom ? `
        <div class="config-page" data-page="custom" ${customHidden ? 'style="display:none"' : ''}>
          <!-- 未加载时禁用整页控件：fieldset[disabled] 使内部所有表单控件不可交互（鼠标与键盘） -->
          <fieldset class="cfg-fieldset" ${d.loaded ? '' : 'disabled'}>
            ${this.controls.renderCustomSettings()}
          </fieldset>
        </div>` : ''}
      </div>`;

    // 换皮回顶（不停留在上一皮肤的滚动深度）；同皮肤数据回灌时滚动容器
    // （.main-panel）未被替换，滚动位置天然保持
    if (animate) this.container.scrollTop = 0;

    this.bindEvents();
  }






  bindEvents(): void {
    // 页签
    $$('.cfg-tab', this.container).forEach(btn => {
      btn.addEventListener('click', () => {
        this.activeTab = btn.dataset.tab;
        $$('.cfg-tab', this.container).forEach(b =>
          b.classList.toggle('active', b === btn));
        $$('.config-page', this.container).forEach(page =>
          page.style.display = page.dataset.page === this.activeTab ? '' : 'none');
      });
    });

    // 不透明度滑块：拖动中只更新显示，松手才保存；成功静默（值已可见），仅失败提示
    const opacitySlider = $input('#cfg-opacity', this.container);
    const opacityVal = $('#opacity-val', this.container);
    opacitySlider?.addEventListener('input', () => {
      opacityVal.textContent = opacitySlider.value + '%';
    });
    opacitySlider?.addEventListener('change', () => {
      const val = parseInt(opacitySlider.value) / 100;
      API.setOpacity(this.skinId, val)
        .catch(err => this.showToast(String(err), 'error'));
    });

    // 窗口放置双态（置顶/正常）：分段按钮二选一，后端两个方向都是原位
    // 翻转（不重建窗口、不打断皮肤运行时状态），也不发 loaded/unloaded
    // 事件。成功就地把选中态迁到被点按钮（整页 load 会重播面板入场动画，
    // 肉眼可见的闪；点当前档位也由此变纯 no-op）；失败才整页 load 回滚
    //（防停在非法态）。成功静默：选中态迁移即是反馈
    const bindPlacement = (id: string, placement: string) => {
      const btn = $button(id, this.container);
      if (!btn) return;
      btn.onclick = () => {
        API.setPlacement(this.skinId, placement)
          .then(() => {
            $$('#cfg-place-top, #cfg-place-desktop', this.container)
              .forEach(b => b.classList.toggle('active', b === btn));
          })
          .catch(err => {
            this.showToast(String(err), 'error');
            this.load(this.skinId);
          });
      };
    };
    bindPlacement('#cfg-place-top', 'top');
    bindPlacement('#cfg-place-desktop', 'desktop');

    // 禁止拖动：开关态迁移即是反馈，成功静默
    this.bindToggle('cfg-locked', (on) => {
      API.setPositionLocked(this.skinId, on)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 鼠标穿透：开启时保留提示（皮肤将失去交互，需知会用户），关闭静默
    this.bindToggle('cfg-clickthrough', (on) => {
      API.setClickThrough(this.skinId, on)
        .then(() => { if (on) this.showToast(t('editor.clickThroughOn'), 'info'); })
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 拖拽调整大小
    this.bindToggle('cfg-resizable', (on) => {
      API.setResizable(this.skinId, on)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 缩放比例滑块：拖动中只更新显示，松手才保存（同不透明度）
    const zoomSlider = $input('#cfg-zoom', this.container);
    const zoomVal = $('#zoom-val', this.container);
    zoomSlider?.addEventListener('input', () => {
      zoomVal.textContent = zoomSlider.value + '%';
    });
    zoomSlider?.addEventListener('change', () => {
      const val = parseInt(zoomSlider.value) / 100;
      API.setZoom(this.skinId, val)
        .catch(err => this.showToast(String(err), 'error'));
    });

    // 边缘吸附：开关切换时间距输入框随之启停
    this.bindToggle('cfg-edgesnap', (on) => {
      API.setEdgeSnap(this.skinId, on)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
      const gapInput = $input('#cfg-snapgap', this.container);
      if (gapInput) gapInput.disabled = !on;
    });

    // 吸附间距
    const snapGapInput = $input('#cfg-snapgap', this.container);
    snapGapInput?.addEventListener('change', () => {
      const gap = parseInt(snapGapInput.value);
      if (Number.isNaN(gap)) return;
      const clamped = Math.max(0, Math.min(SNAP_GAP_MAX, gap));
      snapGapInput.value = String(clamped);
      API.setSnapGap(this.skinId, clamped)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 位置
    this.bindNumInput('cfg-posx', 'cfg-posy', (x, y) => {
      API.setPosition(this.skinId, x, y)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 大小
    this.bindNumInput('cfg-width', 'cfg-height', (w, h) => {
      API.setSize(this.skinId, w, h)
        .catch(err => {
          this.showToast(String(err), 'error');
          this.load(this.skinId);
        });
    });

    // 操作按钮 — also refresh the skin list so button states stay in sync
    // 点击即禁用按钮防连点并发；成功后整页 load 重建按钮，仅失败需恢复
    $button('#btn-load', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      try {
        await API.loadSkin(this.skinId);
        this.showToast(t('common.skinLoaded'), 'success');
        await this.load(this.skinId);
        await window.__app?.skinList?.refresh();
      } catch (err) {
        btn.disabled = false;
        this.showToast(String(err), 'error');
      }
    });
    $button('#btn-unload', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      try {
        await API.unloadSkin(this.skinId);
        this.showToast(t('common.skinUnloaded'), 'info');
        await this.load(this.skinId);
        await window.__app?.skinList?.refresh();
      } catch (err) {
        btn.disabled = false;
        this.showToast(String(err), 'error');
      }
    });
    // 显隐切换：目标隐藏态 = 当前 hidden 取反；命令参数是 visible
    //（= 目标隐藏态再取反——两个语义别搅混，曾在此写反成双向 no-op）。
    // 编辑器重灌走后端 skins-visibility-changed 事件路径（app.ts 统一监听）
    $button('#btn-toggle-visibility', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      const nextHidden = !this.detail.hidden;
      try {
        await API.setSkinVisibility(this.skinId, !nextHidden);
        this.showToast(t(nextHidden ? 'editor.skinHidden' : 'editor.skinShown'), 'info');
      } catch (err) {
        btn.disabled = false;
        this.showToast(String(err), 'error');
      }
    });

    // 冻结/解冻（运行时动作）：目标态 = 当前冻结态（手动 ∪ 专注模式）取反。
    // 用户解冻优先——后端 set_skin_frozen(false) 会连专注模式集合一并清除，
    // 5s 环 / show 漏斗不会再把这张皮肤冻回去。后端 set_skin_frozen
    // 走 sync_tray_toggle_item 漏斗，连带发 skins-visibility-changed——编辑器
    // 重灌后按钮标签与页眉「已冻结」徽标一起翻新（与显隐钮同路径，成功不手动
    // 复位按钮，避免与重灌竞态）
    $button('#btn-freeze', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      const next = !this.detail.frozen;
      try {
        await API.setSkinFrozen(this.skinId, next);
        this.showToast(t(next ? 'editor.frozenOn' : 'editor.frozenOff'), 'info');
      } catch (err) {
        btn.disabled = false;
        this.showToast(String(err), 'error');
      }
    });

    // 皮肤专属显隐热键录制（dom.ts 共享件，与设置页全局热键同交互）。
    // 失败（组合冲突/被占用）toast 且显示态回滚；render 重绘前必须摘除
    // 上一代的录制监听（每次 render 都换按钮元素，但 window 级监听要
    // 显式 unbind——与设置页防叠开同纪律）
    const skinHotkeyBtn = $button('#cfg-skin-hotkey', this.container);
    if (skinHotkeyBtn) {
      const renderHotkey = () => {
        skinHotkeyBtn.textContent = this.detail?.config?.hotkey || t('settings.hotkeyNone');
      };
      this._skinHotkeyCapture?.unbind();
      this._skinHotkeyCapture = bindHotkeyCapture(skinHotkeyBtn, {
        recordingText: t('settings.hotkeyRecording'),
        onSave: async (combo) => {
          try {
            await API.setSkinHotkey(this.skinId, combo);
            if (this.detail?.config) this.detail.config.hotkey = combo;
            this.showToast(t('settings.hotkeySaved'), 'success');
          } catch (err) {
            this.showToast(String(err), 'error');
          }
          renderHotkey();
        },
      });
    }
    $button('#btn-reload', this.container)?.addEventListener('click', async (e) => {
      // 防连点（与 load/unload 按钮同款约定）；e.currentTarget 在 await
      // 之后会被置 null，必须先捕获
      const btn = buttonOf(e);
      btn.disabled = true;
      try {
        await API.reloadSkin(this.skinId);
        this.showToast(t('editor.reloaded'), 'success');
        await this.load(this.skinId);
        await window.__app?.skinList?.refresh();
      } catch (err) {
        this.showToast(String(err), 'error');
        btn.disabled = false;
      }
    });
    $button('#btn-capture', this.container)?.addEventListener('click', async (e) => {
      // 防连点（同款约定）：两路并发截图会交错写同一 preview.png
      //（后端另有 tmp+rename 兜底，2026-09 审查 F4）
      const btn = buttonOf(e);
      btn.disabled = true;
      this.showToast(t('editor.capturing'), 'info');
      try {
        await API.capturePreview(this.skinId);
        this.showToast(t('editor.captureSaved'), 'success');
        // Refresh skin list to show the new preview thumbnail
        if (window.__app?.skinList) {
          window.__app.skinList.bumpPreview(this.skinId);
          await window.__app.skinList.refresh();
        }
        btn.disabled = false;
      } catch (err) {
        this.showToast(t('editor.captureFailed') + String(err), 'error');
        btn.disabled = false;
      }
    });
    $button('#btn-onscreen', this.container)?.addEventListener('click', () => {
      API.bringOnscreen(this.skinId)
        .then((moved) => this.showToast(t(moved ? 'editor.broughtBack' : 'editor.alreadyOnscreen'), moved ? 'success' : 'info'))
        .catch(err => this.showToast(String(err), 'error'));
    });
    $button('#btn-openfolder', this.container)?.addEventListener('click', () => {
      API.openSkinFolder(this.skinId)
        .then(() => this.showToast(t('app.folderOpened'), 'success'))
        .catch(err => this.showToast(String(err), 'error'));
    });
    // 打包 .dskin：先弹窗确认皮肤信息（名称/作者/版本可改，**只写进导出的包，
    // 不动本机已安装的皮肤**），确定后才出系统保存框；任一步取消都静默返回。
    // 只把真正改过的字段发给后端：原样回传会让包内 skin.json 被重新序列化
    // （键序/缩进变化），而打包抽查是按逐文件哈希对拍的，不该有无谓 diff。
    $button('#btn-package', this.container)?.addEventListener('click', () => {
      const d = this.detail;
      if (!d) return;
      const base = {
        nameZh: d.name_zh ?? '',
        nameEn: d.name_en ?? '',
        author: d.author ?? '',
        version: d.version ?? '',
      };
      formDialog({
        title: t('editor.packageTitle'),
        hint: t('editor.packageHint'),
        confirmText: t('editor.packageNext'),
        fields: [
          { key: 'id', label: t('editor.fieldId'), value: d.id, readonly: true },
          { key: 'nameZh', label: t('editor.fieldNameZh'), value: base.nameZh },
          { key: 'nameEn', label: t('editor.fieldNameEn'), value: base.nameEn },
          { key: 'author', label: t('editor.fieldAuthor'), value: base.author },
          { key: 'version', label: t('editor.fieldVersion'), value: base.version },
        ],
        onConfirm: async (v) => {
          const changed: Record<string, string> = {};
          for (const k of Object.keys(base) as (keyof typeof base)[]) {
            if (v[k] !== undefined && v[k] !== base[k]) {
              changed[k as string] = v[k];
            }
          }
          try {
            const out = await API.packageSkin(
              this.skinId, Object.keys(changed).length ? changed : undefined);
            if (out) this.showToast(t('editor.packagedTo', { path: out }), 'success');
          } catch (err) {
            this.showToast(String(err), 'error');
          }
        },
      });
    });
    // 创建副本（皮肤多开，仅未加载时渲染此按钮）：后端克隆为新 id + 新名
    // 的独立皮肤并返回其 SkinInfo；成功后刷新列表并选中副本（配置页随
    // onSelect 联动切到副本——用户接着就能调整它的独立设置）
    $button('#btn-duplicate', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      try {
        const copy = await API.duplicateSkin(this.skinId);
        this.showToast(t('editor.duplicated', { name: dispName(copy) || copy.id }), 'success');
        await window.__app?.skinList?.refresh();
        window.__app?.skinList?.select(copy.id);
      } catch (err) {
        // 后端错误已是完整本地化句子（先卸载/IO 失败），直接透传
        this.showToast(String(err), 'error');
      } finally {
        if (btn.isConnected) btn.disabled = false;
      }
    });

    // 从源同步副本（origin 存在且源版本更新且未加载才可点）：源文件夹
    // 重放副本内容，设置值与窗口配置保留；成功后整页与列表重灌
    //（预览图/版本经 skin-list 的版本变化检测自动 bust 缓存）
    $button('#btn-sync-source', this.container)?.addEventListener('click', async (e) => {
      const btn = buttonOf(e);
      btn.disabled = true;
      try {
        const version = await API.syncSkinCopy(this.skinId);
        this.showToast(t('editor.syncedFromSource', { version }), 'success');
        await this.load(this.skinId);
        await window.__app?.skinList?.refresh();
      } catch (err) {
        btn.disabled = false;
        this.showToast(String(err), 'error');
      }
    });
    $button('#btn-reset', this.container)?.addEventListener('click', () => {
      this.confirmReset();
    });
    // 删除皮肤（仅未加载时渲染此按钮）：复用皮肤列表的确认弹窗与删除流程，
    // 列表刷新、选中清空（→ 本配置页 clear）都在其回调里联动完成
    $button('#btn-delete', this.container)?.addEventListener('click', () => {
      window.__app?.skinList?.confirmDelete(this.skinId, dispName(this.detail) || this.skinId);
    });

    this.controls.bindCustomSettings();
  }

  // 重置数据：清除该皮肤的全部持久化配置（「窗口」页与「皮肤设置」页），
  // 恢复 skin.json 默认值；皮肤已加载时后端会连带重载使其立即生效。
  confirmReset(): void {
    confirmDialog({
      title: t('editor.confirmResetTitle'),
      bodyHtml: t('editor.confirmResetBody', { name: `<strong>"${esc(dispName(this.detail) || this.skinId)}"</strong>` }),
      hint: t('editor.confirmResetHint'),
      confirmText: t('common.reset'),
      danger: true,
      onConfirm: async () => {
        try {
          await API.resetSkinConfig(this.skinId);
          this.showToast(t('editor.resetDone'), 'success');
          await this.load(this.skinId);
          await window.__app?.skinList?.refresh();
        } catch (err) {
          this.showToast(t('editor.resetFailed') + String(err), 'error');
        }
      },
    });
  }

  bindToggle(id: string, onChange: (checked: boolean) => void): void {
    // 调用点传入的 id 全是 <input type=checkbox> 开关（cfg-locked /
    // cfg-clickthrough / cfg-resizable / cfg-edgesnap），故按 $input 取；
    // 处理器用 this 而非箭头函数，保持「绑在元素自身」的语义
    $input('#' + id, this.container)?.addEventListener('change', function (this: HTMLInputElement) {
      onChange(this.checked);
    });
  }

  // 保存单个自定义设置；成功静默（控件态已是反馈），失败时重新 load 回滚控件显示
  saveCustomSetting(key: string | undefined, value: unknown): Promise<void> {
    const skinId = this.skinId;
    return API.setSkinCustomSetting(skinId, key, value)
      .catch(err => {
        this.showToast(String(err), 'error');
        // skinId 可能已被 clear() 置空（页面切换后迟到失败）——空态页不得
        // 被刷成「加载失败」页
        if (this.skinId) this.load(this.skinId);
      });
  }



  bindNumInput(idX: string, idY: string, onChange: (x: number, y: number) => void): void {
    const elX = $input('#' + idX, this.container);
    const elY = $input('#' + idY, this.container);
    const handler = () => {
      // 清空失焦不得兜底成 0——用户删掉内容只是还没输完，写成 0 会把
      // 皮肤移到 (0,0)/尺寸设 0（snapgap 处理器对 NaN 是 return，此处曾漏）
      const x = parseInt(elX?.value ?? '', 10);
      const y = parseInt(elY?.value ?? '', 10);
      if (Number.isNaN(x) || Number.isNaN(y)) return;
      onChange(x, y);
    };
    elX?.addEventListener('change', handler);
    elY?.addEventListener('change', handler);
  }

  showToast(msg: string, type?: ToastType): void {
    showToast(msg, type);
  }
}
