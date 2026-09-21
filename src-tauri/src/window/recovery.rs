//! WebView2 进程崩溃/挂起自愈（一句话职责：每窗挂 `ProcessFailed` 事件，
//! 渲染进程出事时在限频预算内自动 Reload 恢复）。
//!
//! 背景：WebView2 渲染进程崩溃/挂起后页面定格、无任何恢复手段——默认档
//! 下波及单张皮肤，「共享皮肤渲染进程」实验档下波及全部皮肤（一处卡死
//! 拖住同一 renderer 里的所有皮肤）。挂 `ProcessFailed` 事件后：
//!
//! - `RENDER_PROCESS_EXITED`：预算内自动 `Reload()`。Reload 走 `skin://`
//!   协议重新取页，桥随之重注；窗口几何、吸附、穿透、置顶等 HWND 级状态
//!   不动。已知取舍：桥烘焙进 URL query 的建窗期状态（opacity/locked/
//!   resizable）回退到建窗时值——装饰性漂移，手动刷新皮肤即按当前配置重
//!   建，不为此把恢复改成销毁重建（N 窗并发重建生命周期太重，见
//!   docs/关键机制.md 对应条目）。
//! - `RENDER_PROCESS_UNRESPONSIVE`：**按挂起序列去重后**才行动（勿回归，
//!   2026-09 审查 F1）——官方语义是同一次挂起**每隔几秒重复触发**直到恢
//!   复，且建议「事件持续再行动」（瞬时无响应：长脚本/系统繁忙，会自行
//!   恢复，重载反而丢页面瞬态）。口径：距上次事件 ≤ [`UNRESPONSIVE_SEQUENCE_GAP`]
//!   视为同一序列；序列首事件仅 log::info 留痕（不进日志窗），序列内仍
//!   挂起的下一事件才走预算内 Reload；行动后挂起仍持续（Reload 无效）
//!   则每隔 GAP 重试一次，由预算（3 次/10 分钟）兜底上限。**逐事件响应
//!   的已判负形态** = 一次挂起秒级打满预算，共享档下单次挂起就误触永久
//!   回退——与「反复崩溃才回退」的设计前提矛盾。
//! - `BROWSER_PROCESS_EXITED`：整树 WebView2 全灭（含管理器/日志窗），
//!   原地重建环境的状态面太大不自动做——记错误日志请用户重启应用（日志
//!   缓冲在 Rust 侧内存里，浏览器进程死亡不影响记录与事后查看）。
//! - 其余 kind（GPU / utility / frame 渲染进程等）：Chromium 自行轮换，
//!   仅记警告日志留痕。
//!
//! 为什么必须限频：死循环/坏皮肤会「崩溃 → 重载 → 再崩溃」无限振荡。
//! 每窗在 [`RECOVERY_WINDOW`] 内最多自动重载 [`MAX_AUTO_RECOVERIES`] 次，
//! 超限保持现状并在日志给出可行动提示（管理器手动刷新或重启应用）。
//! 预算按窗口 label 计数；建窗/重建路径调 [`reset_recovery_state`] 重置
//!（手动刷新 = 用户已知情重试，额度重新计）。
//!
//! **共享档频繁崩溃的自动回退**：共享渲染进程档下预算耗尽 = 共享
//! renderer 在反复崩溃——把 `share_renderer_process` 落盘关闭并置一次性
//! 通知标记（下次完全重启生效；会话内**无法**拆回独立 renderer——浏览器
//! 参数在环境创建时定型，这正是开关本身要重启生效的原因）。会话内只翻
//! 一次（latch）；管理器下次就绪时 toast 告知（取走即清标记）。
//!
//! 挂接形态（勿回归）：
//! ① **会合式挂接**——`with_webview` 从 worker 线程调用只是投递，闭包
//!    稍后才在主线程跑；若「没跑完就重试」会造成 `add_ProcessFailed` 重复
//!    挂接（它**非幂等**，叠 handler = 一次崩溃多次重载/多行日志/双倍耗
//!    预算）。故每次尝试都用 mpsc 会合等闭包跑完拿到成败，再决定重试。
//! ② 守卫线程持有**建窗时的窗口句柄**而非按 label 重查——快速卸载重建
//!    时旧线程重查 label 会命中新窗，叠挂到新实例上（网页皮肤自动刷新
//!    线程同款教训，见 factory.rs create_skin_window 注释）。
//! ③ 注册挂在 CoreWebView2 对象上，渲染进程轮换（含本模块的 Reload 恢
//!    复）不影响注册，无需重挂；窗口销毁后注册随对象死亡。
//! wry 0.55 的 controller 创建是阻塞式（wait_with_pump），建窗返回后
//! CoreWebView2 已可用，首次尝试即成；重试仅兜极端时序。

#[cfg(target_os = "windows")]
use std::collections::HashMap;
#[cfg(target_os = "windows")]
use std::sync::{LazyLock, Mutex};
#[cfg(target_os = "windows")]
use std::time::{Duration, Instant};

/// 每窗自动重载预算：窗口期内最多这么多次（超限后保持死窗，防振荡）。
#[cfg(target_os = "windows")]
const MAX_AUTO_RECOVERIES: usize = 3;
/// 预算窗口期：早于该时长的历史尝试不再计数（滑动窗口）。
#[cfg(target_os = "windows")]
const RECOVERY_WINDOW: Duration = Duration::from_secs(600);

/// 每 label 的自动重载时间线（滑动窗口计数）。锁不跨锁、持锁极短
///（一次 vec 操作），不参与 lifecycle → install → settings 锁序。
#[cfg(target_os = "windows")]
static RECOVERY_HISTORY: LazyLock<Mutex<HashMap<String, Vec<Instant>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 共享档自动回退的会话内 latch：一次会话最多翻一次开关（翻过后 config
/// 已是关，后续会话由「config 已是关」兜底跳过，不靠本 latch 跨会话）。
/// 已知竞态（记录在案，不加复杂度）：latch 翻转与用户手改开关相隔毫秒级
/// 时，fallback 会覆盖用户刚改的值——结局可辩护（会话仍在崩溃循环中，
/// toast 会解释），见 2026-09 审查 F5。
#[cfg(target_os = "windows")]
static FALLBACK_LATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// 挂起序列去重窗口（模块头注有完整口径）：距上次事件超过此时长 = 上一
/// 次挂起已结束，本次算新序列。
#[cfg(target_os = "windows")]
const UNRESPONSIVE_SEQUENCE_GAP: Duration = Duration::from_secs(60);

/// 每 label 的挂起序列状态：last_seen = 最近一次 UNRESPONSIVE 事件时刻
///（序列延续判定），last_acted = 本序列最近一次行动（Reload）时刻。
#[cfg(target_os = "windows")]
struct UnresponsiveTrack {
    last_seen: Instant,
    last_acted: Option<Instant>,
}

#[cfg(target_os = "windows")]
static UNRESPONSIVE_TRACK: LazyLock<Mutex<HashMap<String, UnresponsiveTrack>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// 挂起事件去重决策（模块头注口径；`now` 参数化供单测驱动合成时间）。
/// 返回 true = 本次事件应行动（走预算内 Reload）。
#[cfg(target_os = "windows")]
fn unresponsive_should_act_at(label: &str, now: Instant) -> bool {
    let mut map = UNRESPONSIVE_TRACK.lock().unwrap_or_else(|e| e.into_inner());
    let continuing = map
        .get(label)
        .is_some_and(|t| now.duration_since(t.last_seen) <= UNRESPONSIVE_SEQUENCE_GAP);
    if !continuing {
        // 新序列首事件：仅留痕（log::info 不进日志窗——瞬时挂起大多自行
        // 恢复，不该丢页面瞬态）
        map.insert(
            label.to_string(),
            UnresponsiveTrack {
                last_seen: now,
                last_acted: None,
            },
        );
        log::info!(
            "WebView2 renderer unresponsive for '{}' — watching (transient hangs recover on their own)",
            label
        );
        return false;
    }
    let Some(track) = map.get_mut(label) else {
        return false; // 上方已确认存在，防御性兜底
    };
    track.last_seen = now;
    match track.last_acted {
        // 序列内仍挂起（首事件后的重复事件）→ 行动
        None => {
            track.last_acted = Some(now);
            true
        }
        // 行动后挂起仍持续超 GAP（Reload 无效）→ 再试（预算兜底上限）
        Some(acted) if now.duration_since(acted) > UNRESPONSIVE_SEQUENCE_GAP => {
            track.last_acted = Some(now);
            true
        }
        // 行动后的静默期内重复事件 → 忽略
        _ => false,
    }
}

#[cfg(target_os = "windows")]
fn unresponsive_should_act(label: &str) -> bool {
    unresponsive_should_act_at(label, Instant::now())
}

/// 限频决策（纯函数，可单测）：剔除窗口期外的历史，预算内则记录本次并
/// 放行；预算耗尽不记录、不放行（下次窗口滑出后再放行）。
#[cfg(target_os = "windows")]
fn recovery_attempt_allowed(history: &mut Vec<Instant>, now: Instant) -> bool {
    history.retain(|t| now.duration_since(*t) < RECOVERY_WINDOW);
    if history.len() < MAX_AUTO_RECOVERIES {
        history.push(now);
        true
    } else {
        false
    }
}

/// 取一次自动恢复额度。返回 (放行否, 窗口期内已用次数含本次)。
#[cfg(target_os = "windows")]
fn take_recovery_budget(label: &str) -> (bool, usize) {
    let mut map = RECOVERY_HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let history = map.entry(label.to_string()).or_default();
    let allowed = recovery_attempt_allowed(history, Instant::now());
    (allowed, history.len())
}

/// 建窗/重建时重置该窗的恢复状态（预算 + 挂起序列跟踪）：手动刷新（销毁
/// 重建）= 用户已知情重试，额度重新计；挂起序列同属旧窗状态须一并清除——
/// 否则重建后 60s 内新窗挂起会被误当旧序列延续、跳过观察期直接 Reload
///（2026-09 复核 N1）。崩溃自动重载不重建窗口，状态自然延续——正是要限
/// 的那个循环。
#[cfg(target_os = "windows")]
pub(crate) fn reset_recovery_state(label: &str) {
    RECOVERY_HISTORY
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(label);
    UNRESPONSIVE_TRACK
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(label);
}

/// ProcessFailed 事件体（UI 线程，COM 回调内——只做取事件 + 记日志 +
/// Reload，不碰 AppState 锁；回退判定自身转 worker 线程）。
#[cfg(target_os = "windows")]
fn on_process_failed(
    label: &str,
    sender: Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2>,
    args: Option<
        webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2ProcessFailedEventArgs,
    >,
    app: &tauri::AppHandle,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    let Some(args) = args else { return };
    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
    if unsafe { args.ProcessFailedKind(&mut kind) }.is_err() {
        return;
    }
    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
        attempt_recovery(label, sender, "crashed", app);
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE {
        // 挂起序列去重（模块头注口径）：同一挂起的重复事件不耗预算
        if unresponsive_should_act(label) {
            attempt_recovery(label, sender, "became unresponsive (sustained)", app);
        }
    } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
        // 浏览器进程死亡 = 整树 webview 全灭（含管理器/日志窗），Reload 无
        // 意义；环境原地重建的状态面（专注模式/冻结集/放置双态…）太大，
        // 不自动做——记日志请用户重启。
        log::error!(
            "WebView2 browser process exited ('{}'): all webviews are dead — please restart Driftlet",
            label
        );
    } else {
        // GPU/utility/frame-renderer 等：Chromium 自行轮换，仅留痕（与视觉
        // 故障对时间线时有用）。
        log::warn!("WebView2 process failure ('{}'), kind={}", label, kind.0);
    }
}

/// 预算内自动重载出事窗口的页面；超限只记日志（可行动提示），共享档下
/// 再触发一次自动回退判定。
#[cfg(target_os = "windows")]
fn attempt_recovery(
    label: &str,
    sender: Option<webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2>,
    reason: &str,
    app: &tauri::AppHandle,
) {
    let (allowed, used) = take_recovery_budget(label);
    if !allowed {
        log::error!(
            "WebView2 renderer {} for '{}' again — auto-reload budget exhausted ({} per {}min); reload it from the manager or restart the app",
            reason,
            label,
            MAX_AUTO_RECOVERIES,
            RECOVERY_WINDOW.as_secs() / 60
        );
        maybe_trigger_sharing_fallback(app, label);
        return;
    }
    log::warn!(
        "WebView2 renderer {} for '{}' — auto-reloading ({}/{})",
        reason,
        label,
        used,
        MAX_AUTO_RECOVERIES
    );
    // sender 就是出事的 CoreWebView2——就地重载（不捕获 webview 进 handler，
    // 避免 handler↔webview 引用环）。浏览器进程已死等场景 Reload 返回
    // Err，仅留痕不升级。
    if let Some(wv) = sender {
        if let Err(e) = unsafe { wv.Reload() } {
            log::error!("auto-reload failed for '{}': {}", label, e);
        }
    }
}

/// 共享档频繁崩溃的自动回退判定（模块头注）：只在「皮肤窗 + 本会话共享
/// 档 + 本会话未翻过」三者同时成立时干活——翻配置落盘的动作放 worker
/// 线程（COM handler 跑在 UI 线程，不许碰 config 锁；锁序纪律）。
#[cfg(target_os = "windows")]
fn maybe_trigger_sharing_fallback(app: &tauri::AppHandle, label: &str) {
    if !label.starts_with("skin-") {
        return; // 管理器/日志窗的崩溃与皮肤共享档无关
    }
    if !crate::window::factory::renderer_sharing() {
        return; // 默认档无「模式」可回退
    }
    if FALLBACK_LATCHED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return; // 本会话已翻过
    }
    let app = app.clone();
    std::thread::spawn(move || {
        crate::commands::apply_renderer_sharing_fallback(&app);
    });
}

/// 会合式挂接（模块头注纪律①）：等 with_webview 闭包真正跑完再判成败。
/// 返回 Some(是否挂上)；None = 闭包未跑成，两条路径：窗口已销毁时
/// with_webview 本身 Ok（消息投递成功）但闭包被静默丢弃 → tx 随闭包
/// Drop → recv 走 Disconnected；事件循环已退出（应用退出中）时
/// with_webview 直接 Err。两者都静默退出（2026-09 审查 F2：勿再把窗毁
/// 路径记成 Err）。
#[cfg(target_os = "windows")]
fn attach_process_failed(window: &tauri::WebviewWindow) -> Option<bool> {
    use tauri::Manager; // app_handle() 来自 Manager trait（函数体内引入，免非 Windows 未用告警）
    let (tx, rx) = std::sync::mpsc::channel();
    let label = window.label().to_string();
    let app = window.app_handle().clone();
    if window
        .with_webview(move |webview| unsafe {
            let ok = (|| {
                let core = webview.controller().CoreWebView2().ok()?;
                // COM 回调里 panic 跨 FFI 边界 unwind = abort——兜
                // catch_unwind（值守环同款防护，2026-09 审查 A2）。
                let handler_label = label.clone();
                let handler_app = app.clone();
                let handler = webview2_com::ProcessFailedEventHandler::create(Box::new(
                    move |sender, args| {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            on_process_failed(&handler_label, sender, args, &handler_app);
                        }))
                        .map_err(|_| {
                            log::error!("ProcessFailed handler panicked for '{}'", handler_label)
                        });
                        Ok(())
                    },
                ));
                let mut token: i64 = 0;
                core.add_ProcessFailed(&handler, &mut token).ok()?;
                Some(())
            })();
            // 闭包侧留痕（2026-09 审查 F4）：若调用方 recv 超时按「会挂上」
            // 处理而不再会合，此处是 attach 失败的唯一留痕点
            if ok.is_none() {
                log::warn!("ProcessFailed attach body failed for '{}'", label);
            }
            let _ = tx.send(ok.is_some());
        })
        .is_err()
    {
        return None; // 事件循环已退出（应用退出中）
    }
    match rx.recv_timeout(Duration::from_secs(5)) {
        Ok(attached) => Some(attached),
        // 主线程淤塞超时：闭包仍在消息队列里，排空后必然执行——此时重试会
        // 叠挂 handler（非幂等），只能按「会挂上」处理（纪律①的另一面）；
        // 闭包内失败有 log::warn 留痕（F4）。
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Some(true),
        // tx 未发送即被丢弃 = 闭包未跑成（窗口/webview 已不在）——静默退出。
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => None,
    }
}

/// 建窗后挂接 ProcessFailed 自愈（每窗一次，守卫线程持有本实例句柄——
/// 模块头注纪律②）。wry 阻塞式建窗下首次尝试即成；失败重试 2 次兜极端
/// 时序，仍不成仅留痕（该窗本次生命周期无自愈，功能不受影响）。
#[cfg(target_os = "windows")]
pub(crate) fn spawn_process_failed_guard(window: &tauri::WebviewWindow) {
    let window = window.clone();
    std::thread::spawn(move || {
        for attempt in 0..3 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(500));
            }
            let Some(attached) = attach_process_failed(&window) else {
                return; // 窗口已销毁——静默退出
            };
            if attached {
                return;
            }
        }
        log::warn!(
            "ProcessFailed guard attach failed for '{}' — crash self-healing off for this window instance",
            window.label()
        );
    });
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;

    /// 全局限频静态被 take_recovery_budget 使用，单函数顺序断言（同
    /// app_log 测试的并行干扰规避）。
    #[test]
    fn recovery_budget_limits_and_slides() {
        let t0 = Instant::now();
        let mut h = Vec::new();
        // 预算内连续放行 3 次
        for i in 0..MAX_AUTO_RECOVERIES {
            assert!(
                recovery_attempt_allowed(&mut h, t0 + Duration::from_secs(i as u64)),
                "attempt {} should be allowed",
                i + 1
            );
        }
        // 第 4 次拒绝，且不污染历史（窗口滑出后仍能放行）
        assert!(!recovery_attempt_allowed(
            &mut h,
            t0 + Duration::from_secs(3)
        ));
        assert_eq!(h.len(), MAX_AUTO_RECOVERIES);
        // 窗口滑过最早一条后放行
        assert!(recovery_attempt_allowed(
            &mut h,
            t0 + RECOVERY_WINDOW + Duration::from_secs(1)
        ));
        // 空历史放行；恰好在窗口边界（== RECOVERY_WINDOW）的记录被剔除
        let mut h2 = vec![t0];
        assert!(recovery_attempt_allowed(&mut h2, t0 + RECOVERY_WINDOW));
    }

    /// 挂起序列去重（2026-09 审查 F1 勿回归）：首事件仅留痕、持续挂起才
    /// 行动、行动后静默期忽略、超 GAP 仍挂起再试、序列结束后重新计。
    /// 静态表按唯一 label 隔离，单函数顺序断言（并行干扰规避同 app_log）。
    #[test]
    fn unresponsive_sequence_dedupes() {
        let label = "test-unresponsive-seq";
        let t0 = Instant::now();
        // 首事件（新序列）：不行动（瞬时挂起大多自行恢复）
        assert!(!unresponsive_should_act_at(label, t0));
        // 序列内重复事件（仍挂起）：行动一次
        assert!(unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(5)
        ));
        // 行动后静默期内的重复事件：忽略
        assert!(!unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(10)
        ));
        assert!(!unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(30)
        ));
        // 行动后仍挂起超 GAP（Reload 无效）：再试一次（预算兜底）
        assert!(unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(70)
        ));
        // 序列结束（最后事件距今 > GAP）→ 新序列首事件：不行动
        assert!(!unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(200)
        ));
        // 新序列内仍挂起：行动
        assert!(unresponsive_should_act_at(
            label,
            t0 + Duration::from_secs(205)
        ));
    }
}
