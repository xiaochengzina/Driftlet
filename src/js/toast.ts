/**
 * toast.ts — 全局单例信息提示
 *
 * 同一时刻只显示一条：新提示立即替换旧提示，快速连续操作不会堆叠。
 * 显示 2.2s 后向上淡出（0.2s，见 style.css 的 toastOut），
 * 动画结束后移除元素。
 */
export type ToastType = 'info' | 'success' | 'error';

/** toast 上的一个动作按钮（目前只有命令行操作的「撤销」用） */
export interface ToastAction {
  label: string;
  onClick: () => void | Promise<void>;
}

export interface ToastOpts {
  action?: ToastAction;
  /** 毫秒；带动作时默认放宽到 8s，否则 2.2s 根本来不及点 */
  durationMs?: number;
}

let current: HTMLElement | null = null;
let timer: number | null = null;

export default function showToast(
  msg: string,
  type: ToastType = 'info',
  opts?: ToastOpts,
): void {
  // 新提示替换旧提示，避免堆叠
  if (current) {
    current.remove();
    current = null;
  }
  if (timer) {
    clearTimeout(timer);
    timer = null;
  }

  const el = document.createElement('div');
  el.className = `toast ${type}${opts?.action ? ' with-action' : ''}`;
  // 正文一律走 textContent，不拼 HTML
  const text = document.createElement('span');
  text.className = 'toast-msg';
  text.textContent = msg;
  el.appendChild(text);

  const dismiss = () => {
    if (timer) {
      clearTimeout(timer);
      timer = null;
    }
    if (current === el) current = null;
    el.classList.add('toast-out');
    el.addEventListener('animationend', () => el.remove(), { once: true });
  };

  if (opts?.action) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = 'toast-action';
    btn.textContent = opts.action.label;
    btn.onclick = () => {
      dismiss();
      void opts.action!.onClick();
    };
    el.appendChild(btn);
  }
  document.body.appendChild(el);
  current = el;

  const ms = opts?.durationMs ?? (opts?.action ? 8000 : 2200);
  timer = setTimeout(dismiss, ms);
}
