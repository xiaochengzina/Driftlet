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
import { esc, escAttr, dispName, skinStatus, confirmDialog, bindHotkeyCapture, pickLocalized, isFormElement, $, $$, $input, $button, buttonOf, closestEl, inputOf, targetOf } from './dom';
import type { FormElement, HotkeyBinding } from './dom';
import type { ToastType } from './toast';
import { renderPermChipsHTML } from './perms';

// 调色板缺省预设色（skin.json 未声明 options 时）
// 12 个：与取色器、吸管同一行放下
const DEFAULT_PALETTE = [
  '#ff5a5a', '#ff8c42', '#ffb020', '#ffd666',
  '#34c759', '#13c2c2', '#4da3ff', '#2b6fe0',
  '#af52de', '#eb2f96', '#ffffff', '#000000',
];
// 任务列表内部上限 —— 刻意不向用户提示，到达后只是不再显示「添加」按钮。
// 跨进程镜像：同值定义在 src-tauri/src/commands.rs 的 set_skin_custom_setting 里
// （局部常量 MAX_TASKS，tasklist/todolist/datetasklist 三分支共用），改一侧必须同步另一侧
// ——两侧不一致会出现「＋」还在、点下去被后端 Err 的口径分叉。
const MAX_TASKS = 500;

/** 解析 #rrggbb / #rrggbbaa → { rgb: '#rrggbb', alpha: 0-100 } */
function parseHexColor(v: unknown): { rgb: string; alpha: number } {
  const s = String(v || '');
  if (/^#[0-9a-fA-F]{8}$/.test(s)) {
    return { rgb: s.slice(0, 7), alpha: Math.round(parseInt(s.slice(7), 16) / 255 * 100) };
  }
  if (/^#[0-9a-fA-F]{6}$/.test(s)) {
    return { rgb: s, alpha: 100 };
  }
  return { rgb: '#ffffff', alpha: 100 };
}

// 合成存储值：不透明时保持 #rrggbb（向后兼容），否则 #rrggbbaa
function composeHexColor(rgb: string, alphaPct: number): string {
  if (alphaPct >= 100) return rgb;
  const a = Math.max(0, Math.min(255, Math.round(alphaPct * 255 / 100)));
  return rgb + a.toString(16).padStart(2, '0');
}

/**
 * 后端 emit 到管理器的四类变更载荷（均为 commands.rs / window/factory.rs /
 * skin_api/mod.rs 里 json! 现拼，不是 Serialize 结构体，ts-rs 生成不到）：
 * 位置尺寸是逻辑像素整数，value 为任意设置值。
 */
type SkinMoved = { skinId: string; x: number; y: number };
type SkinResized = { skinId: string; width: number; height: number };
type SkinSettingChanged = { skinId: string; key: string; value: unknown };
type WindowConfigChanged = { skinId: string; key: string; value: unknown };

/** data-key 落在控件上的四种形态（赋值型三种 + 容器 div） */
type CfgCtrl = FormElement | HTMLDivElement;

/** 皮肤设置页的分组聚合：组显示名 + 组内控件定义（数组序 = 显示顺序） */
type SettingGroup = { name: string; defs: SkinSettingDef[] };

/** bindListControl 的注入项：任务 / 待办 / 带日期任务三种列表共用骨架 */
type ListControlOpts<T> = {
  onChange: (e: Event, save: () => void) => void;
  rowToItem: (row: HTMLElement) => T;
  keepItem: (item: T) => boolean;
  rowEmpty: (row: HTMLElement) => boolean;
  renderEmptyRow: () => string;
  focusSelector: string;
};

/** 配置页下拉的合成条目形状：值还在但本机清单里已没有它（跳档 / 删机改名） */
type GpuOpt = GpuAdapterItem | { luid: string; name: string; gpu_type: string };
/** `gone` 只存在于配置页（后端 PrinterItem 没有）：标记「已不在本机清单」 */
type PrinterOpt = PrinterItem & { gone?: boolean };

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
        this._syncCustomControl(key, value);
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

  // Reflect a skin-originated setting write (skin_set_setting → backend
  // "skin-setting-changed") in the open custom-settings page, in place:
  // - list controls (tasklist / datetasklist / todolist): re-render rows —
  //   their bindings live on the container (event delegation), so replacing
  //   row nodes is safe;
  // - simple inputs (text / longtext / number / time / date / datetime /
  //   password / select / boolean / slider / font): assign value/checked —
  //   never replace the node, bindings are attached per element;
  // - composite controls (palette / chips / segments / timerange / weekdays):
  //   detail data only (already updated by the caller) — the next panel load
  //   picks the value up.  Skipped entirely while focus sits inside the
  //   control: the user is editing there, local content wins.
  _syncCustomControl(key: string, value: unknown): void {
    const page = $('.config-page[data-page="custom"]', this.container);
    if (!page) return;
    const ctrl = page.querySelector<CfgCtrl>(`[data-key="${CSS.escape(key)}"]`);
    if (!ctrl || ctrl.contains(document.activeElement)) return;

    const rowsEl = $('.task-rows', ctrl);
    if (rowsEl) {
      const items = Array.isArray(value) ? value : [];
      if (ctrl.classList.contains('cfg-tasklist')) {
        rowsEl.innerHTML = items.map(item => this.renderTaskRow(String(item))).join('');
      } else if (ctrl.classList.contains('cfg-todolist')) {
        rowsEl.innerHTML = items.map(it => this.renderTodoRow(String(it?.text ?? ''), !!(it && it.done))).join('');
      } else if (ctrl.classList.contains('cfg-datetasklist')) {
        rowsEl.innerHTML = items.map(it => this.renderDateTaskRow(String(it?.time ?? ''), String(it?.text ?? ''))).join('');
      } else {
        return;
      }
      const addBtn = $button('.task-add', ctrl);
      if (addBtn) addBtn.style.display = items.length >= MAX_TASKS ? 'none' : '';
      return;
    }

    // 步进器：data-key 在容器 div 上——原地刷新显示值与 −/＋ 禁用态
    //（标量控件里唯一不走下方 input 赋值路径的一种，复审 C-F6）
    if (ctrl.classList.contains('cfg-stepper')) {
      const num = Number(value ?? 0);
      const min = ctrl.dataset.min === '' ? null : Number(ctrl.dataset.min);
      const max = ctrl.dataset.max === '' ? null : Number(ctrl.dataset.max);
      // 焦点保护：用户正在键入时不冲掉进行中的内容（与位置/尺寸输入框同纪律）
      const valEl = $input('.cfg-step-val', ctrl);
      if (valEl && document.activeElement !== valEl) valEl.value = String(num);
      const dec = $button('[data-dir="-1"]', ctrl);
      const inc = $button('[data-dir="1"]', ctrl);
      if (dec) dec.disabled = min != null && num <= min;
      if (inc) inc.disabled = max != null && num >= max;
      return;
    }

    // 赋值型：data-key 在 input/select/textarea 元素自身上
    const type = ctrl.dataset.type;
    if (type === 'boolean') {
      if (ctrl instanceof HTMLInputElement) ctrl.checked = !!value;
    } else if (type === 'datetime') {
      if (isFormElement(ctrl)) ctrl.value = String(value || '').replace(' ', 'T');
    } else if (ctrl.classList.contains('cfg-custom-slider')) {
      if (isFormElement(ctrl)) {
        ctrl.value = String(Number(value ?? 0));
        const display = closestEl(ctrl, '.slider-row')?.querySelector('.slider-value');
        if (display) display.textContent = ctrl.value;
      }
    } else if (isFormElement(ctrl)) {
      ctrl.value = value == null ? '' : String(value);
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
            ${this.renderCustomSettings()}
          </fieldset>
        </div>` : ''}
      </div>`;

    // 换皮回顶（不停留在上一皮肤的滚动深度）；同皮肤数据回灌时滚动容器
    // （.main-panel）未被替换，滚动位置天然保持
    if (animate) this.container.scrollTop = 0;

    this.bindEvents();
  }

  // Render the custom-settings page.  Controls are grouped into cards by the
  // optional "group" field in skin.json: groups appear in first-seen order,
  // settings without a group form a leading untitled card (so a schema with
  // no groups at all renders exactly one plain card, as before).
  renderCustomSettings(): string {
    const schema = this.detail.settings_schema || [];
    const values = this.detail.settings_values || {};
    // 文案选取（与 dom.ts dispName 同规则的 schema 版，对称字段
    // label_zh/label_en、group_zh/group_en、description_zh/description_en——
    // 旧无后缀字段名经后端 serde alias 解析进 *_zh，下发即此形态）：
    // 界面语言优先取对应语言字段，缺失回退另一语言——单语言皮肤（只填
    // 一种语言）在两种界面语言下都显示创作者提供的那种语言。
    // 文案选取 = dom.ts 的 pickLocalized（对称字段 label_zh/label_en、
    // group_zh/group_en、description_zh/description_en——单一事实源，
    // 2026-09 全库审查 S-2 收口）；分组键取当前语言的显示文案，保证同
    // 语言下同组归并
    const pick = pickLocalized;

    const groups: SettingGroup[] = [];
    const byName = new Map<string, SettingGroup>();
    for (const def of schema) {
      const name = pick(def.group_en, def.group_zh);
      if (!byName.has(name)) {
        const g: SettingGroup = { name, defs: [] };
        byName.set(name, g);
        groups.push(g);
      }
      byName.get(name).defs.push(def);
    }

    return groups.map(g => {
      const rows = g.defs.map(def => this.renderSettingRow(def, values, pick)).join('');
      const title = g.name ? `<h3>${esc(g.name)}</h3>` : '';
      return `<div class="config-section">${title}${rows}</div>`;
    }).join('');
  }

  // Render one control row from its schema entry.
  // 皮肤未加载时整页控件由 render() 外层 fieldset[disabled] 统一禁用，
  // 与「窗口」页一致——未加载时仅「操作」分区保持可交互。
  // pick = renderCustomSettings 里定义的文案选取器（界面语言优先、缺失
  // 回退另一语言——单语言皮肤无需 bilingual 声明）
  renderSettingRow(def: SkinSettingDef, values: Record<string, unknown>, pick: (en: string | null | undefined, zh: string | null | undefined) => string): string {
      const key = escAttr(def.key);
      const labelText = pick(def.label_en, def.label_zh) || def.key;
      const descText = pick(def.description_en, def.description_zh);
      const optText = (o: SkinSettingOption) => pick(o.label_en, o.label_zh) || String(o.value);
      const optTitle = (o: SkinSettingOption) => pick(o.label_en, o.label_zh);
      const label = esc(labelText);
      // 描述文字：skin.json 可选 "description"，与内置配置项的 hint 同款
      const hint = descText ? `<span class="hint">${esc(descText)}</span>` : '';
      const labelCell = `<div><label>${label}</label>${hint}</div>`;
      const value = values[def.key];
      let row = '';
      switch (def.type) {
        case 'boolean':
          row = `<div class="form-row">${labelCell}
            <label class="toggle">
              <input type="checkbox" class="cfg-custom" data-key="${key}" data-type="boolean"
                ${value ? 'checked' : ''}>
              <span class="slider"></span>
            </label></div>`;
          break;
        case 'number':
          row = `<div class="form-row">${labelCell}
            <input type="number" class="cfg-custom cfg-input" data-key="${key}" data-type="number"
              value="${Number(value ?? 0)}"
              ${def.min != null ? `min="${def.min}"` : ''} ${def.max != null ? `max="${def.max}"` : ''}
              ${def.step != null ? `step="${def.step}"` : ''}></div>`;
          break;
        case 'stepper': {
          // 数字步进器：−/＋ 按 step 增减（按住连发），中间值可直接键入——
          // 失焦或 Enter 提交，越界夹取到界；min/max 缺省 = 无界（与 number 的
          // 可选边界一致，不像 slider 有 0/100 兜底），到界即禁用对应按钮
          const num = Number(value ?? def.min ?? 0);
          const step = def.step ?? 1;
          const atMin = def.min != null && num <= def.min;
          const atMax = def.max != null && num >= def.max;
          row = `<div class="form-row">${labelCell}
            <div class="cfg-stepper" data-key="${key}"
              data-min="${def.min ?? ''}" data-max="${def.max ?? ''}" data-step="${step}">
              <button class="cfg-step-btn" data-dir="-1" ${atMin ? 'disabled' : ''}
                title="${t('editor.stepDecrease')}">−</button>
              <input class="cfg-step-val" type="text" inputmode="decimal" autocomplete="off"
                spellcheck="false" aria-label="${escAttr(labelText)}" value="${escAttr(String(num))}">
              <button class="cfg-step-btn" data-dir="1" ${atMax ? 'disabled' : ''}
                title="${t('editor.stepIncrease')}">+</button>
            </div></div>`;
          break;
        }
        case 'longtext':
          row = `<div class="form-row form-row-block">${labelCell}
            <textarea class="cfg-custom cfg-textarea" data-key="${key}" data-type="longtext"
              rows="4">${esc(String(value ?? ''))}</textarea></div>`;
          break;
        case 'time':
          row = `<div class="form-row">${labelCell}
            <input type="time" step="1" class="cfg-custom cfg-input" data-key="${key}" data-type="time"
              value="${escAttr(String(value || ''))}"></div>`;
          break;
        case 'date':
          row = `<div class="form-row">${labelCell}
            <input type="date" class="cfg-custom cfg-input" data-key="${key}" data-type="date"
              value="${escAttr(String(value || ''))}"></div>`;
          break;
        case 'datetime': {
          // 存储 "YYYY-MM-DD HH:MM:SS" ↔ 输入框 "YYYY-MM-DDTHH:MM:SS"
          const v = String(value || '').replace(' ', 'T');
          row = `<div class="form-row">${labelCell}
            <input type="datetime-local" step="1" class="cfg-custom cfg-input" data-key="${key}" data-type="datetime"
              value="${escAttr(v)}"></div>`;
          break;
        }
        case 'password':
          row = `<div class="form-row">${labelCell}
            <div class="cfg-password">
              <input type="password" class="cfg-custom cfg-input" data-key="${key}" data-type="password"
                value="${escAttr(String(value ?? ''))}" autocomplete="off">
              <button type="button" class="cfg-pw-toggle" tabindex="-1"
                data-title-show="${t('editor.showPassword')}" data-title-hide="${t('editor.hidePassword')}"
                title="${t('editor.showPassword')}">
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M1 12s4-8 11-8 11 8 11 8-4 8-11 8-11-8-11-8z"/><circle cx="12" cy="12" r="3"/></svg>
              </button>
            </div></div>`;
          break;
        // 文件/文件夹选择器：只读输入框显示路径 + 浏览（系统对话框由管理器
        // 后端弹——皮肤拿不到窗口句柄）+ 清除；值 = 绝对路径，空串 = 未选
        case 'file':
        case 'directory':
          row = `<div class="form-row">${labelCell}
            <div class="cfg-pick" data-key="${key}" data-mode="${def.type === 'directory' ? 'directory' : 'file'}"
              data-filters="${escAttr(JSON.stringify(def.filters || []))}">
              <input type="text" class="cfg-input cfg-pick-path" readonly
                value="${escAttr(String(value ?? ''))}" title="${escAttr(String(value ?? ''))}" placeholder="${t('editor.pickEmpty')}">
              <button type="button" class="cfg-pick-btn">${t('editor.browse')}</button>
              <button type="button" class="cfg-pick-clear" title="${t('editor.clearPath')}">×</button>
            </div></div>`;
          break;
        case 'select':
          row = `<div class="form-row">${labelCell}
            <select class="cfg-custom cfg-select" data-key="${key}" data-type="select">
              ${(def.options || []).map(o =>
                `<option value="${escAttr(o.value)}" ${o.value === value ? 'selected' : ''}>${esc(optText(o))}</option>`
              ).join('')}
            </select></div>`;
          break;
        case 'slider': {
          const min = def.min ?? 0;
          const max = def.max ?? 100;
          const step = def.step ?? 1;
          const num = Number(value ?? min);
          row = `<div class="slider-row">
            <div class="slider-label"><span>${label}</span><span class="slider-value">${num}</span></div>
            ${hint ? `<span class="hint cfg-slider-hint">${esc(descText)}</span>` : ''}
            <input type="range" class="range-slider cfg-custom-slider" data-key="${key}"
              min="${min}" max="${max}" step="${step}" value="${num}">
          </div>`;
          break;
        }
        case 'multiselect': {
          const selected = Array.isArray(value) ? value : [];
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-chips" data-key="${key}">
              ${(def.options || []).map(o =>
                `<button class="cfg-chip ${selected.includes(o.value) ? 'active' : ''}"
                  data-value="${escAttr(o.value)}">${esc(optText(o))}</button>`
              ).join('')}
            </div></div>`;
          break;
        }
        case 'radio':
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-segments" data-key="${key}">
              ${(def.options || []).map(o =>
                `<button class="cfg-segment ${o.value === value ? 'active' : ''}"
                  data-value="${escAttr(o.value)}">${esc(optText(o))}</button>`
              ).join('')}
            </div></div>`;
          break;
        case 'palette': {
          // 预设色值白名单校验：皮肤包 option 值会进 style 属性（管理器窗口
          // 是独立信任域）——escAttr 只防属性逃逸，防不了 `;` 追加声明
          // （任意 CSS 注入 / url() 外发请求）。非 #hex 值直接丢弃
          const SAFE_COLOR = /^#[0-9a-fA-F]{3}([0-9a-fA-F]{3})?([0-9a-fA-F]{2})?$/;
          const swatches: SkinSettingOption[] = ((def.options || []).length
            ? def.options
            // 预设色没有双语文案，两个标签字段留 null（optTitle 即回空串）
            : DEFAULT_PALETTE.map(c => ({ value: c, label_zh: null, label_en: null }))
          ).filter(o => SAFE_COLOR.test(String(o.value)));
          // 值格式 #rrggbb 或 #rrggbbaa（带透明度）
          const { rgb, alpha } = parseHexColor(String(value || '#ffffff'));
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-palette" data-key="${key}">
              <div class="cfg-palette-colors">
                ${swatches.map(o =>
                  `<button class="cfg-swatch ${parseHexColor(o.value).rgb.toLowerCase() === rgb.toLowerCase() ? 'active' : ''}"
                    data-value="${escAttr(o.value)}" style="background:${escAttr(o.value)}"
                    ${optTitle(o) ? `title="${escAttr(optTitle(o))}"` : ''}></button>`
                ).join('')}
                <input type="color" class="cfg-color cfg-palette-custom" value="${escAttr(rgb)}">
              </div>
              <div class="cfg-alpha-row">
                <input type="range" class="range-slider cfg-alpha" min="0" max="100" step="1"
                  value="${alpha}" style="background:linear-gradient(90deg, transparent, ${escAttr(rgb)})">
                <span class="cfg-alpha-val">${alpha}%</span>
              </div>
            </div></div>`;
          break;
        }
        case 'timerange': {
          const range = (value && typeof value === 'object')
            ? value as { start?: unknown; end?: unknown }
            : {};
          // 存储 "YYYY-MM-DD HH:MM:SS" ↔ 输入框 "YYYY-MM-DDTHH:MM:SS"
          const toInput = (s: unknown) => escAttr(String(s || '').replace(' ', 'T'));
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-timerange" data-key="${key}">
              <input type="datetime-local" step="1" class="cfg-input cfg-tr-start" value="${toInput(range.start)}">
              <span class="cfg-tr-sep">${t('editor.rangeSep')}</span>
              <input type="datetime-local" step="1" class="cfg-input cfg-tr-end" value="${toInput(range.end)}">
            </div></div>`;
          break;
        }
        case 'tasklist': {
          const items = Array.isArray(value) ? value : [];
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-tasklist" data-key="${key}">
              <div class="task-rows">
                ${items.map(item => this.renderTaskRow(String(item))).join('')}
              </div>
              <button class="action-btn task-add" ${items.length >= MAX_TASKS ? 'style="display:none"' : ''}>${t('editor.addItem')}</button>
            </div></div>`;
          break;
        }
        case 'todolist': {
          const items = Array.isArray(value) ? value : [];
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-todolist" data-key="${key}">
              <div class="task-rows">
                ${items.map(it => this.renderTodoRow(String(it?.text ?? ''), !!(it && it.done))).join('')}
              </div>
              <button class="action-btn task-add" ${items.length >= MAX_TASKS ? 'style="display:none"' : ''}>${t('editor.addItem')}</button>
            </div></div>`;
          break;
        }
        case 'weekdays': {
          // 固定周一至周日；复用 chips 交互与样式
          const DAYS = [['mon', t('editor.wdMon')], ['tue', t('editor.wdTue')], ['wed', t('editor.wdWed')], ['thu', t('editor.wdThu')],
                        ['fri', t('editor.wdFri')], ['sat', t('editor.wdSat')], ['sun', t('editor.wdSun')]];
          const selected = Array.isArray(value) ? value : [];
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-chips" data-key="${key}">
              ${DAYS.map(([v, l]) =>
                `<button class="cfg-chip ${selected.includes(v) ? 'active' : ''}" data-value="${v}">${l}</button>`
              ).join('')}
            </div></div>`;
          break;
        }
        case 'font': {
          const fonts = this.systemFonts || [];
          const current = String(value || '');
          // 当前字体不在系统列表里也保留为可选，避免显示跳变
          const options = current && !fonts.includes(current) ? [current, ...fonts] : fonts;
          row = `<div class="form-row">${labelCell}
            <select class="cfg-custom cfg-select" data-key="${key}" data-type="font">
              <option value="" ${current ? '' : 'selected'}>${t('editor.systemDefault')}</option>
              ${options.map(f =>
                `<option value="${escAttr(f)}" ${f === current ? 'selected' : ''}>${esc(f)}</option>`
              ).join('')}
            </select></div>`;
          break;
        }
        case 'datetasklist': {
          const items = Array.isArray(value) ? value : [];
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-datetasklist" data-key="${key}">
              <div class="task-rows">
                ${items.map(it => this.renderDateTaskRow(String(it?.time ?? ''), String(it?.text ?? ''))).join('')}
              </div>
              <button class="action-btn task-add" ${items.length >= MAX_TASKS ? 'style="display:none"' : ''}>${t('editor.addItem')}</button>
            </div></div>`;
          break;
        }
        case 'gpu_adapter': {
          // 同 font 模式：管理器运行时枚举本机 GPU 生成下拉项（型号名展示，
          // LUID 存值——名称可重复、枚举顺序会变，LUID 才是稳定标识）；
          // 当前值不在列表保留为可选防显示跳变——但裸 LUID 对用户无意义
          //（驱动更新/拔出/禁用会让同一显卡的 LUID 变掉，实机反馈），
          // 失效项给「已失效的适配器（LUID）」明示文案，换选即消失
          const adapters = this.gpuAdapters || [];
          const current = String(value || '');
          const typeTag = (g: GpuOpt) => g.gpu_type === 'integrated' ? t('editor.gpuIntegrated') : t('editor.gpuDiscrete');
          const opts: GpuOpt[] = current && !adapters.some(g => g.luid === current)
            ? [{ luid: current, name: t('editor.gpuStale', { luid: current }), gpu_type: '' }, ...adapters]
            : adapters;
          row = `<div class="form-row">${labelCell}
            <select class="cfg-custom cfg-select" data-key="${key}" data-type="gpu_adapter">
              <option value="" ${current ? '' : 'selected'}>${t('editor.gpuAuto')}</option>
              ${opts.map(g =>
                `<option value="${escAttr(g.luid)}" ${g.luid === current ? 'selected' : ''}>${esc(g.name)}${g.gpu_type ? `（${esc(typeTag(g))}）` : ''}</option>`
              ).join('')}
            </select></div>`;
          break;
        }
        case 'printer': {
          // 同 gpu_adapter 模式：管理器运行时枚举本机打印机生成下拉项，但**值存打印
          // 机名**（不是 id）——名字就是 skin_print 的 printer 入参，用户也看得懂。
          // 空值 = 不指名、走系统默认。当前值不在清单里（机器被删/改名）时原样保留
          // 成一项，防下拉跳回默认；皮肤拿它去印会得到 printer_unavailable
          const printers = this.printers || [];
          const current = String(value || '');
          const opts: PrinterOpt[] = current && !printers.some(p => p.name === current)
            ? [{ name: current, driver: '', port: '', is_default: false, offline: false, gone: true }, ...printers]
            : printers;
          const tag = (p: PrinterOpt) => {
            const bits: string[] = [];
            if (p.gone) bits.push(t('editor.printerGone'));
            if (p.is_default) bits.push(t('editor.printerDefault'));
            if (p.offline) bits.push(t('editor.printerOffline'));
            if (!bits.length && p.driver) bits.push(`${p.driver} · ${p.port}`);
            return bits.length ? `（${bits.join(' · ')}）` : '';
          };
          row = `<div class="form-row">${labelCell}
            <select class="cfg-custom cfg-select" data-key="${key}" data-type="printer">
              <option value="" ${current ? '' : 'selected'}>${t('editor.printerSystem')}</option>
              ${opts.map(p =>
                `<option value="${escAttr(p.name)}" ${p.name === current ? 'selected' : ''}>${esc(p.name)}${esc(tag(p))}</option>`
              ).join('')}
            </select></div>`;
          break;
        }
        case 'text':
          row = `<div class="form-row">${labelCell}
            <input type="text" class="cfg-custom cfg-input" data-key="${key}" data-type="text"
              value="${escAttr(String(value ?? ''))}"></div>`;
          break;
        default: {
          // 上面已把 24 种 kind 全部显式分支；能落到这里 = 新增了 kind 却没写渲染。
          // 编译期先炸（never 断言），运行时仍出一个文本框，免得面板整块空白。
          const unhandled: never = def.type;
          void unhandled;
          row = `<div class="form-row">${labelCell}
            <input type="text" class="cfg-custom cfg-input" data-key="${key}" data-type="text"
              value="${escAttr(String(value ?? ''))}"></div>`;
        }
      }
      return row;
  }

  renderTaskRow(text: string): string {
    return `<div class="task-row">
      <input type="text" class="cfg-input task-input" value="${escAttr(text)}">
      <button class="task-del" title="${t('common.delete')}">×</button>
    </div>`;
  }

  renderTodoRow(text: string, done: boolean): string {
    return `<div class="task-row todo-row${done ? ' done' : ''}">
      <input type="checkbox" class="todo-check" ${done ? 'checked' : ''}>
      <input type="text" class="cfg-input task-input" value="${escAttr(text)}">
      <button class="task-del" title="${t('common.delete')}">×</button>
    </div>`;
  }

  renderDateTaskRow(time: string, text: string): string {
    // 存储 "YYYY-MM-DD HH:MM:SS" ↔ 输入框 "YYYY-MM-DDTHH:MM:SS"
    return `<div class="task-row dt-row">
      <input type="datetime-local" step="1" class="cfg-input dt-time"
        value="${escAttr(time.replace(' ', 'T'))}">
      <input type="text" class="cfg-input task-input dt-text" placeholder="${t('editor.taskContent')}"
        value="${escAttr(text)}">
      <button class="task-del" title="${t('common.delete')}">×</button>
    </div>`;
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
    // 打包 .dskin：后端出保存对话框（默认 <id>-<version>.dskin），
    // 取消返回 null 静默；成功 toast 落盘路径
    $button('#btn-package', this.container)?.addEventListener('click', () => {
      API.packageSkin(this.skinId)
        .then(out => { if (out) this.showToast(t('editor.packagedTo', { path: out }), 'success'); })
        .catch(err => this.showToast(String(err), 'error'));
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

    this.bindCustomSettings();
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

  bindCustomSettings(): void {
    // 简单输入类：boolean / number / text / longtext / time / date / datetime / password / select
    $$('.cfg-custom', this.container).forEach((node) => {
      if (!isFormElement(node)) return; // 自定义项的 data-key 只会落在三种表单元素上
      const el = node;
      el.addEventListener('change', () => {
        const key = el.dataset.key;
        let value: unknown;
        switch (el.dataset.type) {
          case 'boolean':
            // boolean 档渲染出来恒是 <input type=checkbox>（见 renderSettingRow）
            value = el instanceof HTMLInputElement ? el.checked : el.value;
            break;
          case 'number':
            value = parseFloat(el.value);
            if (Number.isNaN(value)) return;
            break;
          case 'datetime':
            // 输入框 "YYYY-MM-DDTHH:MM:SS" → 存储 "YYYY-MM-DD HH:MM:SS"
            value = el.value.replace('T', ' ');
            break;
          default: // text / longtext / time / date / password / select / font / file / directory / gpu_adapter
            value = el.value;
        }
        this.saveCustomSetting(key, value);
      });
    });

    // 密码显示/隐藏切换（仅改 input.type，不触发保存）
    $$('.cfg-password', this.container).forEach(pw => {
      const input = $input('.cfg-input', pw);
      const btn = $button('.cfg-pw-toggle', pw);
      btn?.addEventListener('click', () => {
        const showing = input.type === 'text';
        input.type = showing ? 'password' : 'text';
        btn.classList.toggle('active', !showing);
        btn.title = showing ? btn.dataset.titleShow : btn.dataset.titleHide;
      });
    });

    // 文件/文件夹选择器：浏览 → 管理器后端弹系统对话框 → 选中即保存；
    // 清除 → 置空串保存。取消选择不做任何事（控件保持原值）
    $$('.cfg-pick', this.container).forEach(pick => {
      const key = pick.dataset.key;
      const input = $input('.cfg-pick-path', pick);
      let filters = [];
      try { filters = JSON.parse(pick.dataset.filters || '[]'); } catch { /* 防御 */ }
      $button('.cfg-pick-btn', pick)?.addEventListener('click', async () => {
        try {
          const path = await API.pickPath(pick.dataset.mode, filters);
          if (path) {
            input.value = path;
            this.saveCustomSetting(key, path);
          }
        } catch (err) {
          this.showToast(String(err), 'error');
        }
      });
      $button('.cfg-pick-clear', pick)?.addEventListener('click', () => {
        input.value = '';
        this.saveCustomSetting(key, '');
      });
    });

    // 滑动条：拖动中只更新显示，松手才保存
    $$('.cfg-custom-slider', this.container).forEach((node) => {
      if (!(node instanceof HTMLInputElement)) return; // 滑块渲染为 <input type=range>
      const el = node;
      const display = closestEl(el, '.slider-row')?.querySelector('.slider-value');
      el.addEventListener('input', () => {
        if (display) display.textContent = el.value;
      });
      el.addEventListener('change', () => {
        const value = parseFloat(el.value);
        if (Number.isNaN(value)) return;
        this.saveCustomSetting(el.dataset.key, value);
      });
    });

    // 数字步进器：−/＋ 按 step 增减并夹取 min/max（按住连发，快速跨大跨度），
    // 中间值可直接键入——失焦或 Enter 提交，非法输入回滚显示，越界夹取到界。
    // 保存即时（控件态即时迁移；失败由 saveCustomSetting 整页 load 回滚）。
    // 小数位跟随 step，防 0.1+0.2 的浮点尾巴。
    $$('.cfg-stepper', this.container).forEach(group => {
      const valEl = $input('.cfg-step-val', group);
      const decBtn = $button('[data-dir="-1"]', group);
      const incBtn = $button('[data-dir="1"]', group);
      const min = group.dataset.min === '' ? null : parseFloat(group.dataset.min);
      const max = group.dataset.max === '' ? null : parseFloat(group.dataset.max);
      const step = parseFloat(group.dataset.step) || 1;
      // 小数位推导要认指数记数法（step "1e-7" 按 split('.') 算得 0，
      // toFixed(0) 把每次步进都抹回整数——步进静默卡死）
      const decimals = (() => {
        const s = group.dataset.step;
        const m = /e-(\d+)$/i.exec(s);
        if (m) return Number(m[1]);
        return (s.split('.')[1] || '').length;
      })();
      // cur = 最后一次已落界的值（也是非法输入的回滚目标）
      let cur = Number(valEl?.value) || 0;
      const clamp = (n: number) => {
        if (min !== null) n = Math.max(min, n);
        if (max !== null) n = Math.min(max, n);
        return parseFloat(n.toFixed(decimals));
      };
      const sync = (n: number) => {
        cur = n;
        valEl.value = String(n);
        decBtn.disabled = min !== null && n <= min;
        incBtn.disabled = max !== null && n >= max;
      };
      const save = (n: number) => {
        sync(n);
        this.saveCustomSetting(group.dataset.key, n);
      };
      const bump = (dir: number) => {
        const n = clamp(cur + step * dir);
        if (n === cur) return; // 已在边界
        save(n);
      };
      // 键入提交：parseFloat 失败（空串/纯文字）回滚显示，不写后端
      const commit = () => {
        const parsed = parseFloat(valEl.value);
        if (!Number.isFinite(parsed)) { valEl.value = String(cur); return; }
        const n = clamp(parsed);
        if (n === cur) { valEl.value = String(cur); return; } // 未变（含夹取回同值）
        save(n);
      };
      valEl.addEventListener('change', commit);
      valEl.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); valEl.blur(); return; }
        // 上下键 = 一次步进（text 输入框没有原生 spinner，方向键是空位）
        if (e.key === 'ArrowUp' || e.key === 'ArrowDown') {
          e.preventDefault();
          bump(e.key === 'ArrowUp' ? 1 : -1);
        }
      });
      $$('.cfg-step-btn', group).forEach(btn => {
        const dir = Number(btn.dataset.dir);
        // 步进只在 pointerdown 落一次并阻止默认，避免随后的 click 重复计一步；
        // 按住 400ms 后每 90ms 连发，松手/移出即停
        let delay = 0;
        let rep = 0;
        const stop = () => { clearTimeout(delay); clearInterval(rep); delay = rep = 0; };
        btn.addEventListener('pointerdown', (e) => {
          e.preventDefault();
          btn.focus();
          bump(dir);
          stop();
          delay = setTimeout(() => { rep = setInterval(() => bump(dir), 90); }, 400);
        });
        ['pointerup', 'pointercancel', 'pointerleave'].forEach((evt) =>
          btn.addEventListener(evt, stop));
        // 键盘操作按钮（Enter/Space）不产生 pointerdown，单独接一次步进
        btn.addEventListener('keydown', (e) => {
          if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); bump(dir); }
        });
      });
    });

    // 多选开关（chips）：点击切换选中态，整体保存数组
    $$('.cfg-chips', this.container).forEach(group => {
      $$('.cfg-chip', group).forEach(chip => {
        chip.addEventListener('click', () => {
          chip.classList.toggle('active');
          const values = [...$$('.cfg-chip.active', group)]
            .map(c => c.dataset.value);
          this.saveCustomSetting(group.dataset.key, values);
        });
      });
    });

    // 互斥开关组（segments）：组内只保留一个 active
    $$('.cfg-segments', this.container).forEach(group => {
      $$('.cfg-segment', group).forEach(seg => {
        seg.addEventListener('click', () => {
          if (seg.classList.contains('active')) return;
          $$('.cfg-segment', group).forEach(s =>
            s.classList.toggle('active', s === seg));
          this.saveCustomSetting(group.dataset.key, seg.dataset.value);
        });
      });
    });

    // 调色板：预设色块 / 自定义取色 / 透明度滑块
    // 屏幕取色：原生取色面板自带吸管在 WebView2 失效，EyeDropper API 独立按钮
    // 在运行时 152 即调即 AbortError——两路全灭，定案不提供应用内吸管、
    // 等常青运行时自修（事故依据见关键机制「调色板屏幕取色」条目）
    // 透明度是独立轴——换色保留当前透明度；存储时 100% 写 #rrggbb，否则 #rrggbbaa
    $$('.cfg-palette', this.container).forEach(pal => {
      const key = pal.dataset.key;
      const customInput = $input('.cfg-palette-custom', pal);
      const alphaEl = $input('.cfg-alpha', pal);
      const alphaVal = $('.cfg-alpha-val', pal);
      const currentColor = () => composeHexColor(customInput.value, parseInt(alphaEl.value, 10));
      const syncSwatches = (rgb: string) => {
        $$('.cfg-swatch', pal).forEach(sw =>
          sw.classList.toggle('active',
            parseHexColor(sw.dataset.value).rgb.toLowerCase() === rgb.toLowerCase()));
      };
      const syncGradient = () => {
        alphaEl.style.background = `linear-gradient(90deg, transparent, ${customInput.value})`;
      };
      $$('.cfg-swatch', pal).forEach(sw => {
        sw.addEventListener('click', () => {
          const rgb = parseHexColor(sw.dataset.value).rgb;
          if (customInput) customInput.value = rgb;
          syncSwatches(rgb);
          syncGradient();
          this.saveCustomSetting(key, currentColor());
        });
      });
      customInput?.addEventListener('change', () => {
        syncSwatches(customInput.value);
        syncGradient();
        this.saveCustomSetting(key, currentColor());
      });
      alphaEl?.addEventListener('input', () => {
        alphaVal.textContent = alphaEl.value + '%';
      });
      alphaEl?.addEventListener('change', () => {
        this.saveCustomSetting(key, currentColor());
      });
    });

    // 时间范围：起止任一变化即保存；起晚于止时自动调换
    $$('.cfg-timerange', this.container).forEach(tr => {
      const startEl = $input('.cfg-tr-start', tr);
      const endEl = $input('.cfg-tr-end', tr);
      const onChange = () => {
        // 输入框 "YYYY-MM-DDTHH:MM:SS" ↔ 存储 "YYYY-MM-DD HH:MM:SS"
        let start = (startEl.value || '').replace('T', ' ');
        let end = (endEl.value || '').replace('T', ' ');
        if (start && end && start > end) {
          [start, end] = [end, start];
          startEl.value = start.replace(' ', 'T');
          endEl.value = end.replace(' ', 'T');
          this.showToast(t('editor.timeSwapped'), 'info');
        }
        this.saveCustomSetting(tr.dataset.key, { start, end });
      };
      startEl?.addEventListener('change', onChange);
      endEl?.addEventListener('change', onChange);
    });

    // 任务列表：行 = 单个文本输入
    this.bindListControl('.cfg-tasklist', {
      onChange: (e: Event, save: () => void) => {
        if (targetOf(e).classList.contains('task-input')) save();
      },
      rowToItem: (r: HTMLElement) => $input('.task-input', r)?.value ?? '',
      keepItem: (v: string) => v.trim() !== '',
      rowEmpty: (r: HTMLElement) => ($input('.task-input', r)?.value ?? '').trim() === '',
      renderEmptyRow: () => this.renderTaskRow(''),
      focusSelector: '.task-input',
    });

    // 待办任务列表：行 = 勾选框 + 文本；勾选切换 done 态
    this.bindListControl('.cfg-todolist', {
      onChange: (e: Event, save: () => void) => {
        if (targetOf(e).classList.contains('todo-check')) {
          closestEl(targetOf(e), '.task-row').classList.toggle('done', inputOf(e).checked);
          save();
        } else if (targetOf(e).classList.contains('task-input')) {
          save();
        }
      },
      rowToItem: (r: HTMLElement) => ({
        text: $input('.task-input', r).value,
        done: $input('.todo-check', r).checked,
      }),
      keepItem: (it: { text: string }) => it.text.trim() !== '',
      rowEmpty: (r: HTMLElement) => ($input('.task-input', r)?.value ?? '').trim() === '',
      renderEmptyRow: () => this.renderTodoRow('', false),
      focusSelector: '.task-input',
    });

    // 日期任务列表：行 = 日期时间 + 任务文本
    this.bindListControl('.cfg-datetasklist', {
      onChange: (e: Event, save: () => void) => {
        if (targetOf(e).classList.contains('dt-time') ||
            targetOf(e).classList.contains('dt-text')) save();
      },
      // 输入框 "YYYY-MM-DDTHH:MM:SS" → 存储 "YYYY-MM-DD HH:MM:SS"
      rowToItem: (r: HTMLElement) => ({
        time: ($input('.dt-time', r).value || '').replace('T', ' '),
        text: $input('.dt-text', r).value,
      }),
      // 时间与内容都空的行不落盘
      keepItem: (it: { time: string; text: string }) => it.time.trim() !== '' || it.text.trim() !== '',
      rowEmpty: (r: HTMLElement) => !$input('.dt-time', r)?.value &&
        $input('.dt-text', r).value.trim() === '',
      renderEmptyRow: () => this.renderDateTaskRow('', ''),
      focusSelector: '.dt-text',
    });
  }

  // tasklist / todolist / datetasklist 的公共绑定：行编辑 / 删除 / 添加
  // （事件委托，动态行也生效）。三者仅 change 目标、行序列化、空行判定、
  // 新行渲染与焦点目标不同，由 opts 注入；save 快照与 blur→change→save /
  // click 竞态防护与合并前的三个独立实现逐点一致。
  bindListControl<T>(selector: string, opts: ListControlOpts<T>): void {
    const { onChange, rowToItem, keepItem, rowEmpty, renderEmptyRow, focusSelector } = opts;
    $$(selector, this.container).forEach(list => {
      const key = list.dataset.key;
      const rowsEl = $('.task-rows', list);
      const addBtn = $button('.task-add', list);
      const updateAddBtn = () => {
        if (addBtn) addBtn.style.display =
          $$('.task-row', rowsEl).length >= MAX_TASKS ? 'none' : '';
      };
      const save = () => {
        // 快照保存时刻的行：add 按钮在 API 返回前新加的空行不在快照内，
        // 防止下方清理把刚添加的行误删（blur→change→save 与 click 的竞态）
        const rowsAtSave = [...$$('.task-row', rowsEl)];
        const items = rowsAtSave.map(rowToItem).filter(keepItem);
        this.saveCustomSetting(key, items).then(() => {
          // 后端会剔除空行 —— 同步移除快照内的本地空行
          rowsAtSave.forEach(row => {
            if (row.isConnected && rowEmpty(row)) row.remove();
          });
          updateAddBtn();
        });
      };
      list.addEventListener('change', (e) => onChange(e, save));
      list.addEventListener('click', (e) => {
        if (targetOf(e).classList.contains('task-del')) {
          closestEl(targetOf(e), '.task-row').remove();
          save();
        } else if (targetOf(e).classList.contains('task-add')) {
          // 只加本地行，输入失焦（change）后才落盘
          rowsEl.insertAdjacentHTML('beforeend', renderEmptyRow());
          updateAddBtn();
          rowsEl.lastElementChild?.querySelector<HTMLElement>(focusSelector)?.focus();
        }
      });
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
