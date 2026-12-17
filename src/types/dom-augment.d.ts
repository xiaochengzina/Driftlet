// 全局声明文件（纯脚本，无 import/export ⇒ 顶层接口会并入 lib.dom）。
//
// 注意：这里**刻意不覆盖** Document.querySelector——lib.dom 的该方法是泛型签名，
// 接口合并只会多出一个重载且仍优先命中泛型那条，实测对 122 个 Element 属性错误
// 无效（139→135，只消掉了 window.__app 那一类）。DOM 取值的类型化统一走
// dom.js 的 $/$$/$input/$select/$button/$text 助手。

/**
 * 管理器主实例挂在 window 上的最小契约。只声明跨模块真正用到的成员——
 * 类实例不会隐式带索引签名，写 `[k: string]: unknown` 反而让
 * `window.__app = this` 赋值失败，所以这里刻意用窄接口、用到再补。
 */
interface SkinListApi {
  /** 实际签名返回 Promise<boolean>（是否刷到内容），这里按宽松结果声明 */
  refresh(): Promise<unknown> | unknown;
  select?(id: string): unknown;
  bumpPreview?(id: string): unknown;
  confirmDelete?(id: string, name?: string): unknown;
  query?: string;
}

interface DriftletApp {
  rerender(): void | Promise<void>;
  skinList?: SkinListApi;
}

interface Window {
  __app?: DriftletApp | null;
  __DESK_PP__?: unknown;
  driftlet?: unknown;
}
