/**
 * dom.ts — 共享 DOM 小工具
 *
 * esc / escAttr：innerHTML 拼接前的转义（管理器界面大量字符串拼 DOM）。
 * dispName / dispDesc：皮肤文案选取（单语言皮肤回退到其提供的语言），
 * skin-list / skin-editor / install-wizard / settings / focus 同一规则，唯一定义在此。
 * confirmDialog：确认弹窗工厂（删除/重置/导入备份共用）；bindEsc /
 * closeOnMaskClick 是其拆出的小工具，结构特殊的弹窗（如更新提示）
 * 可只复用小工具而不套用工厂。
 */
import { t, getLang } from './i18n';

/**
 * 类型化选择器：本项目取的都是 HTML 元素，lib.dom 的 querySelector 返回 Element
 * 会让 .onclick / .disabled / .dataset 一类属性在检查下报错（实测 122 处），
 * 故统一走这里，避免每个调用点写断言。需要更精确的元素类型时在调用点窄化。
 */
export function $(sel: string, root: ParentNode = document): HTMLElement | null {
  return root.querySelector<HTMLElement>(sel);
}

export function $$(sel: string, root: ParentNode = document): HTMLElement[] {
  return Array.from(root.querySelectorAll<HTMLElement>(sel));
}

// 下面三个按「元素种类」取值，避免每个调用点写 `as HTMLInputElement`
// 断言：.value/.checked 只在 HTMLInputElement 上，.disabled 在按钮上而非
// 泛型 HTMLElement——用错了类型等于把真问题盖住，所以宁可多几个具名助手。

export function $input(sel: string, root: ParentNode = document): HTMLInputElement | null {
  return root.querySelector<HTMLInputElement>(sel);
}

export function $select(sel: string, root: ParentNode = document): HTMLSelectElement | null {
  return root.querySelector<HTMLSelectElement>(sel);
}

export function $button(sel: string, root: ParentNode = document): HTMLButtonElement | null {
  return root.querySelector<HTMLButtonElement>(sel);
}

// 事件对象上的 target/currentTarget 静态类型是 EventTarget|null，取 .value/.checked/
// .closest 都会报错。以下窄化助手要求调用点确实把处理器挂在对应元素上（本项目
// 全部如此），比在每个 handler 里写行内 cast 更容易核对。

export function inputOf(e: Event): HTMLInputElement {
  return e.target as HTMLInputElement;
}

export function selectOf(e: Event): HTMLSelectElement {
  return e.target as HTMLSelectElement;
}

/** 处理器挂在按钮上时取 currentTarget（与 inputOf/selectOf 同一约定） */
export function buttonOf(e: Event): HTMLButtonElement {
  return (e.currentTarget ?? e.target) as HTMLButtonElement;
}

/** 带 value 的表单控件联合——配置面板里自定义控件根节点的真实形状 */
export type FormElement = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;

/**
 * 「这个元素有 value 吗」的运行时判定（配置项根节点也可能是 div，
 * 见 skin-editor 的 data-key 落点），比按元素种类硬猜诚实。
 */
export function isFormElement(el: Element): el is FormElement {
  return 'value' in el;
}

/**
 * 带 value/disabled 的表单元素联合——用于「处理器挂在哪种表单元素上不确定，
 * 但确定它有这两个属性」的场合，比硬猜成 HTMLInputElement 诚实。
 */
export function formOf(e: Event): FormElement | HTMLButtonElement {
  return e.target as FormElement | HTMLButtonElement;
}

export function elOf(e: Event): HTMLElement {
  return (e.currentTarget ?? e.target) as HTMLElement;
}

/**
 * 事件**目标**元素——与 elOf 刻意相反。
 *
 * 委托监听（监听挂在容器上、判断被点什么的那一枚）必须读 target：
 * 派发期间 currentTarget 恒等于容器，用 elOf 会让 `classList.contains(...)`
 * 与 `closest(...)` 全部落空，按钮静默失效（曾在布局行操作、皮肤列表卡片、
 * 任务列表增删三处踩过）。监听器就绑在目标元素自身上时才用 elOf。
 */
export function targetOf(e: Event): HTMLElement {
  return e.target as HTMLElement;
}

/**
 * closest() 返回 Element，取 dataset/classList/onclick 会报错；本项目的祖先
 * 恒为 HTML 元素，故收口成助手，避免每处写 cast。
 */
export function closestEl(el: Element | null, sel: string): HTMLElement | null {
  return el ? el.closest<HTMLElement>(sel) : null;
}

/** HTML 文本转义：& < > 转义，引号保留（故不能直接用于属性值，用 escAttr） */
export function esc(str: unknown): string {
  const div = document.createElement('div');
  div.textContent = String(str ?? '');
  return div.innerHTML;
}

/** 双引号属性值转义：esc() 不转义引号，此处补 " → &quot; */
export function escAttr(str: unknown): string {
  return esc(str).replace(/"/g, '&quot;');
}

// 皮肤文案选取（对称字段：name_zh/name_en、description_zh/description_en——
// 旧无后缀字段名经后端 serde alias 解析进 *_zh，下发即此形态）：
// 界面语言优先取对应语言字段，缺失（undefined 或空串）回退另一语言——
// 单语言皮肤（只填一种语言）在中/英界面下都显示创作者提供的那种语言；
// 两个都填 = 双语皮肤随界面切换。任何字段组合都合法，无声明开关。
// 底层选取规则单点（2026-09 全库审查 S-2：skin-editor 的 schema 文案选取
// 曾同规则两处实现——dispName/dispDesc 与 schema 侧三方共用此函数）
export function pickLocalized(
  en: string | null | undefined,
  zh: string | null | undefined,
): string {
  return (getLang() === 'en' ? (en || zh) : (zh || en)) ?? '';
}

/** 皮肤文案里的对称命名字段（SkinInfo / SkinDetail 共有，未加载时为 null） */
type LocalizedName = { name_zh?: string | null; name_en?: string | null };
type LocalizedDesc = { description_zh?: string | null; description_en?: string | null };

export function dispName(info: LocalizedName | null | undefined): string {
  return pickLocalized(info?.name_en || '', info?.name_zh || '');
}

export function dispDesc(info: LocalizedDesc | null | undefined): string {
  return pickLocalized(info?.description_en || '', info?.description_zh || '');
}

/** 皮肤状态四档的样式类与文案键（见 skinStatus） */
export type SkinStatus = {
  cls: 'unloaded' | 'hidden' | 'frozen' | 'loaded';
  textKey: 'common.unloaded' | 'common.hidden' | 'common.frozen' | 'common.running';
};

/**
 * 皮肤状态四档（单一事实源，勿再内联复制——审查 B-4）：未加载 → 已隐藏
 * → 已冻结 → 运行中。hidden 由后端按真实窗口可见性下发，frozen 由冻结
 * 集合下发；隐藏恒优先于冻结（隐藏时内容本就不可见）。
 * 返回 { cls, textKey }：只需要样式类的调用方取 .cls，需要文案的取
 * t(textKey)。
 * 返回类型必须显式标注——对象字面量属性会把字面量拓宽成 string，
 * 下游 t() 就失去键校验
 */
export function skinStatus(skin: { loaded?: boolean; hidden?: boolean; frozen?: boolean }): SkinStatus {
  const cls: SkinStatus['cls'] = !skin?.loaded ? 'unloaded'
    : skin.hidden ? 'hidden'
    : skin.frozen ? 'frozen'
    : 'loaded';
  const textKey: SkinStatus['textKey'] = cls === 'unloaded' ? 'common.unloaded'
    : cls === 'hidden' ? 'common.hidden'
    : cls === 'frozen' ? 'common.frozen'
    : 'common.running';
  return { cls, textKey };
}

/** Esc 关闭：window 级 capture keydown；返回解绑函数，关闭后必须调用摘除 */
export function bindEsc(onEsc: () => void): () => void {
  const onKey = (e: KeyboardEvent) => {
    if (e.key === 'Escape') {
      e.preventDefault();
      onEsc();
    }
  };
  window.addEventListener('keydown', onKey, true);
  return () => window.removeEventListener('keydown', onKey, true);
}

/** 点遮罩空白区关闭（点在对话框内部不关） */
export function closeOnMaskClick(overlay: HTMLElement, close: () => void): void {
  overlay.addEventListener('click', (e) => {
    if (e.target === overlay) close();
  });
}

/**
 * 热键录制绑定（设置页全局热键与编辑器皮肤专属热键共用——单一口源，
 * 勿再复制第三份）：点击进入录制态，Esc 取消，Backspace/Delete 清空，
 * 合法组合（≥1 修饰键 + 普通键）调 onSave(combo)（可 async；显示态
 * 由调用方在 onSave 里自绘）。录制期按钮只显短文案 recordingText。
 * 操作提示（Esc 取消等）写在行的描述 hint 里，不进按钮（实机反馈）。
 * 返回 { unbind }——宿主销毁/重绘/防叠开前必须调用，否则 window 级
 * capture 监听残留劫持键盘。
 * 注意：录制期间按下已注册热键仍会真实触发一次显隐切换（全局热键
 * 无法局部屏蔽，已知小怪癖）。
 * 返回的 `{ unbind }` 必须在宿主销毁/重绘/防叠开前调用（原为注释约定，
 * 补类型后曾有调用方把它当 `() => void` 用的误用被类型闸直接拦住）。
 */
export interface HotkeyBinding {
  unbind(): void;
}

export function bindHotkeyCapture(
  btn: HTMLButtonElement,
  { recordingText, onSave }: { recordingText: string; onSave: (combo: string) => void | Promise<void> },
): HotkeyBinding {
  let listener: ((e: KeyboardEvent) => void) | null = null;
  btn.addEventListener('click', () => {
    if (listener) return; // 已在录制中
    const prevText = btn.textContent;
    btn.textContent = recordingText;
    btn.classList.add('active');

    const finish = () => {
      window.removeEventListener('keydown', onKey, true);
      listener = null;
      btn.classList.remove('active');
      btn.textContent = prevText;
    };
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Escape') { finish(); return; }
      if (e.key === 'Backspace' || e.key === 'Delete') {
        finish();
        onSave('');
        return;
      }
      // 单独的修饰键按下不构成组合，继续等
      if (['Control', 'Alt', 'Shift', 'Meta'].includes(e.key)) return;
      const mods: string[] = [];
      if (e.ctrlKey) mods.push('Ctrl');
      if (e.altKey) mods.push('Alt');
      if (e.shiftKey) mods.push('Shift');
      if (e.metaKey) mods.push('Super');
      if (mods.length === 0) return; // 必须带修饰键（裸键会全局劫持打字）
      let key = e.key === ' ' ? 'Space' : e.key;
      if (key.length === 1) key = key.toUpperCase();
      finish();
      onSave([...mods, key].join('+'));
    };
    listener = onKey;
    window.addEventListener('keydown', onKey, true);
  });
  return {
    unbind() {
      if (listener) {
        window.removeEventListener('keydown', listener, true);
        listener = null;
        btn.classList.remove('active');
      }
    },
  };
}

/** 确认弹窗参数（见 confirmDialog） */
export interface ConfirmOpts {
  title: string;
  /** 已含 HTML 的正文（调用方自行保证转义） */
  bodyHtml: string;
  hint?: string;
  confirmText?: string;
  danger?: boolean;
  wide?: boolean;
  onCancel?: () => void;
  onConfirm?: () => void | Promise<void>;
}

/**
 * 确认弹窗工厂。统一行为：Esc 关闭、点遮罩关闭、初始焦点落「取消」
 * （危险操作焦点不放确认键）；danger 时确认按钮加 danger class。
 * 确认点击后先关弹窗再执行 onConfirm（可为 async）；
 * onCancel 仅在未确认关闭（取消按钮 / Esc / 点遮罩）时调用。
 */
export function confirmDialog({ title, bodyHtml, hint, confirmText, danger = false, wide = false, onCancel, onConfirm }: ConfirmOpts): void {
  const overlay = document.createElement('div');
  overlay.className = 'confirm-overlay';
  overlay.innerHTML = `
    <div class="confirm-dialog${wide ? ' wide' : ''}" role="dialog" aria-modal="true"
        aria-label="${escAttr(title)}">
      <div class="confirm-icon${danger ? ' danger' : ''}"><svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10.29 3.86L1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0z"/><line x1="12" y1="9" x2="12" y2="13"/><line x1="12" y1="17" x2="12.01" y2="17"/></svg></div>
      <h3>${title}</h3>
      <p>${bodyHtml}</p>
      ${hint ? `<p class="confirm-hint">${hint}</p>` : ''}
      <div class="confirm-buttons">
        <button class="confirm-btn cancel">${t('common.cancel')}</button>
        <button class="confirm-btn${danger ? ' danger' : ' primary'}">${confirmText}</button>
      </div>
    </div>`;
  document.body.appendChild(overlay);

  // 未确认关闭（取消按钮 / Esc / 点遮罩）
  function close() {
    unbindEsc();
    overlay.remove();
    onCancel?.();
  }
  const unbindEsc = bindEsc(close);
  closeOnMaskClick(overlay, close);

  // 必须限定在本浮层内取按钮：页面上可同时存在别的带 .confirm-btn 的浮层
  //（布局面板的「保存当前」就是 confirm-btn primary），全文档检索会把
  // 确认/取消接到别人身上。
  const cancelBtn = $button('.confirm-btn.cancel', overlay);
  cancelBtn.onclick = close;
  const confirmBtn = $button('.confirm-btn:not(.cancel)', overlay);
  confirmBtn.onclick = async () => {
    unbindEsc();
    overlay.remove();
    await onConfirm?.();
  };
  cancelBtn.focus();
}

/** 表单弹窗字段（见 formDialog） */
export interface FormField {
  key: string;
  label: string;
  value?: string | null;
  placeholder?: string;
  /** 只读展示（如皮肤 id）：看得见、不参与提交值 */
  readonly?: boolean;
}

export interface FormOpts {
  title: string;
  fields: FormField[];
  /** 表单下方的小字说明（如"只影响导出的包"） */
  hint?: string;
  confirmText?: string;
  /** 点确定时拿到可编辑字段的当前值；弹窗已先关闭 */
  onConfirm: (values: Record<string, string>) => void | Promise<void>;
  onCancel?: () => void;
}

/**
 * 表单弹窗工厂（与 confirmDialog 同一套浮层纪律：Esc 关、点遮罩关、
 * 取按钮必须限定在本浮层内——页面上可同时存在别的带 .confirm-btn 的浮层）。
 * 与 confirmDialog 的差别只在：正文是输入框而不是一句话，且初始焦点落
 * 第一个可编辑输入框（填表场景里"取消"不是默认动作），Enter 直接提交。
 * 字段文本一律在本函数内 esc/escAttr，调用方不再拼 HTML。
 */
export function formDialog({ title, fields, hint, confirmText, onConfirm, onCancel }: FormOpts): void {
  const rows = fields.map(f => `
      <label class="form-field">
        <span class="form-label">${esc(f.label)}</span>
        <input class="form-input" data-fkey="${escAttr(f.key)}" type="text"
          value="${escAttr(f.value ?? '')}"
          ${f.placeholder ? `placeholder="${escAttr(f.placeholder)}"` : ''}
          ${f.readonly ? 'readonly' : ''}>
      </label>`).join('');

  const overlay = document.createElement('div');
  overlay.className = 'confirm-overlay';
  overlay.innerHTML = `
    <div class="confirm-dialog wide form-dialog" role="dialog" aria-modal="true"
        aria-label="${escAttr(title)}">
      <h3>${esc(title)}</h3>
      ${hint ? `<p class="form-note">${esc(hint)}</p>` : ''}
      <div class="form-fields">${rows}</div>
      <div class="confirm-buttons">
        <button class="confirm-btn cancel">${esc(t('common.cancel'))}</button>
        <button class="confirm-btn primary">${esc(confirmText ?? t('common.save'))}</button>
      </div>
    </div>`;
  document.body.appendChild(overlay);

  function close() {
    unbindEsc();
    overlay.remove();
    onCancel?.();
  }

  function submit() {
    unbindEsc();
    overlay.remove();
    const values: Record<string, string> = {};
    for (const el of $$('.form-input', overlay)) {
      const key = el.getAttribute('data-fkey');
      if (!key || el.hasAttribute('readonly')) continue;
      values[key] = (el as HTMLInputElement).value;
    }
    void onConfirm(values);
  }

  const unbindEsc = bindEsc(close);
  closeOnMaskClick(overlay, close);
  const cancelBtn = $button('.confirm-btn.cancel', overlay);
  cancelBtn.onclick = close;
  $button('.confirm-btn:not(.cancel)', overlay).onclick = submit;

  // Enter = 提交（表单弹窗的常规预期）；只读框里回车同样提交
  overlay.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.key === 'Enter') {
      e.preventDefault();
      submit();
    }
  });

  const first = $$('.form-input', overlay).find(el => !el.hasAttribute('readonly')) as
    HTMLInputElement | undefined;
  if (first) {
    first.focus();
    first.select();
  } else {
    cancelBtn.focus();
  }
}
