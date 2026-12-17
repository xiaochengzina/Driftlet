// 全局声明文件（纯脚本，无 import/export ⇒ 顶层接口会并入 lib.dom）。
// 本项目 querySelector 的目标恒为 HTML 元素，故把返回类型收窄到 HTMLElement，
// 免得 90+ 处逐点写 /** @type {HTMLElement} */。
interface Document {
  querySelector(selectors: string): HTMLElement | null;
  querySelectorAll(selectors: string): NodeListOf<HTMLElement>;
}

interface Window {
  __app?: unknown;
  __DESK_PP__?: unknown;
  driftlet?: unknown;
}
