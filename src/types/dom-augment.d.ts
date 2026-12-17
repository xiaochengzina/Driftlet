// 全局声明文件（纯脚本，无 import/export ⇒ 顶层接口会并入 lib.dom）。
// 本项目 querySelector 的目标恒为 HTML 元素，故把返回类型收窄到 HTMLElement，
// 免得 90+ 处逐点写 /** @type {HTMLElement} */。
interface Document {
  querySelector(selectors: string): HTMLElement | null;
  querySelectorAll(selectors: string): NodeListOf<HTMLElement>;
}

/** 管理器主实例挂在 window 上的最小契约（app.js 的 App 类）。 */
interface DriftletApp {
  rerender(): void | Promise<void>;
  [k: string]: unknown;
}

interface Window {
  __app?: DriftletApp;
  __DESK_PP__?: unknown;
  driftlet?: unknown;
}
