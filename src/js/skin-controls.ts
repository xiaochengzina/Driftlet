/**
 * skin-controls.ts — 皮肤设置页的自定义控件（skin.json settings 的 24 种 kind）
 *
 * 从 skin-editor.ts 拆出，让每种控件的**渲染与绑定同处一文件**——原先渲染半
 * （renderSettingRow）与绑定半（bindCustomSettings）相隔约 700 行，加一种 kind
 * 要在两个方法间来回跳。宿主状态（皮肤详情、字体/显卡/打印机清单、写值与提示）
 * 经 ControlsHost 注入，本模块不认识 SkinEditor。
 *
 * kind 名、值形状与上限的单一事实源在 tools/skin-schema；新增 kind 时
 * renderSettingRow 的 default 有 never 穷尽断言，漏写渲染分支会编译期报错。
 */
import API from './api';
import { t } from './i18n';
import { esc, escAttr, pickLocalized, isFormElement, $, $$, $input, $button,
         closestEl, inputOf, targetOf } from './dom';
import type { FormElement } from './dom';
import type { ToastType } from './toast';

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

/** 宿主（SkinEditor）需要暴露给控件层的最小面 */
export interface ControlsHost {
  container: HTMLElement;
  detail: SkinDetail | null;
  systemFonts: string[] | null;
  gpuAdapters: GpuAdapterItem[] | null;
  printers: PrinterItem[] | null;
  saveCustomSetting(key: string | undefined, value: unknown): Promise<void>;
  showToast(msg: string, type?: ToastType): void;
}

export class SkinControls {
  private h: ControlsHost;

  constructor(host: ControlsHost) {
    this.h = host;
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
  syncCustom(key: string, value: unknown): void {
    const page = $('.config-page[data-page="custom"]', this.h.container);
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

  // Render the custom-settings page.  Controls are grouped into cards by the
  // optional "group" field in skin.json: groups appear in first-seen order,
  // settings without a group form a leading untitled card (so a schema with
  // no groups at all renders exactly one plain card, as before).
  renderCustomSettings(): string {
    const schema = this.h.detail.settings_schema || [];
    const values = this.h.detail.settings_values || {};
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
            <div class="cfg-chips" data-key="${key}" role="group" aria-label="${escAttr(labelText)}">
              ${(def.options || []).map(o =>
                `<button class="cfg-chip ${selected.includes(o.value) ? 'active' : ''}"
                  data-value="${escAttr(o.value)}" aria-pressed="${selected.includes(o.value)}">${esc(optText(o))}</button>`
              ).join('')}
            </div></div>`;
          break;
        }
        case 'radio':
          row = `<div class="form-row form-row-block">${labelCell}
            <div class="cfg-segments" data-key="${key}" role="radiogroup" aria-label="${escAttr(labelText)}">
              ${(def.options || []).map(o =>
                `<button class="cfg-segment ${o.value === value ? 'active' : ''}"
                  data-value="${escAttr(o.value)}" role="radio" aria-checked="${o.value === value}">${esc(optText(o))}</button>`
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
            <div class="cfg-chips" data-key="${key}" role="group" aria-label="${escAttr(labelText)}">
              ${DAYS.map(([v, l]) =>
                `<button class="cfg-chip ${selected.includes(v) ? 'active' : ''}" data-value="${v}" aria-pressed="${selected.includes(v)}">${l}</button>`
              ).join('')}
            </div></div>`;
          break;
        }
        case 'font': {
          const fonts = this.h.systemFonts || [];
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
          const adapters = this.h.gpuAdapters || [];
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
          const printers = this.h.printers || [];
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

  bindCustomSettings(): void {
    // 简单输入类：boolean / number / text / longtext / time / date / datetime / password / select
    $$('.cfg-custom', this.h.container).forEach((node) => {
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
        this.h.saveCustomSetting(key, value);
      });
    });

    // 密码显示/隐藏切换（仅改 input.type，不触发保存）
    $$('.cfg-password', this.h.container).forEach(pw => {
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
    $$('.cfg-pick', this.h.container).forEach(pick => {
      const key = pick.dataset.key;
      const input = $input('.cfg-pick-path', pick);
      let filters = [];
      try { filters = JSON.parse(pick.dataset.filters || '[]'); } catch { /* 防御 */ }
      $button('.cfg-pick-btn', pick)?.addEventListener('click', async () => {
        try {
          const path = await API.pickPath(pick.dataset.mode, filters);
          if (path) {
            input.value = path;
            this.h.saveCustomSetting(key, path);
          }
        } catch (err) {
          this.h.showToast(String(err), 'error');
        }
      });
      $button('.cfg-pick-clear', pick)?.addEventListener('click', () => {
        input.value = '';
        this.h.saveCustomSetting(key, '');
      });
    });

    // 滑动条：拖动中只更新显示，松手才保存
    $$('.cfg-custom-slider', this.h.container).forEach((node) => {
      if (!(node instanceof HTMLInputElement)) return; // 滑块渲染为 <input type=range>
      const el = node;
      const display = closestEl(el, '.slider-row')?.querySelector('.slider-value');
      el.addEventListener('input', () => {
        if (display) display.textContent = el.value;
      });
      el.addEventListener('change', () => {
        const value = parseFloat(el.value);
        if (Number.isNaN(value)) return;
        this.h.saveCustomSetting(el.dataset.key, value);
      });
    });

    // 数字步进器：−/＋ 按 step 增减并夹取 min/max（按住连发，快速跨大跨度），
    // 中间值可直接键入——失焦或 Enter 提交，非法输入回滚显示，越界夹取到界。
    // 保存即时（控件态即时迁移；失败由 saveCustomSetting 整页 load 回滚）。
    // 小数位跟随 step，防 0.1+0.2 的浮点尾巴。
    $$('.cfg-stepper', this.h.container).forEach(group => {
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
        this.h.saveCustomSetting(group.dataset.key, n);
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
    $$('.cfg-chips', this.h.container).forEach(group => {
      $$('.cfg-chip', group).forEach(chip => {
        chip.addEventListener('click', () => {
          chip.classList.toggle('active');
          chip.setAttribute('aria-pressed', String(chip.classList.contains('active')));
          const values = [...$$('.cfg-chip.active', group)]
            .map(c => c.dataset.value);
          this.h.saveCustomSetting(group.dataset.key, values);
        });
      });
    });

    // 互斥开关组（segments）：组内只保留一个 active
    $$('.cfg-segments', this.h.container).forEach(group => {
      $$('.cfg-segment', group).forEach(seg => {
        seg.addEventListener('click', () => {
          if (seg.classList.contains('active')) return;
          $$('.cfg-segment', group).forEach(s => {
            s.classList.toggle('active', s === seg);
            s.setAttribute('aria-checked', String(s === seg));
          });
          this.h.saveCustomSetting(group.dataset.key, seg.dataset.value);
        });
      });
    });

    // 调色板：预设色块 / 自定义取色 / 透明度滑块
    // 屏幕取色：原生取色面板自带吸管在 WebView2 失效，EyeDropper API 独立按钮
    // 在运行时 152 即调即 AbortError——两路全灭，定案不提供应用内吸管、
    // 等常青运行时自修（事故依据见关键机制「调色板屏幕取色」条目）
    // 透明度是独立轴——换色保留当前透明度；存储时 100% 写 #rrggbb，否则 #rrggbbaa
    $$('.cfg-palette', this.h.container).forEach(pal => {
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
          this.h.saveCustomSetting(key, currentColor());
        });
      });
      customInput?.addEventListener('change', () => {
        syncSwatches(customInput.value);
        syncGradient();
        this.h.saveCustomSetting(key, currentColor());
      });
      alphaEl?.addEventListener('input', () => {
        alphaVal.textContent = alphaEl.value + '%';
      });
      alphaEl?.addEventListener('change', () => {
        this.h.saveCustomSetting(key, currentColor());
      });
    });

    // 时间范围：起止任一变化即保存；起晚于止时自动调换
    $$('.cfg-timerange', this.h.container).forEach(tr => {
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
          this.h.showToast(t('editor.timeSwapped'), 'info');
        }
        this.h.saveCustomSetting(tr.dataset.key, { start, end });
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
    $$(selector, this.h.container).forEach(list => {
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
        this.h.saveCustomSetting(key, items).then(() => {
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
}
