use crate::AppState;
use crate::backup;
use crate::i18n::{Key, tr, trf};
use crate::skin::config;
use crate::skin::loader;
use crate::skin::package;
use crate::skin::settings;
use crate::skin::types::{
    AppConfig, LayoutPreset, LayoutSkin, SkinDetail, SkinGroup, SkinInfo, SkinRuntimeConfig,
    clamp_zoom,
};
use crate::window::factory;
use tauri::{AppHandle, Emitter, Manager};

// ─── Capture Preview ───

/// 管理器专属命令的身份校验：capabilities 只约束核心/插件命令，app 自定义
/// 命令对任何窗口开放——皮肤可经注入桥的 __DESK_PP__.invoke 直达任意命令。
/// 故管理器命令在首行按窗口 label 把关；皮肤合法调用的命令
/// （唯一事实源在 policy.rs 的 COMMAND_POLICIES——Ungated/SkinLabel 档，
/// 勿在此另列清单；曾漏列 open_skin_devtools 而漂移，2026-09 审查 B1）。
fn require_manager(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "main" {
        Ok(())
    } else {
        let lang = window.app_handle().state::<AppState>().lang();
        Err(tr(&lang, Key::ManagerOnly).to_string())
    }
}

#[tauri::command]
pub fn start_skin_drag(window: tauri::WebviewWindow) -> Result<(), String> {
    window.start_dragging().map_err(|e| e.to_string())
}

/// Border-drag resize for skins with window.resizable: the bridge reports
/// the edge/corner zone (pointerdown) and we synthesize the matching
/// WM_NCLBUTTONDOWN(HT*) — DefWindowProc then runs the system modal size
/// loop, same recipe as tao's start_dragging (ReleaseCapture + PostMessage).
#[tauri::command]
pub fn start_skin_resize(window: tauri::WebviewWindow, direction: String) -> Result<(), String> {
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
        HTTOPRIGHT, PostMessageW, WM_NCLBUTTONDOWN,
    };

    let lang = window.app_handle().state::<AppState>().lang();
    let ht = match direction.as_str() {
        "w" => HTLEFT,
        "e" => HTRIGHT,
        "n" => HTTOP,
        "s" => HTBOTTOM,
        "nw" => HTTOPLEFT,
        "ne" => HTTOPRIGHT,
        "sw" => HTBOTTOMLEFT,
        "se" => HTBOTTOMRIGHT,
        other => return Err(trf(&lang, Key::InvalidResizeDirection, &[other])),
    };

    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    unsafe {
        let _ = ReleaseCapture();
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).map_err(|e| format!("GetCursorPos failed: {:?}", e))?;
        // Screen coords packed as signed 16-bit halves.
        let packed = ((pt.y as u16 as u32) << 16) | (pt.x as u16 as u32);
        PostMessageW(
            Some(HWND(hwnd.0 as *mut _)),
            WM_NCLBUTTONDOWN,
            WPARAM(ht as usize),
            LPARAM(packed as isize),
        )
        .map_err(|e| format!("PostMessage failed: {:?}", e))?;
    }
    Ok(())
}

/// Resolve a skin's on-disk directory by scanning (skin id 不一定等于文件夹名)
fn find_skin_dir(state: &AppState, skin_id: &str) -> Option<std::path::PathBuf> {
    loader::scan_skins_directory(&state.skins_dir)
        .into_iter()
        .find(|s| s.id == skin_id)
        .map(|s| s.directory)
}

#[tauri::command]
pub async fn capture_skin_preview(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    // 注意别遮蔽：window 参数是管理器窗，这里取出的是皮肤窗
    let (skin_window, preview_path, lang) = {
        let state = app.state::<AppState>();
        let lang = state.lang();
        let skin_window = state
            .registry
            .get(&skin_id)
            .ok_or_else(|| tr(&lang, Key::PreviewNeedsLoadedSkin).to_string())?;
        let skin_dir = find_skin_dir(&state, &skin_id)
            .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;
        (skin_window, skin_dir.join("preview.png"), lang)
    };

    // 截图内含最长 10s 的同步等待（capture.rs 的 recv_timeout）——
    // 挪 spawn_blocking，不占 async worker
    let preview_path2 = preview_path.clone();
    let lang_static = crate::i18n::normalize(&lang);
    tauri::async_runtime::spawn_blocking(move || {
        crate::capture::capture_webview_to_png(&skin_window, &preview_path2, lang_static)
    })
    .await
    .map_err(|e| trf(&lang, Key::TaskFailed, &[&e.to_string()]))??;
    log::info!(
        "Preview captured for skin '{}' → {:?}",
        skin_id,
        preview_path
    );

    Ok(())
}

// ─── Skin Discovery ───

#[tauri::command]
pub fn list_skins(window: tauri::WebviewWindow, app: AppHandle) -> Result<Vec<SkinInfo>, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let skins = loader::scan_skins_directory(&state.skins_dir);
    let loaded_ids: Vec<String> = state.registry.loaded_ids();
    // 已加载但窗口当前不可见 = 隐藏态（真实窗口状态 is_visible()，
    // 不是热键簿记——Alt+F4 降级隐藏、托盘切换同样落在真实状态上）
    let hidden_ids: Vec<String> = loaded_ids
        .iter()
        .filter(|id| {
            state
                .registry
                .get(id)
                .map(|w| !w.is_visible().unwrap_or(true))
                .unwrap_or(false)
        })
        .cloned()
        .collect();
    Ok(loader::build_skin_info_list(
        &skins,
        &loaded_ids,
        &hidden_ids,
    ))
}

#[tauri::command]
pub fn get_skin_detail(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<SkinDetail, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let skins = loader::scan_skins_directory(&state.skins_dir);
    let skin = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;

    let loaded = state.registry.is_loaded(&skin_id);
    // 同 list_skins：隐藏 = 已加载但窗口当前不可见（真实窗口状态）
    let hidden = loaded
        && state
            .registry
            .get(&skin_id)
            .map(|w| !w.is_visible().unwrap_or(true))
            .unwrap_or(false);
    let mut config = {
        let app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        app_config
            .skin_settings
            .get(&skin_id)
            .cloned()
            .unwrap_or_else(|| SkinRuntimeConfig::from_manifest(&skin.manifest))
    };
    // 面板需要有效值：None = 跟随 skin.json 的 window.resizable 默认
    config.resizable = Some(config.resizable.unwrap_or(skin.manifest.window.resizable));
    // 同上：None = 跟随 manifest 的 window.edge_snap / snap_gap 默认。旧版漏
    // 解析这两项——面板把裸 None 渲染成「关 / 0」，与按 manifest 生效的实际
    // 状态相反（屿族皮肤 manifest 声明 开/20px，面板却显示 关/0，开关与行为
    // 脱节）；snap_gap 过一遍上限钳制，手改 config.json 的越界值不下发面板
    config.edge_snap = Some(config.edge_snap.unwrap_or(skin.manifest.window.edge_snap));
    config.snap_gap = Some(
        config
            .snap_gap
            .unwrap_or(skin.manifest.window.snap_gap)
            .min(crate::window::snap::MAX_SNAP_GAP),
    );
    // 同上：None = 跟随 skin.json 的 window.zoom 默认；手改 config.json
    // 可能注入越界/NaN 值，下发面板前统一过 clamp_zoom
    config.zoom = Some(clamp_zoom(config.zoom.unwrap_or(skin.manifest.window.zoom)));
    // 面板的宽高输入框显示当前实际尺寸 = 基础尺寸 × 有效 zoom
    let z = clamp_zoom(config.zoom.unwrap_or(1.0));
    config.width = ((config.width as f64) * z).round() as u32;
    config.height = ((config.height as f64) * z).round() as u32;
    // 「皮肤设置」页的用户值存在皮肤文件夹的 settings.json
    let overrides = settings::load_skin_settings(&skin.directory);
    let settings_values = loader::effective_settings(&skin.manifest, Some(&overrides));

    // 副本来源三元：原串 + 源显示名 + 源新版本（≠ 记录版本才给 = 可同步）
    let (origin_name, origin_update) = match skin.origin.as_deref().and_then(|o| o.split_once('@'))
    {
        Some((origin_id, origin_ver)) => {
            let source = skins.iter().find(|s| s.id == origin_id);
            let name = source.map(|s| s.manifest.display_name(&lang));
            let update = source
                .and_then(|s| s.manifest.version.clone())
                .filter(|v| v != origin_ver);
            (name, update)
        }
        None => (None, None),
    };

    Ok(SkinDetail {
        id: skin.id.clone(),
        name_zh: skin.manifest.name_zh.clone().unwrap_or_default(),
        name_en: skin.manifest.name_en.clone(),
        author: skin.manifest.author.clone(),
        version: skin.manifest.version.clone(),
        description_zh: skin.manifest.description_zh.clone(),
        description_en: skin.manifest.description_en.clone(),
        directory: skin.directory.to_string_lossy().to_string(),
        loaded,
        hidden,
        frozen: crate::window::factory::is_skin_render_frozen(&skin_id),
        permissions: skin.manifest.permissions.clone(),
        config,
        settings_schema: skin.manifest.settings.clone(),
        settings_values,
        origin: skin.origin.clone(),
        origin_name,
        origin_update,
    })
}

// ─── Skin Lifecycle ───

/// 生命周期互斥：串行化 load/unload/reload/reset（「查存在→注册」非原子，
/// 并发交错会让 registry 与 loaded_skins 状态分叉）。锁序固定：
/// lifecycle_lock → install_lock（install 路径只持 install_lock 且不调
/// 生命周期 impl，无反向路径）。impl 保持无锁——进程内调用方（reload 循环、
/// 安装链路、皮肤右键菜单——审查 M3 后菜单路径也在 spawn 内取这两把锁）
/// 已由外层串行。
pub(crate) async fn lifecycle_guards<'a>(state: &'a AppState) -> (impl Send + 'a, impl Send + 'a) {
    let a = state.lifecycle_lock.lock().await;
    let b = state.install_lock.lock().await;
    (a, b)
}

/// 带生命周期串行锁的 load / unload。所有**非 IPC 入口**（CLI 控制面、撤销）
/// 必须走这两个而不是直调 `_impl`：右键菜单路径是在 spawn 闭包内取锁后调 impl
/// （见 load_skin_impl 头注，审查 M3），绕开锁就会与热重载、管理器加载竞态。
pub(crate) async fn load_skin_guarded(app: AppHandle, skin_id: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    load_skin_impl(app.clone(), skin_id).await
}

/// 见 `load_skin_guarded`。
pub(crate) async fn unload_skin_guarded(app: AppHandle, skin_id: String) -> Result<(), String> {
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    unload_skin_impl(app.clone(), skin_id).await
}

#[tauri::command]
pub async fn load_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    load_skin_guarded(app, skin_id).await
}

/// load_skin 的内部实现。进程内调用方（reload、皮肤右键菜单、包安装）不走
/// IPC、没有可校验的调用窗口——它们的 IPC 入口已各自把关；生命周期串行由
/// lifecycle_guards 保证（菜单路径在 spawn 闭包内取锁——审查 M3 前曾直调
/// 无锁 impl，与热重载/管理器加载可竞态）。
pub(crate) async fn load_skin_impl(app: AppHandle, skin_id: String) -> Result<(), String> {
    log::info!("load_skin called: {}", skin_id);
    let handle = app.clone();
    let sid = skin_id.clone();
    let outer_lang = app.state::<AppState>().lang();

    // Run on blocking thread pool to avoid freezing main thread
    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let lang = state.lang();

        if state.registry.is_loaded(&sid) {
            return Err(tr(&lang, Key::SkinAlreadyLoaded).to_string());
        }

        let skins = loader::scan_skins_directory(&state.skins_dir);
        let skin = skins
            .iter()
            .find(|s| s.id == sid)
            .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[sid.as_str()]))?
            .clone();

        let config = {
            let app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
            app_config
                .skin_settings
                .get(&sid)
                .cloned()
                .unwrap_or_else(|| SkinRuntimeConfig::from_manifest(&skin.manifest))
        };

        log::debug!("Creating skin window for: {}", sid);
        let window = factory::create_skin_window(&handle, &skin, &config)?;

        state.registry.register(sid.clone(), window);

        {
            let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
            if !app_config.loaded_skins.contains(&sid) {
                app_config.loaded_skins.push(sid.clone());
            }
            app_config
                .skin_settings
                .entry(sid.clone())
                .or_insert(config);
            // 先改运行时后落盘：此刻窗口已建并注册，落盘失败不回滚窗口
            //（不把用户刚点开的皮肤又关掉），但运行时与磁盘已相反——重启
            // 后该皮肤不会自动加载。必须留补偿日志，否则状态分叉无从排查。
            if let Err(e) = config::save_config(&state.config_dir, &app_config) {
                log::error!(
                    "compensating: skin '{}' window is live but config save failed: {}",
                    sid,
                    e
                );
                return Err(trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]));
            }
        }

        log::info!("Skin loaded: {}", sid);
        let _ = handle.emit_to("main", "skin-loaded", &sid);
        // 可见性漏斗过一遍：热键全隐藏后 reload/load 会把新窗无条件 show
        // （可见性无旗标、按真实窗口状态推导），托盘勾选与「已隐藏」徽标
        // 按真实状态即时同步，不靠簿记
        crate::hotkey::sync_tray_toggle_item(&handle);
        Ok(())
    })
    .await
    .map_err(|e| trf(&outer_lang, Key::TaskFailed, &[&e.to_string()]))?
}

#[tauri::command]
pub async fn unload_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    unload_skin_guarded(app, skin_id).await
}

/// unload_skin 的内部实现（进程内调用见 load_skin_impl 注释）。
pub(crate) async fn unload_skin_impl(app: AppHandle, skin_id: String) -> Result<(), String> {
    let handle = app.clone();
    let sid = skin_id.clone();
    let outer_lang = app.state::<AppState>().lang();

    tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let lang = state.lang();
        let label = factory::skin_window_label(&sid);

        // 皮肤未加载时明确报错，而非静默成功
        if !state.registry.is_loaded(&sid) {
            return Err(tr(&lang, Key::SkinNotLoaded).to_string());
        }

        // 出场淡出：可见窗口先播透明度动画再销毁（阻塞 150ms，本闭包就在
        // 阻塞线程上；不可见窗口内部直接跳过）。必须在 destroy 之前——
        // reload 紧随按同 label 重建。
        factory::fade_out_for_destroy(&handle, &sid);

        factory::destroy_skin_window(&handle, &label)?;
        state.registry.unregister(&sid);
        factory::clear_skin_menu_items(&sid); // 自定义右键菜单项随窗口生命周期清除

        {
            let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
            app_config.loaded_skins.retain(|id| id != &sid);
            // 与 load 同理：窗口已销毁、注册已摘除，落盘失败不回滚运行时，
            // 但磁盘上还记着「已加载」——重启后该皮肤会被重新自动加载。
            // 留补偿日志标记这次分叉。
            if let Err(e) = config::save_config(&state.config_dir, &app_config) {
                log::error!(
                    "compensating: skin '{}' window is gone but config save failed: {}",
                    sid,
                    e
                );
                return Err(trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]));
            }
        }

        log::info!("Skin unloaded: {}", sid);
        let _ = handle.emit_to("main", "skin-unloaded", &sid);
        // 与 load 对称过显隐漏斗：加载集变了，托盘「皮肤显隐」子菜单
        // 要摘掉该皮肤行（不同步的话残留项点击空转——2026-09 审查 A2）。
        // reload 路径会经此处 + load 各同步一次（中途菜单短暂重建——
        // 菜单未弹出时重建不可见，可接受）
        crate::hotkey::sync_tray_toggle_item(&handle);
        Ok(())
    })
    .await
    .map_err(|e| trf(&outer_lang, Key::TaskFailed, &[&e.to_string()]))?
}

#[tauri::command]
pub async fn reload_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    reload_skin_impl(app.clone(), skin_id).await
}

/// reload_skin 的内部实现（进程内调用见 load_skin_impl 注释）。
pub(crate) async fn reload_skin_impl(app: AppHandle, skin_id: String) -> Result<(), String> {
    let was_loaded = {
        let state = app.state::<AppState>();
        state.registry.is_loaded(&skin_id)
    };

    if was_loaded {
        unload_skin_impl(app.clone(), skin_id.clone()).await?;
    }
    load_skin_impl(app, skin_id).await
}

// ─── 批量并发加载/卸载 ───
//
// 多个皮肤同时上屏的共用漏斗（启动自载 / 专注模式恢复 / 布局套用 /
// 备份导入 / 托盘全部重载 / 管理器组批量）。串行 await 链把「上一窗
// 全部落地」串进「下一窗开始建」——逐窗登场感由此而来；并发后每皮肤
// 一个任务（内部 spawn_blocking 建窗），各窗的创建消息在主线程消息泵
// 上背靠背处理，WebView2 初始化各自异步推进，窗口近似同批亮相（入场
// 淡入由桥 CSS 烘焙兜底，见 factory.rs 淡入淡出模块头注）。
//
// 锁语义不变：load/unload/reload_skin_impl 自身无锁，生命周期串行化由
// 调用方持有的 lifecycle_guards 保证——本函数只是把「锁内的一串 await」
// 改成「锁内的一批并发」，不同时机的两批操作依旧不交错。

/// run_skins_concurrent 的操作种类
#[derive(Clone, Copy)]
pub(crate) enum SkinBatchOp {
    Load,
    Unload,
    Reload,
}

/// 同批皮肤操作的并发扇出与结果归集（唯一入口——扇出/按序 join/
/// 结果归集只此一份，调用方按 op 选 load/unload/reload impl）。
/// 返回逐皮肤结果（顺序与入参一致）。
pub(crate) async fn run_skins_concurrent(
    app: AppHandle,
    skin_ids: Vec<String>,
    op: SkinBatchOp,
) -> Vec<(String, Result<(), String>)> {
    let mut handles = Vec::with_capacity(skin_ids.len());
    for id in skin_ids {
        let handle = app.clone();
        let sid = id.clone();
        handles.push((
            id,
            tauri::async_runtime::spawn(async move {
                match op {
                    SkinBatchOp::Load => load_skin_impl(handle, sid).await,
                    SkinBatchOp::Unload => unload_skin_impl(handle, sid).await,
                    SkinBatchOp::Reload => reload_skin_impl(handle, sid).await,
                }
            }),
        ));
    }
    let mut out = Vec::with_capacity(handles.len());
    for (id, h) in handles {
        match h.await {
            Ok(r) => out.push((id, r)),
            Err(e) => out.push((id, Err(format!("batch task join failed: {}", e)))),
        }
    }
    out
}

/// 批量加载/卸载的返回（组批量操作的计数反馈）
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct BatchOutcome {
    pub ok: u32,
    pub failed: u32,
}

/// 逐皮肤结果 → 计数（失败项留日志——与既有串行循环的 log::warn 同款）
fn batch_outcome(action: &str, results: Vec<(String, Result<(), String>)>) -> BatchOutcome {
    let mut o = BatchOutcome { ok: 0, failed: 0 };
    for (id, r) in results {
        match r {
            Ok(()) => o.ok += 1,
            Err(e) => {
                o.failed += 1;
                log::warn!("batch {}: '{}' failed: {}", action, id, e);
            }
        }
    }
    o
}

/// 组批量加载（管理器）：单命令整批并发建窗、近似同批亮相，取代前端
/// 逐皮肤串行 invoke（每窗都等上一窗全部落地——逐窗登场的来源）。
#[tauri::command]
pub async fn load_skins(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_ids: Vec<String>,
) -> Result<BatchOutcome, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    Ok(batch_outcome(
        "load",
        run_skins_concurrent(app.clone(), skin_ids, SkinBatchOp::Load).await,
    ))
}

/// 批量卸载的唯一实现（进程内单一入口）：管理器命令与托盘「卸载所有皮肤」
/// 共用。skin_ids = None = 取锁**之后**再快照全部已加载皮肤——与
/// reload_all_skins 同口径，等锁期间新加载的皮肤不会被漏掉（审查 A-8），
/// 也杜绝了托盘侧再抄一份锁/扇出（审查 B-1）。
pub(crate) async fn unload_skins_impl(
    app: AppHandle,
    skin_ids: Option<Vec<String>>,
) -> BatchOutcome {
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    let ids = skin_ids.unwrap_or_else(|| state.registry.loaded_ids());
    batch_outcome(
        "unload",
        run_skins_concurrent(app.clone(), ids, SkinBatchOp::Unload).await,
    )
}

/// 组批量卸载（管理器）：同 load_skins 的并发口径，全部皮肤一起淡出。
#[tauri::command]
pub async fn unload_skins(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_ids: Vec<String>,
) -> Result<BatchOutcome, String> {
    require_manager(&window)?;
    Ok(unload_skins_impl(app, Some(skin_ids)).await)
}

// ─── Configuration ───

/// skin_settings 条目播种：缺条目时按 manifest 默认值建（or_default 会播种
/// 硬编码的 300×200/opacity 1.0，静默覆盖 skin.json 声明的默认尺寸/透明度/
/// 放置态——manifest 才是作者意图）。皮肤已删时回退 or_default（各命令入口
/// 已验存在性，此分支理论不可达）。
fn runtime_entry_or_manifest<'a>(
    state: &AppState,
    app_config: &'a mut AppConfig,
    skin_id: &str,
) -> &'a mut SkinRuntimeConfig {
    if app_config.skin_settings.contains_key(skin_id) {
        return app_config.skin_settings.get_mut(skin_id).unwrap();
    }
    let manifest = loader::scan_skins_directory(&state.skins_dir)
        .into_iter()
        .find(|s| s.id == skin_id)
        .map(|s| s.manifest);
    let entry = app_config.skin_settings.entry(skin_id.to_string());
    match manifest {
        Some(m) => entry.or_insert_with(|| SkinRuntimeConfig::from_manifest(&m)),
        None => entry.or_default(),
    }
}

/// 窗口属性变更广播（**单一汇聚点**——任何修改窗口属性的路径都必须经
/// set_skin_*_impl 落地从而必经这里，勿旁路；完备性有测试钉住）：
/// 1. 管理器：`emit_to("main", "window-config-changed", { skinId, key, value })`
///    ——不问皮肤加载态（配置已持久化，打开中的编辑器要反映持久态）；
///    右键菜单 / 皮肤自控（skin_set_window_config）/ 面板自身三路同此通道，
///    口径天然一致（面板发起的变更回显同值，幂等无害）。value = 应用后的
///    有效值（钳制后）。
/// 2. 皮肤自身：已加载时 eval 派发 `desk-window-config-changed`（皮肤 API 面）。
///
/// 拖拽/边框缩放引起的位置尺寸变化**不在此列**——那是皮肤自己拖的（它知道），
/// 且 Moved/Resized 防抖通道（skin-moved / skin-resized）不宜洪泛。
fn emit_window_config_changed(app: &AppHandle, skin_id: &str, key: &str, value: serde_json::Value) {
    // 管理器广播先行：皮肤未加载时 eval 无处投递，但持久化配置已变，打开中的
    // 编辑器必须同步（面板显示脱节事故的教训——事件不能只发皮肤侧）
    let _ = app.emit_to(
        "main",
        "window-config-changed",
        serde_json::json!({
            "skinId": skin_id,
            "key": key,
            "value": value,
        }),
    );
    let state = app.state::<AppState>();
    let Some(win) = state.registry.get(skin_id) else {
        return;
    };
    let detail = serde_json::json!({ "key": key, "value": value });
    let Ok(detail_json) = serde_json::to_string(&detail) else {
        return;
    };
    let _ = win.eval(format!(
        "document.dispatchEvent(new CustomEvent('desk-window-config-changed',{{detail:{}}}));",
        detail_json
    ));
}

#[tauri::command]
pub fn set_skin_opacity(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    opacity: f64,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_opacity_impl(&app, &skin_id, opacity)
}

/// set_skin_opacity 的进程内实现（皮肤控制命令 skin_set_window_config 复用，
/// 勿复制第三份）。已加载才可调（运行态 eval 需要窗口）。
pub(crate) fn set_skin_opacity_impl(
    app: &AppHandle,
    skin_id: &str,
    opacity: f64,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;

    // NaN 防线（与 clamp_zoom 同口径）：NaN 穿透 clamp 会落盘成 JSON null，
    // 整份配置读回时 opacity 字段失守回落默认
    let clamped = if opacity.is_finite() {
        opacity.clamp(crate::skin::types::MIN_OPACITY, 1.0)
    } else {
        1.0
    };
    window
        .eval(format!(
            "document.documentElement.style.opacity = '{}';",
            clamped
        ))
        .map_err(|e| format!("opacity: {}", e))?;

    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        runtime_entry_or_manifest(&state, &mut app_config, skin_id).opacity = clamped;
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    #[cfg(target_os = "windows")]
    factory::force_clean_skin_window(&window);

    emit_window_config_changed(app, skin_id, "opacity", serde_json::json!(clamped));
    Ok(())
}

/// 窗口放置双态（「窗口」页分段选择）：top = 置顶 / desktop = 贴桌面。
/// 两标志恰好一真（与 normalize_mode_flags 同规则）。两个方向都是
/// 原位翻转——整窗重建（reload）会重置皮肤的 JS 运行时状态（计时器
/// 等被打断）：
///   桌面 → 置顶：先 unpin 再置顶（pin 的 HWND_BOTTOM 会剥掉后设的
///     WS_EX_TOPMOST，顺序不能反）；
///   置顶 → 桌面：先 set_always_on_top(false)（tao 内部标志同步、
///     HWND_NOTOPMOST）再 pin——pin 立即落 HWND_BOTTOM 并登记进
///     250ms 值守环（desktop.rs），环对 TOPMOST 残留、TOOLWINDOW 位
///     漂移、z 序脱胶全部自愈，终态与建窗时 pin 完全一致（Win+D 行为
///     不受影响——值守环无切换状态机，认登记不认路径）。
/// 皮肤未加载时仅持久化，下次建窗生效。
#[tauri::command]
pub async fn set_skin_placement(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    placement: String,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_placement_impl(&app, &skin_id, &placement)
}

/// set_skin_placement 的进程内实现（皮肤控制命令复用）。
pub(crate) fn set_skin_placement_impl(
    app: &AppHandle,
    skin_id: &str,
    placement: &str,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();

    let (aot, od) = match placement {
        "top" => (true, false),
        "desktop" => (false, true),
        other => return Err(trf(&lang, Key::InvalidPlacement, &[other])),
    };

    // 持久化前先确认皮肤仍在盘上（对齐 set_skin_zoom）：皮肤已被删除时
    // or_default 会为一个不存在的 id 播种配置项
    let skin_exists = loader::scan_skins_directory(&state.skins_dir)
        .iter()
        .any(|s| s.id == skin_id);
    if !skin_exists {
        return Err(trf(&lang, Key::SkinNotFound, &[skin_id]));
    }

    // Capture the current on-screen position before any reload, so switching
    // placement doesn't make the skin jump back to stale config coordinates.
    let current_pos = {
        if let Some(window) = state.registry.get(skin_id) {
            if let Ok(pos) = window.outer_position() {
                window.scale_factor().ok().map(|sf| {
                    (
                        (pos.x as f64 / sf).round() as i32,
                        (pos.y as f64 / sf).round() as i32,
                    )
                })
            } else {
                None
            }
        } else {
            None
        }
    };

    let was_desktop = {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        if let Some((x, y)) = current_pos {
            entry.x = Some(x);
            entry.y = Some(y);
        }
        let was = entry.on_desktop;
        entry.always_on_top = aot;
        entry.on_desktop = od;
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
        was
    };

    // 放置态无变化（重复点当前档）：配置已落盘（含上面捕获的现场坐标），
    // 窗口无需任何动作，直接返回——不整窗重建
    if was_desktop == od {
        return Ok(());
    }

    // 操作流水：放置切换不再汇聚 load/unload（原位翻转），在此单点记一行
    log::info!("Skin placement switched: {} -> {}", skin_id, placement);

    if !state.registry.is_loaded(skin_id) {
        return Ok(());
    }

    // 窗口原位翻转失败 → 配置回滚到翻转前并落盘（先存后改不回滚 = 配置说
    // 已翻转、窗口没动的三方分歧，审查 F4-B；快捷开关段让它一键可达后
    // 暴露面变大）
    let op_result: Result<(), String> = (|| {
        // 桌面 → 置顶：先 unpin 再置顶（pin 的 HWND_BOTTOM 会剥掉后设的位）
        if aot && was_desktop {
            if let Some(window) = state.registry.get(skin_id) {
                #[cfg(target_os = "windows")]
                if let Ok(hwnd) = window.hwnd() {
                    app.state::<AppState>()
                        .pinner
                        .unpin(skin_id, hwnd.0 as isize);
                }
                window
                    .set_always_on_top(true)
                    .map_err(|e| format!("{}", e))?;
                #[cfg(target_os = "windows")]
                factory::force_clean_skin_window(&window);
            }
            emit_window_config_changed(app, skin_id, "placement", serde_json::json!("top"));
            return Ok(());
        }

        // 置顶 → 桌面：先退置顶再 pin（原位翻转，不再 reload——整窗重建
        // 会重置皮肤 JS 运行时状态）。pin 的落底与登记即建窗时同一路径
        if !aot && !was_desktop {
            if let Some(window) = state.registry.get(skin_id) {
                window
                    .set_always_on_top(false)
                    .map_err(|e| format!("{}", e))?;
                #[cfg(target_os = "windows")]
                if let Ok(hwnd) = window.hwnd() {
                    app.state::<AppState>().pinner.pin(skin_id, hwnd.0 as isize);
                }
                #[cfg(target_os = "windows")]
                factory::force_clean_skin_window(&window);
            }
            emit_window_config_changed(app, skin_id, "placement", serde_json::json!("desktop"));
            return Ok(());
        }
        Ok(())
    })();
    if let Err(e) = op_result {
        let mut app_config = state.config.lock().unwrap_or_else(|e2| e2.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        entry.always_on_top = !was_desktop;
        entry.on_desktop = was_desktop;
        let _ = config::save_config(&state.config_dir, &app_config);
        return Err(e);
    }

    Ok(())
}

/// 「复位到屏幕内」按钮（「窗口」页操作区）：皮肤完全出屏（拔外接屏 /
/// DPI 拓扑变更后窗口落在不可见区域）时拉回主显示器工作区边缘；在屏
/// 则不动作。返回是否发生了移动，前端据此 toast。未加载返回 false。
/// 仅管理器可调；皮肤自身无此入口（它无法感知自己的出屏态）。
#[cfg(target_os = "windows")]
#[tauri::command]
pub fn bring_skin_onscreen(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<bool, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let Some(skin_win) = state.registry.get(&skin_id) else {
        return Ok(false);
    };
    let Some((x, y)) = factory::offscreen_target(&skin_win) else {
        return Ok(false);
    };
    skin_win
        .set_position(tauri::PhysicalPosition::new(x, y))
        .map_err(|e| format!("{}", e))?;
    log::info!(
        "Skin '{}' brought on screen via panel button: ({}, {})",
        skin_id,
        x,
        y
    );
    Ok(true)
}

/// 鼠标穿透开关（「窗口」页）：开启后皮肤不再响应鼠标（点击/滚动直达下层
/// 窗口或桌面），要交互只能先回管理器关掉。皮肤已加载时原位翻转——先按
/// HWND 登记（无边框子类随即放行 TRANSPARENT|LAYERED），再由 tao 的
/// set_ignore_cursor_events 置位；顺序不能反，否则位会被子类摘回。
/// 皮肤未加载时仅持久化，下次建窗（create_skin_window）生效。
#[tauri::command]
pub fn set_skin_click_through(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_click_through_impl(&app, &skin_id, on)
}

/// set_skin_click_through 的进程内实现（皮肤控制命令复用）。
/// 皮肤未加载时仅持久化，下次建窗（create_skin_window）生效。
pub(crate) fn set_skin_click_through_impl(
    app: &AppHandle,
    skin_id: &str,
    on: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();

    // 持久化前先确认皮肤仍在盘上（对齐 set_skin_zoom）：皮肤已被删除时
    // or_default 会为一个不存在的 id 播种配置项
    let skin_exists = loader::scan_skins_directory(&state.skins_dir)
        .iter()
        .any(|s| s.id == skin_id);
    if !skin_exists {
        return Err(trf(&lang, Key::SkinNotFound, &[skin_id]));
    }

    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        entry.click_through = on;
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    if let Some(window) = state.registry.get(skin_id) {
        #[cfg(target_os = "windows")]
        if let Ok(hwnd) = window.hwnd() {
            factory::set_passthrough_hwnd(hwnd.0 as isize, on);
        }
        window
            .set_ignore_cursor_events(on)
            .map_err(|e| format!("{}", e))?;
        // 关闭时让子类立刻把位剥净（开启时是无操作），避免等下一个清理周期。
        #[cfg(target_os = "windows")]
        factory::force_clean_skin_window(&window);
    }

    emit_window_config_changed(app, skin_id, "click_through", serde_json::json!(on));
    Ok(())
}

/// 位置/尺寸的钳制范围（逻辑像素）：IPC 入口统一把关，防离谱值把窗口
/// 扔到屏幕外或撑爆桌面。
const MAX_COORD: i32 = 32767;

#[tauri::command]
pub fn set_skin_position(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    x: i32,
    y: i32,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_position_impl(&app, &skin_id, x, y)
}

/// set_skin_position 的进程内实现（皮肤控制命令复用）。已加载才可调。
pub(crate) fn set_skin_position_impl(
    app: &AppHandle,
    skin_id: &str,
    x: i32,
    y: i32,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;
    let x = x.clamp(-MAX_COORD, MAX_COORD);
    let y = y.clamp(-MAX_COORD, MAX_COORD);
    // Config and UI store logical pixels.
    window
        .set_position(tauri::LogicalPosition::new(x as f64, y as f64))
        .map_err(|e| format!("{}", e))?;

    let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
    entry.x = Some(x);
    entry.y = Some(y);
    config::save_config(&state.config_dir, &app_config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    drop(app_config);

    emit_window_config_changed(
        app,
        skin_id,
        "position",
        serde_json::json!({ "x": x, "y": y }),
    );
    Ok(())
}

#[tauri::command]
pub fn set_skin_size(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    width: u32,
    height: u32,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_size_impl(&app, &skin_id, width, height)
}

/// set_skin_size 的进程内实现（皮肤控制命令复用）。已加载才可调。
/// 入参 = 当前实际尺寸（zoom ≠ 100% 时的所见大小）；配置里持久化
/// 的仍是 100% 基础尺寸 = 实际 ÷ 有效 zoom。
pub(crate) fn set_skin_size_impl(
    app: &AppHandle,
    skin_id: &str,
    width: u32,
    height: u32,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;
    let width = width.clamp(1, crate::skin::types::MAX_DIMENSION);
    let height = height.clamp(1, crate::skin::types::MAX_DIMENSION);
    // Config and UI store logical pixels (same convention as position and
    // as create_skin_window's inner_size).  PhysicalSize would disagree with
    // the creation size on scaled displays and "revert" on every reload.
    let zoom = effective_zoom(&state, skin_id);
    window
        .set_size(tauri::LogicalSize::new(width as f64, height as f64))
        .map_err(|e| format!("{}", e))?;

    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        entry.width = ((width as f64) / zoom).round() as u32;
        entry.height = ((height as f64) / zoom).round() as u32;
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    // 事件语义与面板输入一致：所见实际尺寸（基础 × zoom 前的入参）
    emit_window_config_changed(
        app,
        skin_id,
        "size",
        serde_json::json!({ "width": width, "height": height }),
    );
    Ok(())
}

/// Reset one skin's persisted data — both the window config (opacity, mode,
/// position/size, lock) and the custom settings. Dropping the whole
/// `skin_settings` entry plus deleting the skin folder's `settings.json`
/// reverts everything to the skin.json defaults.
/// A loaded skin is reloaded so its window picks up the defaults (position,
/// size, and the rebaked __DESK_PP__.settings) right away.
#[tauri::command]
pub async fn reset_skin_config(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    // 生命周期互斥：重置（删配置 + 重载）与并发 load/unload 不得交错；
    // install_lock 同取——导入/安装/卸载（持 install_lock）换目录期间重置
    // 不得插进来（审查 A-M1：曾只持 lifecycle_lock，与 install 族无互斥）
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;
    // 先删 settings 文件再删配置落盘：反向顺序下后者失败会「重置做一半」；
    // 文件删除失败仅告警（重置语义已达，残留文件下次写设置时覆盖）
    {
        let state = app.state::<AppState>();
        // settings_lock：与 skin_set_setting 的 load→save 互斥——否则交错时
        // 已删文件被在途写回「复活」（审查 A-M1；锁序 lifecycle→install→settings）
        let _settings_guard = state
            .settings_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(skin_dir) = find_skin_dir(&state, &skin_id) {
            // 衍生文件一并删：.bak 是损坏备份、.tmp 是原子写残留——重置后
            // 不该再有旧设置的任何痕迹
            for name in [
                settings::SETTINGS_FILENAME.to_string(),
                format!("{}.bak", settings::SETTINGS_FILENAME),
                format!("{}.tmp", settings::SETTINGS_FILENAME),
            ] {
                match std::fs::remove_file(skin_dir.join(&name)) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => log::warn!("reset_skin_config: remove {} failed: {}", name, e),
                }
            }
        }
    }
    {
        let state = app.state::<AppState>();
        let lang = state.lang();
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        app_config.skin_settings.remove(&skin_id);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    if app.state::<AppState>().registry.is_loaded(&skin_id) {
        reload_skin_impl(app.clone(), skin_id.clone()).await?;
        // reload_skin recreates the window — force-clean the new one
        let state = app.state::<AppState>();
        if let Some(window) = state.registry.get(&skin_id) {
            #[cfg(target_os = "windows")]
            factory::force_clean_skin_window(&window);
        }
    }

    Ok(())
}

// ─── Custom Skin Settings ───

#[tauri::command]
pub fn set_skin_custom_setting(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    key: String,
    value: serde_json::Value,
) -> Result<(), String> {
    require_manager(&window)?;
    write_skin_custom_setting(&app, skin_id, key, value).map(|_| ())
}

/// set_skin_custom_setting 的进程内实现（CLI 控制面走这条，不经过 IPC）。
/// 返回该 key **被覆盖前**的值：None 表示原先没有覆盖项（回到清单默认），
/// CLI 的撤销栈据此决定逆操作是「写回旧值」还是「删掉覆盖项」。
pub(crate) fn write_skin_custom_setting(
    app: &AppHandle,
    skin_id: String,
    key: String,
    value: serde_json::Value,
) -> Result<Option<serde_json::Value>, String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let skins = loader::scan_skins_directory(&state.skins_dir);
    let skin = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;
    let def = skin
        .manifest
        .settings
        .iter()
        .find(|d| d.key == key)
        .ok_or_else(|| {
            trf(
                &lang,
                Key::SkinHasNoSetting,
                &[skin_id.as_str(), key.as_str()],
            )
        })?;

    let value = validate_custom_setting(def, &value, &lang)?;
    let skin_dir = skin.directory.clone();

    // 覆盖值写进皮肤文件夹的 settings.json，不再触碰全局 config。
    // 持锁覆盖 load→save 全程：settings.json 有两个写入方（管理器与皮肤
    // 自身的 skin_set_setting），不持锁会互相丢更新。
    let _guard = state
        .settings_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut overrides = settings::load_skin_settings(&skin_dir);
    let prev = overrides.get(&key).cloned();
    overrides.insert(key.clone(), value.clone());
    settings::save_skin_settings(&skin_dir, &overrides)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    drop(_guard);
    // 只记 key 不记 value：够用且不会把 password 类设置值写进日志
    log::info!("Skin setting changed: {} key={}", skin_id, key);

    push_skin_setting(&state, &skin_id, &key, &value);
    Ok(prev)
}

/// 清除某项的覆盖值，回到 skin.json 声明的默认（CLI 撤销「原先没有覆盖项」
/// 的那一步）。与 set 一样持 settings_lock，并推给活窗口生效。
pub(crate) fn clear_skin_custom_setting(
    app: &AppHandle,
    skin_id: String,
    key: String,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let skins = loader::scan_skins_directory(&state.skins_dir);
    let skin = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;
    if !skin.manifest.settings.iter().any(|d| d.key == key) {
        return Err(trf(
            &lang,
            Key::SkinHasNoSetting,
            &[skin_id.as_str(), key.as_str()],
        ));
    }
    let skin_dir = skin.directory.clone();
    let manifest = &skin.manifest;

    let _guard = state
        .settings_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut overrides = settings::load_skin_settings(&skin_dir);
    overrides.remove(&key);
    settings::save_skin_settings(&skin_dir, &overrides)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    // 推给窗口的必须是「删掉覆盖项之后」的有效值，即清单默认值
    let effective = loader::effective_settings(manifest, Some(&overrides));
    let value = effective
        .get(&key)
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    drop(_guard);
    log::info!("Skin setting cleared: {} key={}", skin_id, key);

    push_skin_setting(&state, &skin_id, &key, &value);
    Ok(())
}

/// 把新值推给活窗口，让它不重载就生效：改写烘焙的 __DESK_PP__.settings
/// 并派发 desk-setting-changed。key/value 一律经 serde 序列化成 JSON 字面量
/// 再拼进脚本，不拼接原文（防注入）。未加载的皮肤没有窗口，跳过即可。
fn push_skin_setting(state: &AppState, skin_id: &str, key: &str, value: &serde_json::Value) {
    let Some(window) = state.registry.get(skin_id) else {
        return;
    };
    let Ok(key_json) = serde_json::to_string(key) else {
        return;
    };
    let Ok(val_json) = serde_json::to_string(value) else {
        return;
    };
    let script = format!(
        "(function(){{var k={key},v={val};var b=window.__DESK_PP__;if(b){{b.settings=b.settings||{{}};b.settings[k]=v;}}document.dispatchEvent(new CustomEvent('desk-setting-changed',{{detail:{{key:k,value:v}}}}));}})();",
        key = key_json,
        val = val_json
    );
    let _ = window.eval(&script);
}

/// Validate / coerce a custom setting value against its declared kind.
/// Shared by the manager command (`set_skin_custom_setting`) and the
/// skin-facing command (`skin_api::skin_set_setting`).
pub(crate) fn validate_custom_setting(
    def: &crate::skin::types::SkinSettingDef,
    value: &serde_json::Value,
    lang: &str,
) -> Result<serde_json::Value, String> {
    use crate::skin::types::SkinSettingKind;
    use serde_json::Value;
    // 列表类设置的内部上限（刻意不暴露给用户：条数到顶添加按钮直接消失、
    // 超长项静默截断）——tasklist/todolist/datetasklist 三分支共用（2026-09
    // 全库审查 S-3：原三分支各自重复定义，提到 match 外一处）
    const MAX_TASKS: usize = 500;
    const MAX_ITEM_LEN: usize = 200;
    match def.kind {
        SkinSettingKind::Boolean => value
            .as_bool()
            .map(Value::Bool)
            .ok_or_else(|| trf(lang, Key::SettingNeedsBool, &[def.key.as_str()])),
        SkinSettingKind::Number | SkinSettingKind::Slider | SkinSettingKind::Stepper => {
            let mut n = value
                .as_f64()
                .ok_or_else(|| trf(lang, Key::SettingNeedsNumber, &[def.key.as_str()]))?;
            if let Some(min) = def.min {
                n = n.max(min);
            }
            if let Some(max) = def.max {
                n = n.min(max);
            }
            // 整数值折回整数落盘。这条分支统一按 f64 处理，serde 于是把 45 写成
            // `45.0`——皮肤侧 Number() 无碍，但肉眼比对 settings.json 时会怀疑
            // 「到底写进去没有」（1.3.0 实测）。带小数的值（滑块 0.5 之类）不受影响。
            Ok(if n.fract() == 0.0 && n.abs() < 9e15 {
                Value::from(n as i64)
            } else {
                Value::from(n)
            })
        }
        SkinSettingKind::Text => {
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(256).collect()))
        }
        SkinSettingKind::LongText => {
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(4000).collect()))
        }
        SkinSettingKind::Time => {
            let s = require_str(def, value, Key::WhatTime, lang)?;
            if is_valid_time(s) {
                Ok(Value::String(s.to_string()))
            } else {
                Err(trf(lang, Key::SettingNeedsTime, &[def.key.as_str()]))
            }
        }
        SkinSettingKind::Date => {
            let s = require_str(def, value, Key::WhatDate, lang)?;
            if is_valid_ymd(s) {
                Ok(Value::String(s.to_string()))
            } else {
                Err(trf(lang, Key::SettingNeedsDate, &[def.key.as_str()]))
            }
        }
        SkinSettingKind::DateTime => {
            // 单点日期时间；与 TimeRange 同一套归一化（空串 = 未设）
            let s = require_str(def, value, Key::WhatTime, lang)?;
            match normalize_datetime(s) {
                Some(norm) => Ok(Value::String(norm)),
                None => Err(trf(lang, Key::SettingNeedsDateTime, &[def.key.as_str()])),
            }
        }
        SkinSettingKind::Password => {
            // 掩码只是显示形态；校验与 text 完全一致
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(256).collect()))
        }
        SkinSettingKind::File | SkinSettingKind::Directory => {
            // 路径字符串：只验类型与长度（路径存在性/合法性由选择器与使用方把关；
            // 空串 = 未选）
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(1024).collect()))
        }
        SkinSettingKind::GpuAdapter => {
            // LUID 字符串：只验类型与长度（适配器存续由使用方兜底——找不到回退首项）
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(64).collect()))
        }
        SkinSettingKind::Printer => {
            // 打印机名字符串：只验类型与长度（机器被删/改名由 skin_print 回报
            // printer_unavailable 兜底，不在这里拦）
            let s = require_str(def, value, Key::WhatText, lang)?;
            Ok(Value::String(s.chars().take(256).collect()))
        }
        SkinSettingKind::Palette => {
            // 调色板带透明度调整：#rrggbb（视为不透明）或 #rrggbbaa
            let s = require_str(def, value, Key::WhatColor, lang)?;
            let valid = (s.len() == 7 || s.len() == 9)
                && s.starts_with('#')
                && s[1..].chars().all(|c| c.is_ascii_hexdigit());
            if valid {
                Ok(Value::String(s.to_string()))
            } else {
                Err(trf(lang, Key::SettingNeedsColor, &[def.key.as_str()]))
            }
        }
        SkinSettingKind::Select | SkinSettingKind::Radio => {
            let s = require_str(def, value, Key::WhatOption, lang)?;
            if def.options.iter().any(|o| o.value == s) {
                Ok(Value::String(s.to_string()))
            } else {
                Err(trf(
                    lang,
                    Key::SettingValueNotAllowed,
                    &[def.key.as_str(), s],
                ))
            }
        }
        SkinSettingKind::MultiSelect => {
            let arr = value
                .as_array()
                .ok_or_else(|| trf(lang, Key::SettingNeedsArray, &[def.key.as_str()]))?;
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| trf(lang, Key::SettingNeedsStringArray, &[def.key.as_str()]))?;
                if !def.options.iter().any(|o| o.value == s) {
                    return Err(trf(
                        lang,
                        Key::SettingValueNotAllowed,
                        &[def.key.as_str(), s],
                    ));
                }
                if seen.insert(s) {
                    out.push(Value::String(s.to_string()));
                }
            }
            Ok(Value::Array(out))
        }
        SkinSettingKind::TimeRange => {
            let obj = value
                .as_object()
                .ok_or_else(|| trf(lang, Key::SettingNeedsTimeRange, &[def.key.as_str()]))?;
            let start = obj
                .get("start")
                .and_then(|v| v.as_str())
                .ok_or_else(|| trf(lang, Key::SettingMissingStart, &[def.key.as_str()]))?;
            let end = obj
                .get("end")
                .and_then(|v| v.as_str())
                .ok_or_else(|| trf(lang, Key::SettingMissingEnd, &[def.key.as_str()]))?;
            let (Some(start), Some(end)) = (normalize_datetime(start), normalize_datetime(end))
            else {
                return Err(trf(lang, Key::SettingNeedsDateTime, &[def.key.as_str()]));
            };
            Ok(serde_json::json!({"start": start, "end": end}))
        }
        SkinSettingKind::TaskList => {
            let arr = value
                .as_array()
                .ok_or_else(|| trf(lang, Key::SettingNeedsArray, &[def.key.as_str()]))?;
            let mut out = Vec::new();
            for item in arr.iter().take(MAX_TASKS) {
                let s = item
                    .as_str()
                    .ok_or_else(|| trf(lang, Key::SettingNeedsStringArray, &[def.key.as_str()]))?;
                out.push(Value::String(s.chars().take(MAX_ITEM_LEN).collect()));
            }
            Ok(Value::Array(out))
        }
        SkinSettingKind::TodoList => {
            // Same silent caps as TaskList
            let arr = value
                .as_array()
                .ok_or_else(|| trf(lang, Key::SettingNeedsArray, &[def.key.as_str()]))?;
            let mut out = Vec::new();
            for item in arr.iter().take(MAX_TASKS) {
                let obj = item
                    .as_object()
                    .ok_or_else(|| trf(lang, Key::EntryNeedsObject, &[def.key.as_str()]))?;
                let text = obj
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| trf(lang, Key::EntryMissingText, &[def.key.as_str()]))?;
                let done = obj.get("done").and_then(|v| v.as_bool()).unwrap_or(false);
                out.push(serde_json::json!({
                    "text": text.chars().take(MAX_ITEM_LEN).collect::<String>(),
                    "done": done,
                }));
            }
            Ok(Value::Array(out))
        }
        SkinSettingKind::DateTaskList => {
            // Same silent caps as TaskList
            let arr = value
                .as_array()
                .ok_or_else(|| trf(lang, Key::SettingNeedsArray, &[def.key.as_str()]))?;
            let mut out = Vec::new();
            for item in arr.iter().take(MAX_TASKS) {
                let obj = item
                    .as_object()
                    .ok_or_else(|| trf(lang, Key::EntryNeedsObject, &[def.key.as_str()]))?;
                let time = obj
                    .get("time")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| trf(lang, Key::EntryMissingTime, &[def.key.as_str()]))?;
                let text = obj
                    .get("text")
                    .and_then(|v| v.as_str())
                    .ok_or_else(|| trf(lang, Key::EntryMissingText, &[def.key.as_str()]))?;
                let Some(time) = normalize_datetime(time) else {
                    return Err(trf(lang, Key::EntryTimeFormat, &[def.key.as_str()]));
                };
                out.push(serde_json::json!({
                    "time": time,
                    "text": text.chars().take(MAX_ITEM_LEN).collect::<String>(),
                }));
            }
            Ok(Value::Array(out))
        }
        SkinSettingKind::Weekdays => {
            // Fixed set, normalized to Monday-first order
            const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
            let arr = value
                .as_array()
                .ok_or_else(|| trf(lang, Key::SettingNeedsArray, &[def.key.as_str()]))?;
            let mut picked = Vec::new();
            for item in arr {
                let s = item
                    .as_str()
                    .ok_or_else(|| trf(lang, Key::SettingNeedsStringArray, &[def.key.as_str()]))?;
                if !DAYS.contains(&s) {
                    return Err(trf(lang, Key::InvalidWeekday, &[def.key.as_str(), s]));
                }
                if !picked.contains(&s) {
                    picked.push(s);
                }
            }
            Ok(Value::Array(
                DAYS.iter()
                    .filter(|d| picked.contains(d))
                    .map(|d| Value::String(d.to_string()))
                    .collect(),
            ))
        }
        SkinSettingKind::Font => {
            let s = require_str(def, value, Key::WhatFont, lang)?;
            Ok(Value::String(s.chars().take(128).collect()))
        }
    }
}

fn require_str<'a>(
    def: &crate::skin::types::SkinSettingDef,
    value: &'a serde_json::Value,
    what: Key,
    lang: &str,
) -> Result<&'a str, String> {
    value.as_str().ok_or_else(|| {
        trf(
            lang,
            Key::SettingNeedsWhat,
            &[def.key.as_str(), tr(lang, what)],
        )
    })
}

/// "HH:MM" or "HH:MM:SS", 24-hour.
fn is_valid_time(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return false;
    }
    is_fixed_uint(parts[0], 2, 0, 23)
        && is_fixed_uint(parts[1], 2, 0, 59)
        && (parts.len() == 2 || is_fixed_uint(parts[2], 2, 0, 59))
}

/// "YYYY-MM-DD" (day range is 1-31 regardless of month — good enough for a
/// widget setting, keeps us dependency-free).
fn is_valid_ymd(s: &str) -> bool {
    let mut parts = s.split('-');
    let (Some(y), Some(m), Some(d), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    is_fixed_uint(y, 4, 0, 9999) && is_fixed_uint(m, 2, 1, 12) && is_fixed_uint(d, 2, 1, 31)
}

/// "YYYY-MM-DD HH:MM" or "YYYY-MM-DD HH:MM:SS" → canonical
/// "YYYY-MM-DD HH:MM:SS".  Empty string stays empty ("unset").
/// (datetime-local inputs omit the seconds part when it is 00.)
fn normalize_datetime(s: &str) -> Option<String> {
    if s.is_empty() {
        return Some(String::new());
    }
    let (date, time) = s.split_once(' ')?;
    if !is_valid_ymd(date) {
        return None;
    }
    let parts: Vec<&str> = time.split(':').collect();
    if parts.len() != 2 && parts.len() != 3 {
        return None;
    }
    if !is_fixed_uint(parts[0], 2, 0, 23) || !is_fixed_uint(parts[1], 2, 0, 59) {
        return None;
    }
    let secs = if parts.len() == 3 {
        if !is_fixed_uint(parts[2], 2, 0, 59) {
            return None;
        }
        parts[2].to_string()
    } else {
        "00".to_string()
    };
    Some(format!("{} {}:{}:{}", date, parts[0], parts[1], secs))
}

/// True when `s` is exactly `width` ASCII digits and within [min, max].
fn is_fixed_uint(s: &str, width: usize, min: u32, max: u32) -> bool {
    s.len() == width
        && s.chars().all(|c| c.is_ascii_digit())
        && s.parse::<u32>()
            .map(|n| (min..=max).contains(&n))
            .unwrap_or(false)
}

/// 右键菜单重入守卫：TrackPopupMenu 是模态的，等待期间调用方被占住——皮肤
/// 循环调用本命令可停满 async worker 池（宿主命令瘫痪），模态嵌套还会在
/// 主线程栈上无限递归。菜单开着时后续调用直接丢弃。
static SKIN_MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Show the skin window's right-click popup menu and run the chosen action.
/// Invoked from the injected bridge's contextmenu handler.
#[tauri::command]
pub async fn show_skin_context_menu(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let lang = app.state::<AppState>().lang();
    let Some(skin_id) = window.label().strip_prefix("skin-").map(str::to_string) else {
        return Err(tr(&lang, Key::NotASkinWindow).to_string());
    };

    // 自定义菜单项（皮肤经 skin_set_menu_items 注册）：闭包与点选分发各持一份
    let menu_items = factory::skin_menu_items(&skin_id);

    // 行为快捷开关段当前态（有效值口径与 skin_get_window_config 一致：
    // resizable 的 None 回退 skin.json 默认）
    let quick = {
        let state = app.state::<AppState>();
        let skins = loader::scan_skins_directory(&state.skins_dir);
        let app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = app_config
            .skin_settings
            .get(&skin_id)
            .cloned()
            .unwrap_or_else(|| {
                skins
                    .iter()
                    .find(|s| s.id == skin_id)
                    .map(|s| crate::skin::types::SkinRuntimeConfig::from_manifest(&s.manifest))
                    .unwrap_or_default()
            });
        factory::SkinQuickState {
            on_top: cfg.always_on_top,
            locked: cfg.position_locked,
            click_through: cfg.click_through,
            resizable: cfg.resizable.unwrap_or_else(|| {
                skins
                    .iter()
                    .find(|s| s.id == skin_id)
                    .map(|s| s.manifest.window.resizable)
                    .unwrap_or(false)
            }),
            edge_snap: cfg.edge_snap.unwrap_or_else(|| {
                skins
                    .iter()
                    .find(|s| s.id == skin_id)
                    .map(|s| s.manifest.window.edge_snap)
                    .unwrap_or(false)
            }),
            // 冻结态（手动 ∪ 专注模式；运行时态，不经 config）：右键项按它显示与切换
            frozen: crate::window::factory::is_skin_render_frozen(&skin_id),
        }
    };

    // TrackPopupMenu is modal and must run on the window's owner (main) thread.
    // 等待挪进 spawn_blocking：rx.recv() 裸阻塞会把 tokio worker 占满整个
    // 模态期间（配合上面的重入守卫，worker 池不再被本命令停放）。
    let choice = {
        if SKIN_MENU_OPEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(());
        }
        let app2 = app.clone();
        let lang2 = lang.clone();
        // 菜单闭包 move 会吃掉捕获的窗口句柄——克隆一个给它，
        // 原句柄留给 SKIN_MENU_HIDE 臂隐藏当前窗口
        let menu_window = window.clone();
        let items_for_menu = menu_items.clone();
        let wait = tauri::async_runtime::spawn_blocking(move || {
            let (tx, rx) = std::sync::mpsc::channel();
            app2.run_on_main_thread(move || {
                let _ = tx.send(factory::track_skin_popup_menu(
                    &menu_window,
                    &lang2,
                    quick,
                    &items_for_menu,
                ));
            })
            .map_err(|e| e.to_string())?;
            rx.recv().map_err(|e| e.to_string())
        })
        .await;
        SKIN_MENU_OPEN.store(false, std::sync::atomic::Ordering::SeqCst);
        wait.map_err(|e| trf(&lang, Key::TaskFailed, &[&e.to_string()]))??
    };
    match choice {
        factory::SKIN_MENU_OPEN_CONFIG => {
            // Surface the manager and tell it to open this skin's config page.
            // 暂存待选皮肤 id（**无条件**——「窗口存在」不等于「前端就绪」：
            // 管理器独立唤回后 init ~1s 内的事件同样落空，2026-09 全库审查
            // A-4）；前端事件路径会先消费暂存再按事件载荷执行，双通道并存
            // 不冲突（pending_package 同款约定）
            *app.state::<AppState>()
                .pending_open_config
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(skin_id.clone());
            crate::tray::show_manager_window(&app);
            app.emit_to("main", "open-skin-config", &skin_id)
                .map_err(|e| e.to_string())?;
        }
        factory::SKIN_MENU_RELOAD => {
            // Fire-and-forget: the reload destroys the invoking webview
            // itself.  Awaiting it here would let the command return AFTER
            // the window is gone, and wry would deliver the invoke response
            // to a dead hwnd (harmless but noisy PostMessage warning in
            // debug builds).  Errors are logged instead of returned.
            tauri::async_runtime::spawn(async move {
                // 生命周期互斥（审查 M3）：与管理器命令/热重载同两把锁——
                // impl 无锁、串行靠外层；锁序 lifecycle → install
                let state = app.state::<AppState>();
                let _guards = lifecycle_guards(&state).await;
                if let Err(e) = reload_skin_impl(app.clone(), skin_id).await {
                    log::error!("skin menu reload failed: {}", e);
                }
            });
        }
        factory::SKIN_MENU_HIDE => {
            // 隐藏当前皮肤窗口（走出场淡出）：与 set_skin_visibility(
            // visible=false) 同一窗口动作 + 同一同步漏斗（托盘勾选与管理器
            // 徽标按真实窗口状态刷新——落地后由淡出完成回调再同步一次终态）。
            // 不取生命周期锁——不动窗口存亡，只改可见性
            factory::hide_skin_window_fade(&app, &skin_id);
            crate::hotkey::sync_tray_toggle_item(&app);
        }
        factory::SKIN_MENU_UNLOAD => {
            // Fire-and-forget — same reason as SKIN_MENU_RELOAD.
            tauri::async_runtime::spawn(async move {
                // 同 RELOAD 臂：先取生命周期锁再调无锁 impl（审查 M3）
                let state = app.state::<AppState>();
                let _guards = lifecycle_guards(&state).await;
                if let Err(e) = unload_skin_impl(app.clone(), skin_id).await {
                    log::error!("skin menu unload failed: {}", e);
                }
            });
        }
        // 行为快捷开关段：与编辑器「窗口」页同一进程内实现（勾选语义即面板
        // 开关语义；配置持久化 + 运行态应用 + 面板事件全部由 impl 完成）。
        // 不动窗口存亡，无需生命周期锁
        factory::SKIN_MENU_PLACE_TOP => {
            // 「置顶」勾选翻转：当前置顶 → 回正常（贴桌面）；否则置顶
            let to = if quick.on_top { "desktop" } else { "top" };
            if let Err(e) = set_skin_placement_impl(&app, &skin_id, to) {
                log::error!("skin menu placement failed: {}", e);
            }
        }
        factory::SKIN_MENU_LOCK => {
            if let Err(e) = set_skin_position_locked_impl(&app, &skin_id, !quick.locked) {
                log::error!("skin menu position-lock failed: {}", e);
            }
        }
        factory::SKIN_MENU_CLICK_THROUGH => {
            if let Err(e) = set_skin_click_through_impl(&app, &skin_id, !quick.click_through) {
                log::error!("skin menu click-through failed: {}", e);
            }
        }
        factory::SKIN_MENU_RESIZABLE => {
            if let Err(e) = set_skin_resizable_impl(&app, &skin_id, !quick.resizable) {
                log::error!("skin menu resizable failed: {}", e);
            }
        }
        factory::SKIN_MENU_EDGE_SNAP => {
            if let Err(e) = set_skin_edge_snap_impl(&app, &skin_id, !quick.edge_snap) {
                log::error!("skin menu edge-snap failed: {}", e);
            }
        }
        factory::SKIN_MENU_FREEZE => {
            // 冻结/解冻当前皮肤（运行时动作，不持久化）：与托盘「皮肤冻结」
            // 子菜单、编辑器「窗口」页「冻结皮肤/取消冻结」按钮同一入口——
            // 写集合 + eval 注入/还原，再过漏斗同步托盘勾选与管理器徽标
            crate::window::factory::set_skin_frozen(&app, &skin_id, !quick.frozen);
            crate::hotkey::sync_tray_toggle_item(&app);
        }
        // 自定义项：≥ SKIN_MENU_CUSTOM_BASE。fire-and-forget 回投 DOM 事件
        // （与 desk-setting-changed 同 eval 通道；只通知，不动窗口存亡）
        c if c >= factory::SKIN_MENU_CUSTOM_BASE => {
            let idx = (c - factory::SKIN_MENU_CUSTOM_BASE) as usize;
            if let Some(item) = menu_items.get(idx) {
                if let Ok(id_json) = serde_json::to_string(&item.id) {
                    let _ = window.eval(format!(
                        r#"document.dispatchEvent(new CustomEvent('desk-skin-menu-item',{{detail:{{id:{id_json}}}}}));"#
                    ));
                }
            }
        }
        _ => {} // menu cancelled
    }
    Ok(())
}

/// 皮肤窗内 F12 / Ctrl+Shift+I 打开 DevTools（桥接 keydown 捕获后调用，
/// capture 阶段注册防页面吞键）。浏览器加速键仍全局禁用，DevTools 经
/// OpenDevToolsWindow 精确开锁。由设置页「高级」开关（运行时标志
/// AppState.hot_reload_enabled）门控——注意开关不经 cfg 门，release 构建
/// 用户同样能打开（仅作用于皮肤自己的窗口，无提权面）；未开启静默
/// no-op——桥每次按键都发，报错无处可去也无意义。
#[tauri::command]
pub fn open_skin_devtools(app: AppHandle, window: tauri::WebviewWindow) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    if window.label().strip_prefix("skin-").is_none() {
        return Err(tr(&lang, Key::NotASkinWindow).to_string());
    }
    if !state
        .hot_reload_enabled
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        return Ok(());
    }
    factory::open_devtools(&window);
    Ok(())
}

#[tauri::command]
pub fn set_skin_position_locked(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    locked: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_position_locked_impl(&app, &skin_id, locked)
}

/// set_skin_position_locked 的进程内实现（皮肤控制命令复用）。已加载才可调。
pub(crate) fn set_skin_position_locked_impl(
    app: &AppHandle,
    skin_id: &str,
    locked: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;

    if locked {
        let _ = window.eval(r#"
            (function(){
                if(window.__DESK_PP__) window.__DESK_PP__.positionLocked = true;
                var s=document.createElement('style');
                s.id='desk-lock-style';
                s.textContent='.drag-region{-webkit-app-region:no-drag!important;cursor:default!important}';
                document.head.appendChild(s);
            })();
        "#);
    } else {
        let _ = window.eval(
            r#"
            (function(){
                if(window.__DESK_PP__) window.__DESK_PP__.positionLocked = false;
                var s=document.getElementById('desk-lock-style');
                if(s) s.remove();
            })();
        "#,
        );
    }

    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        runtime_entry_or_manifest(&state, &mut app_config, skin_id).position_locked = locked;
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    #[cfg(target_os = "windows")]
    factory::force_clean_skin_window(&window);

    emit_window_config_changed(app, skin_id, "position_locked", serde_json::json!(locked));
    Ok(())
}

/// 边框缩放开关（「窗口」页）：即时生效——桥接的 setResizable 翻转标志并
/// 同步边框提示层；同时持久化用户选择（Some(v)），None 语义为跟随 skin.json。
#[tauri::command]
pub fn set_skin_resizable(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    resizable: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_resizable_impl(&app, &skin_id, resizable)
}

/// set_skin_resizable 的进程内实现（皮肤控制命令复用）。已加载才可调。
pub(crate) fn set_skin_resizable_impl(
    app: &AppHandle,
    skin_id: &str,
    resizable: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;

    let _ = window.eval(format!(
        "window.__DESK_PP__ && window.__DESK_PP__.setResizable({});",
        resizable
    ));

    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        runtime_entry_or_manifest(&state, &mut app_config, skin_id).resizable = Some(resizable);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    emit_window_config_changed(app, skin_id, "resizable", serde_json::json!(resizable));
    Ok(())
}

/// 缩放比例（「窗口」页）：内容经 WebView2 ZoomFactor 与窗口同倍缩放——
/// 实际窗口 = 基础尺寸（config.width/height）× zoom，页面 CSS 视口保持
/// 设计尺寸，布局不重排。皮肤未加载时仅持久化，下次建窗生效（与
/// set_skin_edge_snap 同款语义）。
#[tauri::command]
pub fn set_skin_zoom(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    zoom: f64,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_zoom_impl(&app, &skin_id, zoom)
}

/// set_skin_zoom 的进程内实现（皮肤控制命令复用）。
/// 皮肤未加载时仅持久化，下次建窗生效（与 set_skin_edge_snap 同款语义）。
pub(crate) fn set_skin_zoom_impl(app: &AppHandle, skin_id: &str, zoom: f64) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let zoom = clamp_zoom(zoom);

    // entry 缺失时按 manifest 尺寸播种（否则 or_default 的 300×200 会把
    // 下面的 set_size 缩错窗口；条目缺失 ⟹ 从未拖过 ⟹ 实际尺寸 = manifest）。
    let skins = loader::scan_skins_directory(&state.skins_dir);
    let skin = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id]))?;

    let (w, h, prev_zoom) = {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        // 缺条目时按 manifest 整份播种（此前只补宽高，放置态/透明度等
        // 仍落硬编码默认——与 runtime_entry_or_manifest 同一改法）
        let entry = app_config
            .skin_settings
            .entry(skin_id.to_string())
            .or_insert_with(|| SkinRuntimeConfig::from_manifest(&skin.manifest));
        let prev = entry.zoom;
        entry.zoom = Some(zoom);
        let size = (entry.width, entry.height);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
        (size.0, size.1, prev)
    };

    if let Some(window) = state.registry.get(skin_id) {
        // 内容缩放失败仅降级（尺寸仍正确），不阻断
        if let Err(e) = window.set_zoom(zoom) {
            log::warn!("set_zoom({}) failed for '{}': {}", zoom, skin_id, e);
        }
        let actual_w = (w as f64 * zoom).round() as u32;
        let actual_h = (h as f64 * zoom).round() as u32;
        // set_size 失败要回滚已落盘的 zoom——否则「配置说 zoom 已改、
        // 窗口没改成」的部分应用状态（手改 config 超大 width 经 w×zoom
        // 饱和后 set_size 失败的场景）
        if let Err(e) = window.set_size(tauri::LogicalSize::new(actual_w as f64, actual_h as f64)) {
            let err = format!("{}", e);
            {
                let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(entry) = app_config.skin_settings.get_mut(skin_id) {
                    entry.zoom = prev_zoom;
                    let _ = config::save_config(&state.config_dir, &app_config);
                }
            }
            return Err(err);
        }
        // 基础尺寸没变 → Resized 的「未变化跳过」不会回发事件；面板的宽高
        // 输入框显示的是实际尺寸，这里显式通知刷新。
        let _ = app.emit_to(
            "main",
            "skin-resized",
            serde_json::json!({
                "skinId": skin_id,
                "width": actual_w,
                "height": actual_h,
            }),
        );
    }

    emit_window_config_changed(app, skin_id, "zoom", serde_json::json!(zoom));
    Ok(())
}

/// 有效缩放比例：面板覆盖（config）优先，否则 skin.json 默认，全程钳制。
fn effective_zoom(state: &AppState, skin_id: &str) -> f64 {
    let override_zoom = {
        let app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        app_config.skin_settings.get(skin_id).and_then(|e| e.zoom)
    };
    match override_zoom {
        Some(z) => clamp_zoom(z),
        None => {
            let skins = loader::scan_skins_directory(&state.skins_dir);
            skins
                .iter()
                .find(|s| s.id == skin_id)
                .map(|s| clamp_zoom(s.manifest.window.zoom))
                .unwrap_or(1.0)
        }
    }
}

/// 边缘吸附开关（「窗口」页）：即时生效——更新吸附注册表（窗口子类的
/// WM_MOVING 处理按 HWND 查该表）；同时持久化。皮肤未加载时仅持久化，
/// 下次加载建窗时随 SkinRuntimeConfig 生效（与 set_always_on_top 同款语义）。
#[tauri::command]
pub fn set_skin_edge_snap(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_edge_snap_impl(&app, &skin_id, on)
}

/// set_skin_edge_snap 的进程内实现（皮肤控制命令复用）。
/// 皮肤未加载时仅持久化，下次加载建窗时随 SkinRuntimeConfig 生效。
pub(crate) fn set_skin_edge_snap_impl(
    app: &AppHandle,
    skin_id: &str,
    on: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();

    // 持久化前先确认皮肤仍在盘上（对齐 set_skin_zoom）：一次扫描同时取
    // manifest 默认间距（edge_snap/snap_gap 为 Option 跟随模式——None =
    // 跟随 manifest，审查 F2-A）；皮肤已被删除时 or_default 会为一个不存在
    // 的 id 播种配置项
    let m_gap = match loader::scan_skins_directory(&state.skins_dir)
        .iter()
        .find(|s| s.id == skin_id)
    {
        Some(s) => s.manifest.window.snap_gap,
        None => return Err(trf(&lang, Key::SkinNotFound, &[skin_id])),
    };

    let gap = {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        entry.edge_snap = Some(on);
        let gap = entry.snap_gap.unwrap_or(m_gap);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
        gap
    };

    // 吸附注册表按 HWND 索引，HWND 仅 Windows 存在——非 Windows 仅持久化
    //（仿 set_skin_click_through 的门控写法，恢复跨平台编译）
    #[cfg(target_os = "windows")]
    if let Some(window) = state.registry.get(skin_id) {
        if let Ok(hwnd) = window.hwnd() {
            crate::window::snap::upsert(hwnd.0 as isize, on, gap);
        }
    }

    emit_window_config_changed(app, skin_id, "edge_snap", serde_json::json!(on));
    Ok(())
}

/// 吸附间距（逻辑像素，「窗口」页）：clamp 上限后持久化并同步到吸附注册表。
#[tauri::command]
pub fn set_skin_snap_gap(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    gap: u32,
) -> Result<(), String> {
    require_manager(&window)?;
    set_skin_snap_gap_impl(&app, &skin_id, gap)
}

/// set_skin_snap_gap 的进程内实现（皮肤控制命令复用）。
pub(crate) fn set_skin_snap_gap_impl(
    app: &AppHandle,
    skin_id: &str,
    gap: u32,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    let gap = gap.min(crate::window::snap::MAX_SNAP_GAP);

    // 持久化前先确认皮肤仍在盘上（对齐 set_skin_zoom）：一次扫描同时取
    // manifest 默认开关（Option 跟随模式，审查 F2-A）；皮肤已被删除时
    // or_default 会为一个不存在的 id 播种配置项
    let m_snap = match loader::scan_skins_directory(&state.skins_dir)
        .iter()
        .find(|s| s.id == skin_id)
    {
        Some(s) => s.manifest.window.edge_snap,
        None => return Err(trf(&lang, Key::SkinNotFound, &[skin_id])),
    };

    let enabled = {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let entry = runtime_entry_or_manifest(&state, &mut app_config, skin_id);
        entry.snap_gap = Some(gap);
        let enabled = entry.edge_snap.unwrap_or(m_snap);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
        enabled
    };

    // 同 set_skin_edge_snap：HWND 仅 Windows 存在，非 Windows 仅持久化
    #[cfg(target_os = "windows")]
    if let Some(window) = state.registry.get(skin_id) {
        if let Ok(hwnd) = window.hwnd() {
            crate::window::snap::upsert(hwnd.0 as isize, enabled, gap);
        }
    }

    emit_window_config_changed(app, skin_id, "snap_gap", serde_json::json!(gap));
    Ok(())
}

// ─── Skin Package (.dskin / .zip) ───

/// 皮肤设置页 file/directory 控件的选择器：系统对话框由管理器弹出
/// （皮肤拿不到窗口句柄也不该弹窗）。mode = "file" | "directory"；
/// filters 为扩展名列表（不含点，仅 file 模式用，空 = 不过滤）。
/// 用户取消返回 None。
#[tauri::command]
pub async fn pick_path(
    window: tauri::WebviewWindow,
    app: AppHandle,
    mode: String,
    filters: Option<Vec<String>>,
) -> Result<Option<String>, String> {
    require_manager(&window)?;
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    let lang = app.state::<AppState>().lang();
    let filter_name = tr(&lang, Key::PickFilterName).to_string();
    // 扩展名白名单化：只留小写字母数字（防怪异字符进对话框过滤器）
    let exts: Vec<String> = filters
        .unwrap_or_default()
        .into_iter()
        .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .collect();
    tauri::async_runtime::spawn_blocking(move || {
        let path = match mode.as_str() {
            "directory" => handle.dialog().file().blocking_pick_folder(),
            _ => {
                let mut d = handle.dialog().file();
                if !exts.is_empty() {
                    d = d.add_filter(
                        filter_name,
                        &exts.iter().map(String::as_str).collect::<Vec<_>>(),
                    );
                }
                d.blocking_pick_file()
            }
        };
        path.map(|p| p.to_string())
    })
    .await
    .map_err(|e| trf(&lang, Key::DialogError, &[&e.to_string()]))
}

/// 打开文件选择器，只过滤 .dskin 皮肤包（避免用户在一堆 zip 里挑错文件）
#[tauri::command]
pub async fn pick_skin_package(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<Option<String>, String> {
    require_manager(&window)?;
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    let lang = app.state::<AppState>().lang();
    let filter_name = tr(&lang, Key::DskinFilterName);
    tauri::async_runtime::spawn_blocking(move || {
        let path = handle
            .dialog()
            .file()
            .add_filter(filter_name, &["dskin"])
            .blocking_pick_file();
        path.map(|p| p.to_string())
    })
    .await
    .map_err(|e| trf(&lang, Key::DialogError, &[&e.to_string()]))
}

/// 把已安装皮肤的文件夹打成 .dskin 分发包：保存对话框选输出位置后打包
/// （装载校验 + skip 清单 + Deflated zip，与 `driftlet.exe pack` 同一个 create_package）。
/// 返回保存路径；用户取消返回 None。
#[tauri::command]
pub async fn package_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    overrides: Option<package::PackageOverrides>,
) -> Result<Option<String>, String> {
    require_manager(&window)?;
    use tauri_plugin_dialog::DialogExt;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let dir = state.skins_dir.join(&skin_id);
    if !dir.is_dir() {
        return Err(trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]));
    }
    let overrides = overrides.unwrap_or_default();
    // 装载校验先行（manifest 合法 + entry 存在）——校验失败不出保存对话框
    let manifest = loader::load_skin_manifest(&dir)?;
    // 命名约定：<id>-<version>.dskin；无 version 退化为 <id>.dskin（CLI 同规则）。
    // 弹窗里改过 version 时用新值命名，否则会出现"包内写 2.0.0、文件名还叫 1.0.0"。
    // manifest.id 是 Option（装载校验已保证已安装皮肤有 id），兜底回传 skin_id
    let id = manifest.id.as_deref().unwrap_or(&skin_id);
    let version = overrides
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            manifest
                .version
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
        });
    // version 会拼进默认文件名，路径分隔符会把文件写到意外位置
    if let Some(v) = version {
        if v.contains('/') || v.contains('\\') {
            return Err(trf(lang.as_str(), Key::InvalidSkinId, &[v]));
        }
    }
    let default_name = package::default_package_name(
        id,
        manifest.version.as_deref(),
        overrides.version.as_deref(),
    );
    let handle = app.clone();
    let filter_name = tr(&lang, Key::DskinFilterName);
    let dest = tauri::async_runtime::spawn_blocking(move || {
        handle
            .dialog()
            .file()
            .add_filter(filter_name, &["dskin"])
            .set_file_name(&default_name)
            .blocking_save_file()
            .map(|p| p.to_string())
    })
    .await
    .map_err(|e| trf(&lang, Key::DialogError, &[&e.to_string()]))?;
    let Some(dest) = dest else { return Ok(None) };
    let path = std::path::PathBuf::from(&dest);
    package::create_package(&dir, &path, &lang, &overrides)?;
    Ok(Some(dest))
}

// ─── Layout Backup (export / import) ───

/// 导出布局备份：保存对话框选路径后，把 config/ + skins/ 打成一个 zip
/// （含备份清单 driftlet-backup.json）。返回保存路径；用户取消返回 None。
#[tauri::command]
pub async fn export_config(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<Option<String>, String> {
    require_manager(&window)?;
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    let lang = app.state::<AppState>().lang();
    let filter_name = tr(&lang, Key::BackupFilterName);
    let dest = tauri::async_runtime::spawn_blocking(move || {
        handle
            .dialog()
            .file()
            .add_filter(filter_name, &["zip"])
            .set_file_name("driftlet-backup.zip")
            .blocking_save_file()
            .map(|p| p.to_string())
    })
    .await
    .map_err(|e| trf(&lang, Key::DialogError, &[&e.to_string()]))?;
    let Some(dest) = dest else { return Ok(None) };
    export_backup_to(&app, dest.clone()).await?;
    Ok(Some(dest))
}

/// 备份导出的共用尾部（管理器的 export_config 与 CLI 的 backup-export 同一条路）。
/// install_lock 在异步上下文获取，guard 留在本帧持有到导出完成（tokio
/// guard 是 Send，可跨 await）；重 IO 挪 spawn_blocking。
pub(crate) async fn export_backup_to(app: &AppHandle, dest: String) -> Result<(), String> {
    let lang = app.state::<AppState>().lang();
    let state = app.state::<AppState>();
    let _install_guard = state.install_lock.lock().await;
    let (config_dir, skins_dir, lang2) = {
        let state = app.state::<AppState>();
        (
            state.config_dir.clone(),
            state.skins_dir.clone(),
            lang.clone(),
        )
    };
    let dest_path = std::path::PathBuf::from(&dest);
    tauri::async_runtime::spawn_blocking(move || {
        backup::export_backup(&config_dir, &skins_dir, &dest_path, &lang2)
    })
    .await
    .map_err(|e| trf(&lang, Key::TaskFailed, &[&e.to_string()]))??;
    Ok(())
}

/// 导入布局备份第一步：选包 + 解包校验 + 返回包内皮肤清单与权限声明
///（复审 A-M2——备份导入曾绕过 .dskin 向导的权限展示，审查确认后才许
/// import_config 执行）。用户取消返回 None。
#[tauri::command]
pub async fn inspect_backup(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<Option<crate::backup::BackupInspection>, String> {
    require_manager(&window)?;
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    let lang = app.state::<AppState>().lang();
    let filter_name = tr(&lang, Key::BackupFilterName);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        handle
            .dialog()
            .file()
            .add_filter(filter_name, &["zip"])
            .blocking_pick_file()
            .map(|p| p.to_string())
    })
    .await
    .map_err(|e| trf(&lang, Key::DialogError, &[&e.to_string()]))?;
    let Some(picked) = picked else {
        return Ok(None);
    };
    let lang2 = lang.clone();
    let info = tauri::async_runtime::spawn_blocking(move || {
        crate::backup::inspect_backup(std::path::Path::new(&picked), &lang2)
    })
    .await
    .map_err(|e| trf(&lang, Key::TaskFailed, &[&e.to_string()]))??;
    Ok(Some(info))
}

/// 导入布局备份第二步：执行导入（路径来自 inspect_backup 的审查结果——
/// 前端审查确认框已展示包内皮肤与权限声明）。skin_ids 为空 = 全量替换
/// （校验 → 卸载全部 → 暂存替换 config/ 与 skins/（失败整体回滚）→ 重建
/// 运行时）；skin_ids 非空 = 选择性合并导入（只替换选中皮肤 + config 只并
/// 入选中项与布局方案，其余皮肤与全局设置/分组不动——见
/// backup::import_backup_selective）。
#[tauri::command]
pub async fn import_config(
    window: tauri::WebviewWindow,
    app: AppHandle,
    path: String,
    skin_ids: Option<Vec<String>>,
) -> Result<ImportOutcome, String> {
    require_manager(&window)?;
    match skin_ids {
        Some(ids) if !ids.is_empty() => {
            let (imported, skipped) =
                backup::import_backup_selective(app, std::path::Path::new(&path), ids).await?;
            Ok(ImportOutcome { imported, skipped })
        }
        _ => {
            backup::import_backup(app, std::path::Path::new(&path)).await?;
            Ok(ImportOutcome {
                imported: Vec::new(),
                skipped: Vec::new(),
            })
        }
    }
}

/// import_config 的返回：选择性导入的实际结果（全量导入时两字段为空——
/// 全量语义是整体替换，无需逐皮反馈）
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct ImportOutcome {
    pub imported: Vec<String>,
    pub skipped: Vec<String>,
}

/// 检查皮肤包：不是合法皮肤包时返回错误提示；
/// 合法时返回包信息与安装状态（new / update / reinstall / downgrade），
/// 前端据此弹确认框。
#[tauri::command]
pub fn inspect_skin_package(
    window: tauri::WebviewWindow,
    app: AppHandle,
    package_path: String,
) -> Result<package::PackageInfo, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    package::inspect_package(std::path::Path::new(&package_path), &state.skins_dir, &lang)
}

/// 安装/更新皮肤包（用户已确认）。已加载的皮肤先卸载，安装后**保持卸载**
/// （更新/重装/回退的默认行为——新版本的窗口配置/代码差异由用户显式加载
/// 时生效）；用户数据（skin_settings[id]）原样保留 —— 配置按皮肤 id 归属，
/// 与文件解耦。
#[tauri::command]
pub async fn install_skin_package(
    window: tauri::WebviewWindow,
    app: AppHandle,
    package_path: String,
) -> Result<SkinInfo, String> {
    require_manager(&window)?;
    install_skin_package_impl(app, package_path)
        .await
        .map(|(info, _)| info)
}

/// install_skin_package 的进程内实现（CLI 控制面走这条）。第二项返回
/// **装前该 id 是否已有皮肤目录**：覆盖安装没有可靠逆操作（要还原的是用户的
/// 旧版本，我们手上只有新内容），CLI 据此决定不给撤销项。
pub(crate) async fn install_skin_package_impl(
    app: AppHandle,
    package_path: String,
) -> Result<(SkinInfo, bool), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();

    // 串行化安装：并发装同一个包会互踩目录（remove vs copy），
    // 第二个请求在此排队等前一个装完，随后按 reinstall 正常走完。
    let _install_guard = state.install_lock.lock().await;

    // 先检查一次，拿到皮肤 id 判断是否需要卸载
    let info =
        package::inspect_package(std::path::Path::new(&package_path), &state.skins_dir, &lang)?;
    let was_loaded = state.registry.is_loaded(&info.id);
    let pre_existed = state.skins_dir.join(&info.id).is_dir();

    if was_loaded {
        unload_skin_impl(app.clone(), info.id.clone()).await?;
    }

    // 目录替换 + settings.json 恢复期间持 settings_lock：与
    // set_skin_custom_setting / skin_set_setting 的设置写入互斥，防设置
    // 写进刚被替换掉的旧目录而丢失。重 IO 挪 spawn_blocking 不占 async worker。
    let app2 = app.clone();
    let lang2 = lang.clone();
    let skin = tauri::async_runtime::spawn_blocking(move || {
        let state2 = app2.state::<AppState>();
        let _settings_guard = state2
            .settings_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        package::install_package(
            std::path::Path::new(&package_path),
            &state2.skins_dir,
            &lang2,
        )
    })
    .await
    .map_err(|e| trf(&lang, Key::TaskFailed, &[&e.to_string()]))??;
    // TOCTOU 收口：向导确认页与安装之间，路径下的包可能被换掉（「确认 A 的
    // 权限、装 B 的内容」）。至少钉住 id 一致性：实装 id 与安装前解析的 id
    // 不一致即回滚拆除（同 id 但内容被换的残余面：权限声明与内容仍可能
    // 漂移——完整方案是 inspect 算哈希随确认流传递，见关键机制条目）。
    if skin.id != info.id {
        let _ = std::fs::remove_dir_all(&skin.directory);
        return Err(format!(
            "package content changed between confirm and install (id '{}' → '{}'); removed",
            info.id, skin.id
        ));
    }
    let preview = loader::find_preview_image(&skin.directory);
    let info_out = SkinInfo {
        id: skin.id.clone(),
        name_zh: skin.manifest.name_zh.clone().unwrap_or_default(),
        name_en: skin.manifest.name_en.clone(),
        author: skin.manifest.author.clone(),
        version: skin.manifest.version.clone(),
        description_zh: skin.manifest.description_zh.clone(),
        description_en: skin.manifest.description_en.clone(),
        loaded: false,
        hidden: false,
        frozen: false,
        preview,
    };

    Ok((info_out, pre_existed))
}

/// 取走冷启动时命令行传入的待安装皮肤包路径（双击 .dskin 启动）。
/// 用 take() 消费掉，保证引导页只弹一次；热启动路径走的是
/// `open-skin-package` 事件，不经过这里。
#[tauri::command]
pub fn take_pending_package_install(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Option<String> {
    require_manager(&window).ok()?;
    app.state::<AppState>()
        .pending_package
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// 取走「打开皮肤配置」的暂存皮肤 id：管理器销毁后重建期间，皮肤右键
/// 「打开皮肤配置」的事件已在页面就绪前发出（丢失）——暂存由前端启动时
/// 幂等拉取（与 take_pending_package_install 同一约定，取走即清）。
#[tauri::command]
pub fn take_pending_open_config(window: tauri::WebviewWindow, app: AppHandle) -> Option<String> {
    require_manager(&window).ok()?;
    app.state::<AppState>()
        .pending_open_config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// 启动自动更新检测每进程只放行一次（管理器关窗即销毁后，重建会重跑前端
/// init——没有本闸门，挂着更新时每次打开管理器都重查重弹）。返回 true =
/// 本进程已做过；首次调用返回 false 并置位。手动「检查更新」不走本闸门。
#[tauri::command]
pub fn take_update_auto_checked(window: tauri::WebviewWindow, app: AppHandle) -> bool {
    if require_manager(&window).is_err() {
        return true; // 身份不明时按「已做过」处理：不放行自动检测
    }
    app.state::<AppState>()
        .update_auto_checked
        .swap(true, std::sync::atomic::Ordering::SeqCst)
}

// ─── 专注模式（语义定案见 focus.rs 模块头） ───

/// 专注模式面板读态
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct FocusModeInfo {
    active: bool,
    /// 用户偏好档（"hide" | "freeze" | "unload"）——只驱动动作选择器高亮
    action: String,
    /// 本次模式**进入时生效档**（"hide" | "freeze" | "unload"；未激活为空串）
    /// ——状态卡文案必须用它而非偏好档，否则模式激活中改偏好档会显示成
    /// 「卸载 · 已卸载 N 张」而实际按进入档归还（审查 A-11）
    entry_action: String,
    auto_fullscreen: bool,
    /// 白名单（focus_exempt 皮肤 id 集合）
    exempt: Vec<String>,
    /// 本次模式受影响皮肤数（进入时快照的大小；未激活为 0）——面板状态卡
    /// 的「已关闭 N 张」数据源
    affected_count: usize,
}

#[tauri::command]
pub fn get_focus_mode_state(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<FocusModeInfo, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    Ok(FocusModeInfo {
        active: cfg.focus_mode.active,
        action: cfg.focus_mode_action.clone(),
        entry_action: if cfg.focus_mode.active {
            cfg.focus_mode.action.clone()
        } else {
            String::new()
        },
        auto_fullscreen: cfg.focus_mode_auto_fullscreen,
        exempt: cfg
            .skin_settings
            .iter()
            .filter(|(_, c)| c.focus_exempt)
            .map(|(id, _)| id.clone())
            .collect(),
        affected_count: if cfg.focus_mode.active {
            cfg.focus_mode.snapshot.len()
        } else {
            0
        },
    })
}

/// 切换专注模式（面板主按钮）：返回切换后的激活态
#[tauri::command]
pub async fn toggle_focus_mode(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<bool, String> {
    require_manager(&window)?;
    if crate::focus::is_active(&app) {
        crate::focus::exit(&app, true).await?;
    } else {
        crate::focus::enter(&app, crate::focus::Trigger::Manual).await?;
    }
    Ok(crate::focus::is_active(&app))
}

/// 设置白名单豁免（皮肤行为配置归 skin_settings 自管——布局语义的边界不动）
#[tauri::command]
pub fn set_focus_exempt(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 皮肤须存在（手改配置/幽灵 id 不写）
    if !crate::skin::loader::scan_skins_directory(&state.skins_dir)
        .iter()
        .any(|s| s.id == skin_id)
    {
        return Err(crate::i18n::trf(
            &lang,
            crate::i18n::Key::SkinNotFound,
            &[&skin_id],
        ));
    }
    let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    // 播种必须按 manifest 默认（or_default 会把 skin.json 声明的尺寸/
    // 透明度/放置态冲成硬编码 300×200/1.0/贴桌面——未加载皮肤先勾豁免
    // 再加载即丢 manifest 默认，2026-09 审查 A3）
    runtime_entry_or_manifest(&state, &mut cfg, &skin_id).focus_exempt = on;
    config::save_config(&state.config_dir, &cfg)
        .map_err(|e| crate::i18n::trf(&lang, crate::i18n::Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 设置专注模式动作偏好档（"hide" | "freeze" | "unload"）——模式激活期间
/// 改档不影响本次还原口径（退出按进入档还原，见 focus.rs）
#[tauri::command]
pub fn set_focus_mode_action(
    window: tauri::WebviewWindow,
    app: AppHandle,
    action: String,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let action = match action.as_str() {
        "unload" => "unload",
        "freeze" => "freeze",
        _ => "hide",
    };
    let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    cfg.focus_mode_action = action.to_string();
    config::save_config(&state.config_dir, &cfg)
        .map_err(|e| crate::i18n::trf(&lang, crate::i18n::Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 设置「全屏时自动进入专注模式」（检测线程每拍现读配置，即时生效）
#[tauri::command]
pub fn set_focus_mode_auto_fullscreen(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    cfg.focus_mode_auto_fullscreen = on;
    config::save_config(&state.config_dir, &cfg)
        .map_err(|e| crate::i18n::trf(&lang, crate::i18n::Key::ConfigSaveFailed, &[&e.to_string()]))
}

#[tauri::command]
pub async fn remove_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    remove_skin_impl(app, skin_id, false).await
}

/// 把一条自定义事件投进**已加载**皮肤的页面（CLI `send-event` 用）。
///
/// 这是宿主写死的固定脚本（与 `push_skin_setting` 等处同一形状，属《关键机制》
/// 宿主信任清单），不做任意 JS 执行：调用方只能给事件名与 detail，页面里跑的
/// 永远是这一句 dispatchEvent。所以它**不给调用方任何皮肤能力**——皮肤能做什么
/// 由它自己 skin.json 的声明决定，而这里不会替它调 `__DESK_PP__.invoke`。
/// 皮肤不监听这个名字就什么都没发生，回了什么要靠 `logs` 读。
/// 投递给皮肤的那一句脚本（纯函数，形状有单测钉住）。名字与 detail 都走
/// serde 的字面量化，调用方给什么都不会变成可执行片段。
fn skin_event_script(event_name: &str, detail_json: &str) -> String {
    let name_lit = serde_json::to_string(event_name).unwrap_or_else(|_| String::from("\"\""));
    format!(
        "(function(){{var n={name_lit},d={detail};document.dispatchEvent(new CustomEvent(n,{{detail:d}}));}})();",
        name_lit = name_lit,
        detail = detail_json,
    )
}

pub(crate) fn send_skin_event(
    app: &AppHandle,
    skin_id: &str,
    event_name: &str,
    detail_json: &str,
) -> Result<(), String> {
    use tauri::Manager;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let window = state
        .registry
        .get(skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;
    let script = skin_event_script(event_name, detail_json);
    // eval 失败只可能是窗口刚好被销毁，事件投递本就 fire-and-forget，不回传错误
    let _ = window.eval(&script);
    Ok(())
}

// 片段：延迟移除（--defer）的后端实现，由 splice 脚本插入
/// 延迟移除清单的 sidecar 文件名（写在配置目录，与 config.json 同级）。
///
/// 为什么不塞进 `AppConfig` 字段：这条必须在**扫描皮肤之前**处理完，否则被让位的
/// 文件夹会重新被列为已安装皮肤；而 config.json 是在扫描之后才装载的，字段化就得
/// 改启动顺序。sidecar 还顺带不动导出给前端的类型（ts-rs 生成物零漂移）。
pub(crate) const PENDING_REMOVALS_FILE: &str = "pending-skin-removals.json";

/// 移除结果：`Done` = 目录已不在；`Deferred(name)` = 目录还在（skins 下的文件夹名），
/// 已登记待下次启动补删。
pub(crate) enum Removal {
    Done,
    Deferred(String),
}

/// 延迟移除清单读取（缺文件/坏文件都当空清单——它只是补删提示，不该拦住启动）。
pub(crate) fn read_pending_removals(config_dir: &std::path::Path) -> Vec<String> {
    let raw = match std::fs::read_to_string(config_dir.join(PENDING_REMOVALS_FILE)) {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    serde_json::from_str::<Vec<String>>(&raw).unwrap_or_default()
}

pub(crate) fn write_pending_removals(
    config_dir: &std::path::Path,
    list: &[String],
) -> Result<(), String> {
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(config_dir.join(PENDING_REMOVALS_FILE), text).map_err(|e| e.to_string())
}

/// 启动时补删延迟移除的文件夹：删掉的与已经不在的出清单，仍删不动的留到下轮。
/// 返回本轮真正删掉的条数（日志用）。
pub(crate) fn finish_pending_removals(
    config_dir: &std::path::Path,
    skins_dir: &std::path::Path,
) -> usize {
    let list = read_pending_removals(config_dir);
    if list.is_empty() {
        return 0;
    }
    let mut kept: Vec<String> = Vec::new();
    let mut removed = 0usize;
    for name in &list {
        // 只接受 skins 目录下的单层文件夹名：清单是磁盘上的可改文件，不能让它
        // 变成任意路径删除的入口
        let ok_name = !name.is_empty()
            && !name.contains('/')
            && !name.contains('\\')
            && name != "."
            && name != "..";
        if !ok_name {
            continue;
        }
        let path = skins_dir.join(name);
        if !path.exists() {
            removed += 1;
            continue;
        }
        match std::fs::remove_dir_all(&path) {
            Ok(()) => removed += 1,
            Err(_) => kept.push(name.clone()),
        }
    }
    if kept.len() != list.len() {
        if let Err(e) = write_pending_removals(config_dir, &kept) {
            log::warn!("pending removals: cannot save the list: {}", e);
        }
    }
    if removed > 0 {
        log::warn!(
            "pending removals: finished {} folder(s), {} still held",
            removed,
            kept.len()
        );
    }
    removed
}

/// 摘掉某个文件夹的待删条目（原名与让位后的 `.removed-*` 名一起清）。删除成功
/// 时调用，让清单只描述「确实还没删掉的东西」。
pub(crate) fn clear_pending_removal(config_dir: &std::path::Path, folder: &str) {
    let list = read_pending_removals(config_dir);
    let kept: Vec<String> = list
        .iter()
        .filter(|n| n.as_str() != folder && n.as_str() != format!(".removed-{}", folder))
        .cloned()
        .collect();
    if kept.len() != list.len() {
        if let Err(e) = write_pending_removals(config_dir, &kept) {
            log::warn!("pending removals: could not clear the entry: {}", e);
        }
    }
}

/// 把「目录还在」登记进延迟清单（已存在则不重复）。
pub(crate) fn note_pending_removal(config_dir: &std::path::Path, name: &str) -> Result<(), String> {
    let mut list = read_pending_removals(config_dir);
    if !list.iter().any(|n| n == name) {
        list.push(name.to_string());
        write_pending_removals(config_dir, &list)?;
    }
    Ok(())
}

/// 移除皮肤目录：**先原子改名让位，再尽力物理删**（返回改名那一步的错误）。
///
/// Windows 的 `remove_dir_all` 是「逐个删文件、最后 rmdir」：目录被占用时
/// （1.3.0 实测——某个 shell 的当前目录正好在皮肤文件夹里）文件已经删光、目录
/// 还在，留下半删的空壳。改名是原子的，改不动就一点没动。
///
/// 让位成功后物理删失败只留警告：`.removed-` 前缀由启动清扫
/// （`package::recover_interrupted_folder_ops`）兜底删除，不会永远占着盘；
/// 而皮肤目录已不在扫描里，注册项清理照走，状态是一致的。
/// `defer` = 目录改不动时**不报错而是登记待删**：把文件夹里的 `skin.json` 改名
/// （实测目录被占用时里面的文件仍可改名），皮肤扫描随即跳过该文件夹，等效于
/// 已移除；实体目录由 `finish_pending_removals` 在下次启动补删。
pub(crate) fn remove_skin_folder(
    skin_dir: &std::path::Path,
    skin_id: &str,
    defer: bool,
) -> Result<Removal, std::io::Error> {
    let folder = skin_dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| skin_id.to_string());
    let aside = skin_dir
        .parent()
        .map(|p| p.join(format!(".removed-{}", folder)))
        .unwrap_or_else(|| skin_dir.to_path_buf());
    if aside.exists() {
        // 上一次移除留下的待删副本会让 rename 撞名失败，先清掉
        let _ = std::fs::remove_dir_all(&aside);
    }
    let aside_name = match std::fs::rename(skin_dir, &aside) {
        Ok(()) => aside
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        Err(e) if defer => {
            // 让位失败：把清单文件摘掉，文件夹就不再被扫描成皮肤
            let manifest = skin_dir.join("skin.json");
            if std::fs::rename(&manifest, skin_dir.join(".skin.json.removed")).is_err() {
                return Err(e);
            }
            skin_dir
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        }
        Err(e) => return Err(e),
    };
    let target = skin_dir
        .parent()
        .map(|par| par.join(&aside_name))
        .unwrap_or_else(|| skin_dir.to_path_buf());
    if let Err(e) = std::fs::remove_dir_all(&target) {
        log::warn!(
            "remove_skin: {} still on disk, deferred to the startup sweep: {}",
            aside_name,
            e
        );
        return Ok(Removal::Deferred(aside_name));
    }
    Ok(Removal::Done)
}

/// remove_skin 的进程内实现（CLI 控制面走这条）。删的是用户磁盘上的皮肤目录，
/// 不提供撤销——装回来得有那个包，而我们手上没有。
pub(crate) async fn remove_skin_impl(
    app: AppHandle,
    skin_id: String,
    defer: bool,
) -> Result<(), String> {
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 与安装同一把锁（对齐 install_skin_package）：安装的三段式目录替换
    // 进行中并发删除会互踩目录，第二个请求在此排队
    let _install_guard = state.install_lock.lock().await;
    if state.registry.is_loaded(&skin_id) {
        return Err(tr(&lang, Key::UnloadBeforeRemove).to_string());
    }
    // remove_dir_all 期间持 settings_lock：与 set_skin_custom_setting /
    // skin_set_setting 的设置写入互斥，防设置写进半删的目录（皮肤删完
    // 重扫不到，设置悬空丢失）
    let _settings_guard = state
        .settings_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(skin_dir) = find_skin_dir(&state, &skin_id) {
        // **先改名让位，再物理删**。Windows 的 remove_dir_all 是「逐个删文件、
        // 最后 rmdir」：目录被占用时（1.3.0 实测——某个 shell 的当前目录正好在
        // 皮肤文件夹里）前面的文件已经删光、目录还在，留下半删的空壳，而注册项
        // 这次调用根本没动（返回 Err 早于改 config），要靠后续重扫与 prune 才对齐。
        // 改名是原子的：改不动 = 一点没动，占用只是让删除失败而不是删一半。
        match remove_skin_folder(&skin_dir, &skin_id, defer) {
            Ok(Removal::Deferred(name)) => {
                if let Err(e) = note_pending_removal(&state.config_dir, &name) {
                    log::warn!("remove_skin: could not record the deferred removal: {}", e);
                }
            }
            Ok(Removal::Done) => {
                // 删干净了就把这个文件夹的待删条目摘掉——历史遗留（上一次 --defer
                // 记的名）不清的话，清单里会留着指向不存在目录的条目（1.3.0 实测
                // 他测完后留着 ["stock-cli-smoke"]）。启动清扫虽会空跑一次并出清，
                // 但那只是兜底，成功路径就该保持清单干净。
                let name = skin_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                clear_pending_removal(&state.config_dir, &name);
            }
            Err(e) => {
                return Err(trf(&lang, Key::RemoveSkinBusy, &[&skin_id, &e.to_string()]));
            }
        }
    }
    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        app_config.loaded_skins.retain(|id| id != &skin_id);
        app_config.skin_settings.remove(&skin_id);
        // 分组归属一并清（否则残留随盘落存、重启才由 prune 清；会话内
        // 重装同 id 会复活旧分组归属——删除语义 = 干净移除，2026-09
        // 审查 F7）
        app_config.skin_group_map.remove(&skin_id);
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    // 专属热键的 OS 注册与簿记一并摘除（只删配置字段的话，该组合在会话
    // 内仍被 OS 占用（绑给他人报冲突）、重装同 id 皮肤会「幽灵生效」而
    // 面板显示未绑定——2026-09 审查 F6；失败仅留痕，重启全量重建自愈）
    if let Err(e) = crate::hotkey::set_skin_hotkey(&app, &skin_id, "") {
        log::warn!(
            "remove_skin: failed to unregister hotkey for '{}': {}",
            skin_id,
            e
        );
    }
    // 冻结簿记一并清理（手动 + 专注模式集合）——否则重装同 id 的皮肤
    // 「落地即冻结」，幽灵状态无 UI 可解释（审查 A-13）
    crate::window::factory::forget_skin_frozen(&skin_id);
    Ok(())
}

/// 皮肤多开（方案 A：完整副本）：克隆皮肤文件夹为新 id + 新名称的独立
/// 皮肤——之后它与「又装了一个皮肤」无法区分，设置/窗口配置/预览各自
/// 独立。副本 skin.json 写入 x-driftlet-origin 记录来源（供未来「从源
/// 同步副本」；SkinManifest 不拒绝未知字段，旧宿主读到安全）。
#[tauri::command]
pub async fn duplicate_skin(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<SkinInfo, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 与安装/删除同一把锁：目录复制期间并发安装/删除会互踩目录
    let _install_guard = state.install_lock.lock().await;
    // 复制运行中的文件夹会撞预览图/缓存写入竞态——与删除同口径，先卸载
    if state.registry.is_loaded(&skin_id) {
        return Err(tr(&lang, Key::UnloadBeforeDuplicate).to_string());
    }
    // 复制期间持 settings_lock：与 settings.json 写入互斥（同 remove_skin）
    let _settings_guard = state
        .settings_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let skins = loader::scan_skins_directory(&state.skins_dir);
    let source = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;
    let source_dir = source.directory.clone();
    let source_name = source.manifest.name_zh.clone().unwrap_or_default();
    let source_name_en = source.manifest.name_en.clone();
    let source_version = source.manifest.version.clone();

    // 新 id：<id>-copy，占用则 -copy-2 / -copy-3…；基名截断保 id ≤ 64
    //（validate_skin_id 上限；id 是 ASCII，按字节截断安全）
    let mut n = 1u32;
    let new_id = loop {
        let suffix = if n == 1 {
            "-copy".to_string()
        } else {
            format!("-copy-{}", n)
        };
        let keep = 64usize.saturating_sub(suffix.len()).min(skin_id.len());
        let candidate = format!("{}{}", &skin_id[..keep], suffix);
        if !skins.iter().any(|s| s.id == candidate) {
            break candidate;
        }
        n += 1;
    };
    // 名称与 id 序号同序；名称本就可重复，不强制唯一
    let copy_name = if n == 1 {
        format!("{} 副本", source_name)
    } else {
        format!("{} 副本 {}", source_name, n)
    };
    let copy_name_en = source_name_en.map(|ne| {
        if n == 1 {
            format!("{} Copy", ne)
        } else {
            format!("{} Copy {}", ne, n)
        }
    });

    let new_dir = state.skins_dir.join(&new_id);
    // 三段式（与安装/首装种子同款纪律）：先拷进 `.staging-` 暂存目录，
    // 改写也在暂存里做，最后 rename 就位——崩溃留下的是点开头目录
    //（扫描跳过、启动时 recover_interrupted_folder_ops 回收）；直拷最终
    // 目录的半截拷贝会成为「列表不可见、remove_skin 够不到」的永久残留
    //（2026-09 审查 F5）。拷贝/改写失败清暂存。
    let staging_dir = state.skins_dir.join(format!(".staging-{}", new_id));
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    package::copy_dir_recursive(&source_dir, &staging_dir).map_err(|e| {
        let _ = std::fs::remove_dir_all(&staging_dir);
        trf(&lang, Key::DuplicateSkinFailed, &[&e.to_string()])
    })?;

    // 改写副本 skin.json（暂存目录内）：id / name(_en) / x-driftlet-origin，
    // 其余逐字保留
    {
        let rewrite = || -> Result<(), String> {
            let manifest_path = staging_dir.join("skin.json");
            let raw = std::fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
            let mut json: serde_json::Value =
                serde_json::from_str(raw.trim_start_matches('\u{feff}'))
                    .map_err(|e| e.to_string())?;
            json["id"] = serde_json::Value::String(new_id.clone());
            // 迁移旧字段名 name → name_zh：两键并存会让 serde 按 duplicate
            // field 拒载（alias 与新键同槽），改写身份时必须顺手摘掉旧键；
            // 源中文名为空（单语言英文皮肤只填 name_en）时不写 name_zh——
            // 写个 " 副本" 会让副本在中文界面摆脱回退链、显示残名
            let obj = json.as_object_mut().unwrap();
            obj.remove("name");
            if !copy_name.is_empty() {
                obj.insert(
                    "name_zh".into(),
                    serde_json::Value::String(copy_name.clone()),
                );
            }
            if let Some(ne) = &copy_name_en {
                obj.insert("name_en".into(), serde_json::Value::String(ne.clone()));
            }
            let origin = match &source_version {
                Some(v) => format!("{}@{}", skin_id, v),
                None => skin_id.clone(),
            };
            json["x-driftlet-origin"] = serde_json::Value::String(origin);
            let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
            // 暂存目录内裸写即可——原子性由就位 rename 保证（半截写留在
            // 点开头目录里，启动恢复回收）
            std::fs::write(&manifest_path, text).map_err(|e| e.to_string())?;
            Ok(())
        };
        // 改写失败不留半成品目录（皮肤列表里出现一个坏皮肤比没有更糟）
        if let Err(e) = rewrite() {
            let _ = std::fs::remove_dir_all(&staging_dir);
            return Err(trf(&lang, Key::DuplicateSkinFailed, &[&e]));
        }
    }
    // 就位（新 id 经上方循环确认未被占用）
    if let Err(e) = std::fs::rename(&staging_dir, &new_dir) {
        let _ = std::fs::remove_dir_all(&staging_dir);
        return Err(trf(&lang, Key::DuplicateSkinFailed, &[&e.to_string()]));
    }

    // 窗口配置深拷贝给副本（继承当前调整），位置偏移 +32——两窗完全重叠
    // 时用户会以为「没开出来」。自启清单不带入：副本默认不加载；专属热键
    // 不带入：同一组合只能注册一处，克隆会让源/副本在重启后按 HashMap
    // 迭代序不确定归属（审查发现）——副本热键清空，需要时用户自配
    {
        let mut app_config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dup) = app_config
            .skin_settings
            .get(&skin_id)
            .cloned()
            .map(|mut c| {
                c.x = c.x.map(|x| x + 32);
                c.y = c.y.map(|y| y + 32);
                c.hotkey = String::new();
                c
            })
        {
            app_config.skin_settings.insert(new_id.clone(), dup);
        }
        config::save_config(&state.config_dir, &app_config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }

    // 重扫取 SkinInfo 返回（前端选中副本/提示用）
    let skins2 = loader::scan_skins_directory(&state.skins_dir);
    let new_skin = skins2
        .iter()
        .find(|s| s.id == new_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[new_id.as_str()]))?;
    let preview = loader::find_preview_image(&new_skin.directory);
    Ok(SkinInfo {
        id: new_skin.id.clone(),
        name_zh: new_skin.manifest.name_zh.clone().unwrap_or_default(),
        name_en: new_skin.manifest.name_en.clone(),
        author: new_skin.manifest.author.clone(),
        version: new_skin.manifest.version.clone(),
        description_zh: new_skin.manifest.description_zh.clone(),
        description_en: new_skin.manifest.description_en.clone(),
        loaded: false,
        hidden: false,
        frozen: false,
        preview,
    })
}

/// 从源同步副本（皮肤多开的下半章）：源皮肤更新后，用源文件夹重放副本
/// 内容——副本的 settings.json（设置值）与窗口配置（skin_settings[副本id]）
/// 全保留；副本 manifest 只保留 id/name_zh/name_en（副本身份），其余跟随源，
/// `x-driftlet-origin` 刷新为源当前版本。返回源当前版本号（前端展示用）。
#[tauri::command]
pub async fn sync_skin_copy(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<String, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 与安装/删除/创建副本同一把锁：目录替换期间并发安装会互踩
    let _install_guard = state.install_lock.lock().await;
    // 运行中拒绝：替换运行中文件夹会撞预览图/缓存写入（与删除/副本同口径）
    if state.registry.is_loaded(&skin_id) {
        return Err(tr(&lang, Key::UnloadBeforeDuplicate).to_string());
    }
    let _settings_guard = state
        .settings_lock
        .lock()
        .unwrap_or_else(|e| e.into_inner());

    let skins = loader::scan_skins_directory(&state.skins_dir);
    let copy = skins
        .iter()
        .find(|s| s.id == skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]))?;
    let origin = copy.origin.clone().ok_or_else(|| {
        trf(
            &lang,
            Key::SyncCopyFailed,
            &["不是副本皮肤（无 x-driftlet-origin 标记）"],
        )
    })?;
    let (origin_id, _) = origin.split_once('@').unwrap_or((origin.as_str(), ""));
    let source = skins
        .iter()
        .find(|s| s.id == origin_id)
        .ok_or_else(|| tr(&lang, Key::SourceSkinMissing).to_string())?;
    let new_version = source.manifest.version.clone().unwrap_or_default();

    replay_source_into_copy(copy, source).map_err(|e| trf(&lang, Key::SyncCopyFailed, &[&e]))?;
    Ok(new_version)
}

/// 三段式重放（复用安装同款让位备份语义）：副本文件夹挪为 `.<folder>.old`
/// → 源文件夹拷入 → 恢复 settings.json → 重写副本 manifest（保留副本
/// 身份 id/name/name_en + 刷新 origin 版本）→ 清理让位备份；任一步失败
/// 还原为同步前状态。错误文本经调用方包 Key::SyncCopyFailed 本地化。
fn replay_source_into_copy(
    copy: &crate::skin::types::Skin,
    source: &crate::skin::types::Skin,
) -> Result<(), String> {
    let copy_dir = &copy.directory;
    let folder_name = copy_dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let aside = copy_dir.with_file_name(format!(".{}.old", folder_name));
    if aside.exists() {
        let _ = std::fs::remove_dir_all(&aside);
    }

    // 同步前取出要保留的东西：设置值原文 + 副本身份三件套
    let old_settings = crate::skin::settings::load_skin_settings(copy_dir);
    let copy_id = copy.id.clone();
    let copy_name = copy.manifest.name_zh.clone().unwrap_or_default();
    let copy_name_en = copy.manifest.name_en.clone();

    std::fs::rename(copy_dir, &aside).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(), String> {
        package::copy_dir_recursive(&source.directory, copy_dir).map_err(|e| e.to_string())?;
        // 设置值回写（源的 schema 可能已变：新增项用默认、删除项失效——
        // 与安装更新的保留语义同款，effective_settings 合并时兜住）
        if !old_settings.is_empty() {
            crate::skin::settings::save_skin_settings(copy_dir, &old_settings)
                .map_err(|e| e.to_string())?;
        }
        // manifest 重写：以源的新文件为基础，只换回副本身份与来源标记
        let manifest_path = copy_dir.join("skin.json");
        let raw = std::fs::read_to_string(&manifest_path).map_err(|e| e.to_string())?;
        let mut json: serde_json::Value =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        json["id"] = serde_json::Value::String(copy_id.clone());
        // 迁移旧字段名 name → name_zh（duplicate field 拒载防护，与
        // duplicate_skin 同理由）；空中文名不写 name_zh，保持回退链干净
        let obj = json.as_object_mut().unwrap();
        obj.remove("name");
        if !copy_name.is_empty() {
            obj.insert(
                "name_zh".into(),
                serde_json::Value::String(copy_name.clone()),
            );
        }
        match &copy_name_en {
            Some(ne) => {
                json["name_en"] = serde_json::Value::String(ne.clone());
            }
            None => {
                // 副本创建时无英文名：跟随源（源若新增 name_en 自然继承）
                if json.get("name_en").is_some() && source.manifest.name_en.is_none() {
                    json.as_object_mut().unwrap().remove("name_en");
                }
            }
        }
        let origin_marker = match &source.manifest.version {
            Some(v) => format!("{}@{}", source.id, v),
            None => source.id.clone(),
        };
        json["x-driftlet-origin"] = serde_json::Value::String(origin_marker);
        let text = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
        std::fs::write(&manifest_path, text).map_err(|e| e.to_string())?;
        Ok(())
    })();

    if let Err(e) = result {
        let _ = std::fs::remove_dir_all(copy_dir);
        let _ = std::fs::rename(&aside, copy_dir);
        return Err(e);
    }
    let _ = std::fs::remove_dir_all(&aside);
    Ok(())
}

// ─── App Config ───

#[tauri::command]
pub fn get_app_config(window: tauri::WebviewWindow, app: AppHandle) -> Result<AppConfig, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    Ok(config.clone())
}

// ─── Settings ───

/// 自启动同步统一入口（pub(crate)：backup.rs 导入重建也走这里）。
/// 并发开关竞态的幂等处理：auto-launch 的 `disable()` 在 Run 值不存在时
/// 报 os error 2（注册表 DeleteValue 找不到值）——反复/并发点开关会撞出
///（用户实测：设置页反复随机点选项，极小概率弹「系统找不到指定的文件」）。
/// 串行化同向调用；「已关闭」按目标已达处理。enable 的 os error 2
///（Run 键缺失 = 环境故障）与 is_enabled 读失败照常透传。
pub(crate) fn sync_autostart(app: &AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    static AUTOSTART_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = AUTOSTART_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let r = if on {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    };
    match r {
        Ok(()) => Ok(()),
        Err(e) if !on && e.to_string().contains("(os error 2)") => Ok(()), // 已关 = 目标态
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub fn set_autostart(window: tauri::WebviewWindow, app: AppHandle, on: bool) -> Result<(), String> {
    require_manager(&window)?;
    sync_autostart(&app, on)?;

    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.autostart = on;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

#[tauri::command]
pub fn get_autostart(window: tauri::WebviewWindow, app: AppHandle) -> Result<bool, String> {
    require_manager(&window)?;
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_theme(
    window: tauri::WebviewWindow,
    app: AppHandle,
    theme: String,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 主题值白名单：config.json 可手改，非法值归一为 auto
    let theme = match theme.as_str() {
        "light" | "dark" | "auto" => theme,
        _ => "auto".to_string(),
    };
    {
        let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        config.theme = theme.clone();
        config::save_config(&state.config_dir, &config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    // 日志窗开着时同步主题（其主题烘焙在建窗 URL 里，不推会停在旧主题）
    let _ = app.emit_to("log", "app-log-theme", &theme);

    // 推送已加载皮肤：更新桥成员并派发事件（auto 已折算成具体主题——与
    // set_language 同款模式；皮肤不监听也不受影响，下次 reload 时桥会烘焙新主题）
    let theme_json = serde_json::to_string(&config::current_theme(&state))
        .unwrap_or_else(|_| "\"light\"".into());
    let script = format!(
        r#"(function(){{if(!window.__DESK_PP__)return;window.__DESK_PP__.theme={t};document.dispatchEvent(new CustomEvent('desk-theme-changed',{{detail:{{theme:{t}}}}}));}})();"#,
        t = theme_json
    );
    for id in state.registry.loaded_ids() {
        if let Some(win) = state.registry.get(&id) {
            let _ = win.eval(&script);
        }
    }
    Ok(())
}

/// 皮肤热重载总开关（持久化 config.hot_reload + 即时翻转运行时标志）。
/// 仅影响 debug 构建的 watcher（release 从不启动 watcher）。
#[tauri::command]
pub fn set_hot_reload(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    state
        .hot_reload_enabled
        .store(on, std::sync::atomic::Ordering::Relaxed);
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.hot_reload = on;
    // 落盘失败回滚运行时标志（与 set_skin_zoom 的回滚同纪律——否则内存
    // =on/磁盘=off 分叉到会话结束，审查发现）
    config::save_config(&state.config_dir, &config).map_err(|e| {
        state
            .hot_reload_enabled
            .store(!on, std::sync::atomic::Ordering::Relaxed);
        trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()])
    })
}

// ─── Update Check ───

/// 启动更新检测：查公开仓库 GitHub 最新 release 并与当前版本比较。阻塞
/// HTTPS 调用放 spawn_blocking（内部 10s 超时）；网络失败/无 release 返回
/// Err，前端静默忽略。开关（config.update_check）由前端在调用前把关。
/// 结果附 `installer_sha256`（release 说明解析的官方哈希）与
/// `installer_ready`（该版本安装包是否已就位且通过核对——true 前端跳过
/// 下载直接「立即安装」）。
#[tauri::command]
pub async fn check_update(
    window: tauri::WebviewWindow,
    app: AppHandle,
) -> Result<crate::update::UpdateCheckResult, String> {
    require_manager(&window)?;
    let config_dir = app.state::<AppState>().config_dir.clone();
    tauri::async_runtime::spawn_blocking(move || crate::update::fetch_latest_release(&config_dir))
        .await
        .map_err(|e| e.to_string())?
}

/// 更新检测开关（持久化 config.update_check，默认开；无运行时镜像要同步）。
#[tauri::command]
pub fn set_update_check(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.update_check = on;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 标题栏警告徽标的检测态（红 = 提权运行，黄 = WebView2 运行时低于渲染
/// 地板）。两者都是进程/系统级静态事实——提权在进程启动时固定、运行时
/// 版本随系统装态——管理器建窗时查一次即可；可见性另由前端按
/// config.titlebar_warnings 开关门控（关闭时前端不渲染，本命令照常可查）。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct TitlebarWarnings {
    pub running_elevated: bool,
    pub webview2_below_floor: bool,
}

#[tauri::command]
pub fn get_titlebar_warnings(window: tauri::WebviewWindow) -> Result<TitlebarWarnings, String> {
    require_manager(&window)?;
    let elevated = crate::elevation::is_elevated();
    Ok(TitlebarWarnings {
        running_elevated: elevated,
        webview2_below_floor: crate::webview2::runtime_below_floor(),
    })
}

/// 标题栏警告徽标开关（持久化 config.titlebar_warnings，默认开；前端监听
/// driftlet:titlebar-warnings-changed 事件即时重绘，无运行时镜像要同步）。
#[tauri::command]
pub fn set_titlebar_warnings(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.titlebar_warnings = on;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 冻结/解冻单个皮肤（运行时状态，不持久化）：冻结 = 该皮肤演示层定格
///（rAF 降 1fps、CSS 动画暂停、定时器下限 1s——画面定格但照常显示）；
/// 解冻 = 还原回原速。托盘「皮肤冻结」子菜单与本命令同走
/// factory::set_skin_frozen + sync_tray_toggle_item 勾选同步。
#[tauri::command]
pub fn set_skin_frozen(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    if !state.registry.is_loaded(&skin_id) {
        return Err(crate::i18n::tr(&lang, crate::i18n::Key::SkinNotLoaded).to_string());
    }
    crate::window::factory::set_skin_frozen(&app, &skin_id, on);
    crate::hotkey::sync_tray_toggle_item(&app);
    Ok(())
}

/// 隐藏皮肤暂停渲染开关（持久化 config.pause_rendering_when_hidden，默认开；
/// 生效点 = factory 隐藏落地闸）。关→开切换时已隐藏的皮肤不回补节流（下次
/// 显隐循环生效）；开→关时已隐藏的皮肤由各自下一次 show 前的 SetIsVisible(true)
/// 归位——配对纪律不变，绝不留 false 残留。
#[tauri::command]
pub fn set_pause_rendering_when_hidden(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.pause_rendering_when_hidden = on;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 撤销一次命令行操作（管理器通知栏的「撤销」按钮调用）。
/// 撤销栈只在进程内有效，见 cli_server::undo_action。**必须是 async**：
/// 同步命令在 IPC 处理线程上 block_on 建窗会死锁（见该函数头注）。
#[tauri::command]
pub async fn cli_undo_action(
    window: tauri::WebviewWindow,
    app: AppHandle,
    id: u64,
) -> Result<String, String> {
    require_manager(&window)?;
    crate::cli_server::undo_action(&app, id).await
}

/// 打开/关闭命令行控制面。**默认关**：开着等于允许本机同用户进程通过
/// `driftlet.exe <op>` 改应用状态（含 backup-import 整体覆盖 config+skins），
/// 所以只读命令随时可用、写命令必须显式打开这个开关。
#[tauri::command]
pub fn set_cli_control(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.cli_control_enabled = on;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    log::info!("cli control {}", if on { "ENABLED" } else { "disabled" });
    Ok(())
}

/// 实验：共享皮肤渲染进程开关（默认开）。**只在启动时生效**——WebView2 的浏览器
/// 参数在环境创建时确定，运行期改会造出参数不一致的窗口，故这里只落盘，界面提示
/// 「完全退出应用后重启生效」。取值与生效点见 factory::SHARE_RENDERER_PROCESS 头注。
#[tauri::command]
pub fn set_share_renderer_process(
    window: tauri::WebviewWindow,
    app: AppHandle,
    on: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.share_renderer_process = on;
    // 用户手动改开关 = 已接管，清除自动回退的待通知标记（否则开关明明是
    // 开的却挂着「已自动关闭」的待弹通知，下次管理器就绪会弹过期 toast）
    config.share_renderer_auto_disabled = false;
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 共享档频繁崩溃的自动回退落点（window/recovery.rs 的预算耗尽分支经
/// worker 线程调这里——COM handler 在 UI 线程，不许碰 config 锁）。
/// 开关落盘关闭 + 置一次性通知标记；下次完全重启恢复每皮肤独立
/// renderer（浏览器参数在环境创建时定型，会话内拆不回）。
/// config 已是关（用户手关/已翻过）则跳过——不覆盖用户选择、不重复写盘。
#[cfg(target_os = "windows")]
pub(crate) fn apply_renderer_sharing_fallback(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    if !config.share_renderer_process {
        return;
    }
    config.share_renderer_process = false;
    config.share_renderer_auto_disabled = true;
    match config::save_config(&state.config_dir, &config) {
        Ok(()) => log::warn!(
            "shared skin renderer auto-disabled after repeated renderer crashes — per-skin renderers resume on next full restart"
        ),
        Err(e) => log::error!("renderer-sharing fallback: save_config failed: {}", e),
    }
}

/// 自动回退通知的一次性拉取（hotkey_error 同款约定）：管理器就绪时拉，
/// 置位则清除标记并落盘后返回 true，前端 toast 告知用户开关已被自动关闭。
#[tauri::command]
pub fn take_renderer_fallback_notice(window: tauri::WebviewWindow, app: AppHandle) -> bool {
    if require_manager(&window).is_err() {
        return false;
    }
    let state = app.state::<AppState>();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    if !config.share_renderer_auto_disabled {
        return false;
    }
    config.share_renderer_auto_disabled = false;
    if let Err(e) = config::save_config(&state.config_dir, &config) {
        log::error!("take_renderer_fallback_notice: save_config failed: {}", e);
    }
    true
}

/// 跳转 GitHub 最新 release 下载页。URL 后端固定（不接受前端入参）；
/// 复用皮肤接口的 open_target_impl（Windows = ShellExecuteW 直开默认浏览器）。
#[tauri::command]
pub fn open_release_page(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_manager(&window)?;
    let lang = app.state::<AppState>().lang();
    crate::skin_api::open_target_impl(crate::update::RELEASES_LATEST_URL, &lang)
}

/// 跳转公开仓库主页（关于页「仓库地址」）。URL 后端固定（不接受前端入参）；
/// 与 open_release_page 同走 open_target_impl。
#[tauri::command]
pub fn open_repo_page(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_manager(&window)?;
    let lang = app.state::<AppState>().lang();
    crate::skin_api::open_target_impl(crate::update::REPO_URL, &lang)
}

/// 最终用户协议全文（关于页「用户协议 → 查看」）。与安装器许可页同一对
/// 语言文件（include_str! 编译期嵌入，单一事实源）：中文界面取纯中文版、
/// 其余界面取英文版（与安装器许可页的按语言口径一致——安装器由 NSIS
/// LicenseLangString 按安装语言选择）。NSIS 要求文件 UTF-8 带 BOM，
/// 下发前端前剥掉
#[tauri::command]
pub fn get_user_agreement(window: tauri::WebviewWindow, app: AppHandle) -> Result<String, String> {
    require_manager(&window)?;
    let lang = app.state::<AppState>().lang();
    let text = match lang.as_str() {
        "zh-CN" => include_str!("../windows/installer-license-zh.txt"),
        _ => include_str!("../windows/installer-license-en.txt"),
    };
    Ok(text.trim_start_matches('\u{feff}').to_string())
}

/// 自动下载新版安装包到更新目录（固定文件名覆盖旧包 + 分段 .part 起手
/// 全清不留垃圾）。多源竞速 + 分段并行提速（国内直连 GitHub 常极慢），
/// 官方 SHA-256 在时镜像源才参与、落盘哈希不符即废；完成才返回路径——
/// 前端在下载完成后才提示安装。进度经 update-download-progress 事件节流
/// 下发（前端进度条）。`sha256` = check_update 带回的官方哈希（老
/// release 无 → 只走 GitHub 直连）。
#[tauri::command]
pub async fn download_update(
    window: tauri::WebviewWindow,
    app: AppHandle,
    url: String,
    version: String,
    sha256: Option<String>,
) -> Result<String, String> {
    require_manager(&window)?;
    let config_dir = app.state::<AppState>().config_dir.clone();
    // 在途互斥：自动/手动检测叠开两路会共用分段文件名互踩（审查 F9）
    let _download_gate = crate::update::try_begin_download()
        .ok_or_else(|| "an update download is already in progress".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let window = window;
        let on_progress = move |p: crate::update::DownloadProgress| {
            let sources: Vec<serde_json::Value> = p
                .sources
                .iter()
                .map(|s| {
                    serde_json::json!({
                        "index": s.index,
                        "downloaded": s.downloaded,
                        "total": s.total,
                    })
                })
                .collect();
            let payload = serde_json::json!({
                "stage": match p.stage {
                    crate::update::ProgressStage::Connecting => "connecting",
                    crate::update::ProgressStage::Downloading => "downloading",
                    crate::update::ProgressStage::Verifying => "verifying",
                    crate::update::ProgressStage::Done => "done",
                },
                "sources": sources,
            });
            let _ = window.emit("update-download-progress", payload);
        };
        crate::update::download_installer(
            &config_dir,
            &url,
            &version,
            sha256.as_deref(),
            &on_progress,
        )
        .map(|p| p.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 立即安装：启动已下载的安装包并整站退出（NSIS 需要 exe 不被占用才能
/// 覆盖；安装器的 CheckIfAppIsRunning 会等本进程退掉）。安装包必须存在
/// 于固定更新目录且通过 verified_installer 核对（版本标记 + SHA-256——
/// 「立即安装」是可信动作，不能执行被第三方改写过的安装包，审查 H2）。
#[tauri::command]
pub fn install_update(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let installer = crate::update::verified_installer(&state.config_dir)?;
    std::process::Command::new(&installer)
        .spawn()
        .map_err(|e| e.to_string())?;
    // 安装器已起——整站退出让 NSIS 能覆盖 exe
    crate::tray::graceful_exit(&app);
    Ok(())
}

/// Persist the UI language ("zh-CN" | "en"), update runtime state, and
/// rebuild the tray menu so it switches language immediately. 已加载的皮肤
/// 窗口同步收到 desk-language-changed 事件（皮肤可让自己的界面跟随切换）。
#[tauri::command]
pub fn set_language(
    window: tauri::WebviewWindow,
    app: AppHandle,
    language: String,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 非法语言值归一到支持的语言（未知一律回 zh-CN）
    let language = crate::i18n::normalize(&language).to_string();
    {
        let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        config.language = language.clone();
        config::save_config(&state.config_dir, &config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    *state.language.lock().unwrap_or_else(|e| e.into_inner()) = language.clone();
    crate::tray::rebuild_tray_menu(&app, &language);

    // 推送已加载皮肤：更新桥成员并派发事件（皮肤不监听也不受影响，下次
    // reload 时桥会烘焙新语言）。eval 失败（窗口正在销毁）仅忽略。
    let lang_json = serde_json::to_string(&language).unwrap_or_else(|_| "\"zh-CN\"".into());
    let script = format!(
        r#"(function(){{if(!window.__DESK_PP__)return;window.__DESK_PP__.language={l};document.dispatchEvent(new CustomEvent('desk-language-changed',{{detail:{{language:{l}}}}}));}})();"#,
        l = lang_json
    );
    for id in state.registry.loaded_ids() {
        if let Some(win) = state.registry.get(&id) {
            let _ = win.eval(&script);
        }
    }
    // 日志窗开着时也同步：它的语言烘焙在建窗 URL 里，不推会停在旧语言
    let _ = app.emit_to("log", "app-log-language", &language);
    Ok(())
}

/// Persist the global toggle-visibility hotkey ("" = disabled) and swap the
/// live registration; on registration failure the previous hotkey is
/// restored and the new value is NOT persisted.
#[tauri::command]
pub fn set_hotkey(
    window: tauri::WebviewWindow,
    app: AppHandle,
    hotkey: String,
) -> Result<(), String> {
    require_manager(&window)?;
    crate::hotkey::apply_hotkey(&app, hotkey.trim())?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    config.hotkey_toggle_skins = hotkey.trim().to_string();
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 设置某皮肤的专属显隐热键（"" = 清除）。先注册后落盘（与 set_hotkey
/// 同款纪律：校验/冲突/OS 注册失败一律不写配置）；注册表常驻——皮肤
/// 未加载时按下静默无效果。
#[tauri::command]
pub fn set_skin_hotkey(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    hotkey: String,
) -> Result<(), String> {
    require_manager(&window)?;
    crate::hotkey::set_skin_hotkey(&app, &skin_id, hotkey.trim())?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    if hotkey.trim().is_empty() {
        // 清除：条目在则清空字段，不在则无事（不给幽灵 id 播种）
        if let Some(entry) = config.skin_settings.get_mut(&skin_id) {
            entry.hotkey = String::new();
        }
    } else {
        // 皮肤须存在（与 set_focus_exempt 同口径：幽灵 id 不播种、不绑键——
        // 注意 OS 注册已在上面完成，此处报错前回滚注册）
        if !crate::skin::loader::scan_skins_directory(&state.skins_dir)
            .iter()
            .any(|s| s.id == skin_id)
        {
            drop(config);
            let _ = crate::hotkey::set_skin_hotkey(&app, &skin_id, "");
            return Err(trf(&lang, Key::SkinNotFound, &[skin_id.as_str()]));
        }
        // 播种按 manifest 默认（or_default 会把 skin.json 声明的默认尺寸/
        // 透明度/放置态冲成硬编码值——2026-09 审查 A3）
        runtime_entry_or_manifest(&state, &mut config, &skin_id).hotkey = hotkey.trim().to_string();
    }
    config::save_config(&state.config_dir, &config)
        .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))
}

/// 管理器显隐单个皮肤（编辑器「隐藏/显示皮肤」按钮与皮肤组批量操作
/// 共用）。与皮肤侧 skin_hide/skin_show 同一窗口动作、同一同步漏斗
///（hotkey::sync_tray_toggle_item：托盘勾选与管理器列表/编辑器的
/// 「已隐藏」徽标按真实窗口状态刷新）；只显示不抢焦点。
#[tauri::command]
pub fn set_skin_visibility(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
    visible: bool,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // 存在性校验（原样保留 SkinNotLoaded 报错语义）；显隐动作走淡入淡出
    //（hide 侧异步落地，落地后漏斗自同步终态）
    state
        .registry
        .get(&skin_id)
        .ok_or_else(|| tr(&lang, Key::SkinNotLoaded).to_string())?;
    if visible {
        factory::show_skin_window_fade(&app, &skin_id);
    } else {
        factory::hide_skin_window_fade(&app, &skin_id);
    }
    crate::hotkey::sync_tray_toggle_item(&app);
    Ok(())
}

/// 皮肤分组整体写（侧栏分组管理）：前端持有完整状态，任何组操作后就地
/// 整体回写。白名单归一（config.json 也可手改）：组名 trim 后 1–64 字符、
/// 组数 ≤64、组 id 去重（保首个）；归属表剔除空键与指向不存在组的条目
///（皮肤回落「未分组」语义）。
#[tauri::command]
pub fn set_skin_groups(
    window: tauri::WebviewWindow,
    app: AppHandle,
    groups: Vec<SkinGroup>,
    map: std::collections::HashMap<String, String>,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();

    let mut clean_groups: Vec<SkinGroup> = Vec::new();
    for mut g in groups {
        g.name = g.name.trim().to_string();
        if g.id.is_empty() || g.id.len() > 64 || g.name.is_empty() || g.name.chars().count() > 64 {
            continue;
        }
        if clean_groups.iter().any(|x| x.id == g.id) {
            continue;
        }
        clean_groups.push(g);
        if clean_groups.len() >= 64 {
            break;
        }
    }
    let clean_map: std::collections::HashMap<String, String> = map
        .into_iter()
        .filter(|(sid, gid)| {
            !sid.is_empty() && sid.len() <= 64 && clean_groups.iter().any(|g| &g.id == gid)
        })
        .collect();

    let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
    // 保存失败回滚内存态（对齐 set_skin_zoom_impl 范式）：先改后存不回滚会让
    // 内存=新、盘=旧、下一次任意保存把内存态落盘（审查 F3-A——前端
    // _commitGroups 失败回滚 UI，三方分歧由此而来）
    let prev_groups = std::mem::replace(&mut config.skin_groups, clean_groups);
    let prev_map = std::mem::replace(&mut config.skin_group_map, clean_map);
    if let Err(e) = config::save_config(&state.config_dir, &config) {
        config.skin_groups = prev_groups;
        config.skin_group_map = prev_map;
        return Err(trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]));
    }
    Ok(())
}

/// 捕获当前桌面布置（已加载集 + 各自几何与显隐）为一份布局快照，**不写进
/// cfg.layouts**。capture_layout 用它命名保存；CLI 的 apply-layout 用它做撤销
/// 的前态（撤销 = 把这份没名字、没落盘的快照再应用一次）。
/// id / name 留空由调用方填。
pub(crate) fn snapshot_current_layout(state: &AppState) -> LayoutPreset {
    let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
    let mut skins = std::collections::HashMap::new();
    for id in state.registry.loaded_ids() {
        let visible = state
            .registry
            .get(&id)
            .map(|w| w.is_visible().unwrap_or(true))
            .unwrap_or(true);
        let rc = cfg.skin_settings.get(&id).cloned().unwrap_or_default();
        skins.insert(
            id,
            LayoutSkin {
                x: rc.x,
                y: rc.y,
                width: rc.width,
                height: rc.height,
                visible,
            },
        );
    }
    LayoutPreset {
        id: String::new(),
        name: String::new(),
        skins,
    }
}

/// 布局方案：把当前桌面状态（已加载集 + 各皮肤几何/显隐）捕获为命名方案。
/// overwrite_id 给定时覆盖既有方案（保 id 与数组位序——面板「覆盖」操作），
/// 否则新增（id = l-<毫秒时间戳>）。空加载集合法（「清空桌面」方案）。
/// 返回捕获到的方案本体（面板展示/回写用）。
#[tauri::command]
pub fn capture_layout(
    window: tauri::WebviewWindow,
    app: AppHandle,
    name: String,
    overwrite_id: Option<String>,
) -> Result<LayoutPreset, String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 64 {
        return Err(tr(&lang, Key::LayoutNameInvalid).to_string());
    }

    let preset = {
        let mut p = snapshot_current_layout(&state);
        p.id = overwrite_id
            .clone()
            .unwrap_or_else(|| format!("l-{}", now_millis()));
        p.name = name;
        p
    };

    {
        let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        match &overwrite_id {
            Some(oid) => {
                let Some(slot) = config.layouts.iter_mut().find(|l| &l.id == oid) else {
                    return Err(trf(&lang, Key::LayoutNotFound, &[oid]));
                };
                *slot = preset.clone();
            }
            None => config.layouts.push(preset.clone()),
        }
        config::save_config(&state.config_dir, &config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    // 布局清单变了：托盘「布局方案」子菜单同步重建。守卫必须先放——
    // rebuild 链路 build_layouts_submenu 要再取 config 锁，std::Mutex
    // 不可重入，持锁调用 = 同线程死锁（卡死整个后端 IPC——本轮事故）
    crate::tray::rebuild_tray_menu(&app, &lang);
    Ok(preset)
}

/// 应用布局方案：卸载不在方案中的已加载皮肤；方案内皮肤写回几何后
/// 未加载的按配置建窗、已加载的原地更新位置与尺寸（按有效 zoom 折算），
/// 最后按快照显隐（hide/show）。返回 LayoutApplyOutcome（应用数 + 方案里
/// 但磁盘已不存在的皮肤 id）。
#[tauri::command]
pub async fn apply_layout(
    window: tauri::WebviewWindow,
    app: AppHandle,
    layout_id: String,
) -> Result<LayoutApplyOutcome, String> {
    require_manager(&window)?;
    apply_layout_impl(&app, &layout_id).await
}

/// apply_layout 的进程内实现（托盘「布局方案」子菜单无管理器窗口，
/// 与命令同一实现）
pub(crate) async fn apply_layout_impl(
    app: &AppHandle,
    layout_id: &str,
) -> Result<LayoutApplyOutcome, String> {
    let layout = {
        let state = app.state::<AppState>();
        let lang = state.lang();
        let found = {
            let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
            cfg.layouts.iter().find(|l| l.id == layout_id).cloned()
        };
        found.ok_or_else(|| trf(&lang, Key::LayoutNotFound, &[layout_id]))?
    };
    apply_layout_preset(app, &layout).await
}

/// 按**一份布局快照**应用（命令与托盘用 config 里查到的那份；CLI 撤销用的是
/// 改动前现场捕获的那份，它不在 cfg.layouts 里）。语义与 apply_layout 一致。
pub(crate) async fn apply_layout_preset(
    app: &AppHandle,
    layout: &LayoutPreset,
) -> Result<LayoutApplyOutcome, String> {
    // 批量 load/unload：与皮肤侧/管理器其他生命周期操作同锁串行
    //（并发只在锁内这一批之间——见 run_skins_concurrent 头注）
    let state = app.state::<AppState>();
    let _guards = lifecycle_guards(&state).await;

    // 第一阶段：并发卸载不在方案中的已加载皮肤（卸载含出场淡出等待，
    // 串行会按每窗 150ms 叠加——并发后全部一起淡出）。
    // 卸载失败不中止整体应用（该皮肤留在桌面，记日志继续）。
    let target: std::collections::HashSet<&str> = layout.skins.keys().map(|s| s.as_str()).collect();
    let to_unload: Vec<String> = state
        .registry
        .loaded_ids()
        .into_iter()
        .filter(|id| !target.contains(id.as_str()))
        .collect();
    for (id, result) in run_skins_concurrent(app.clone(), to_unload, SkinBatchOp::Unload).await {
        if let Err(e) = result {
            log::warn!("apply_layout: failed to unload '{}': {}", id, e);
        }
    }

    // 第二阶段：写回几何（布局定义即 config 几何），并分出「待加载」与
    // 「原地更新」两批
    let disk_skins = loader::scan_skins_directory(&state.skins_dir);
    let mut applied = 0u32;
    let mut skipped: Vec<String> = Vec::new();
    let mut to_load: Vec<String> = Vec::new();
    let mut to_update: Vec<(&str, &crate::skin::types::LayoutSkin, f64)> = Vec::new();
    for (id, snap) in &layout.skins {
        let Some(disk) = disk_skins.iter().find(|s| &s.id == id) else {
            skipped.push(id.clone());
            continue;
        };
        let zoom = {
            let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
            let entry = runtime_entry_or_manifest(&state, &mut cfg, id);
            entry.x = snap.x;
            entry.y = snap.y;
            entry.width = snap.width;
            entry.height = snap.height;
            clamp_zoom(entry.zoom.unwrap_or(disk.manifest.window.zoom))
        };
        if state.registry.is_loaded(id) {
            to_update.push((id, snap, zoom));
        } else {
            to_load.push(id.clone());
        }
    }

    // 第三阶段：未加载的并发建窗（近似同批亮相）；已加载的原地更新
    // 位置与尺寸（尺寸按有效 zoom 折算实际值——set_size_impl 的入参是
    // 「当前实际尺寸」，会反算回基础尺寸）。单皮肤失败不中止其余皮肤
    // （先记首个错误，全部落定后一并返回）。
    let mut first_err: Option<String> = None;
    let load_results = run_skins_concurrent(app.clone(), to_load, SkinBatchOp::Load).await;
    for (id, snap, zoom) in to_update {
        let r = set_skin_position_impl(app, id, snap.x.unwrap_or(100), snap.y.unwrap_or(100))
            .and_then(|_| {
                set_skin_size_impl(
                    app,
                    id,
                    ((snap.width as f64) * zoom).round() as u32,
                    ((snap.height as f64) * zoom).round() as u32,
                )
            });
        if let Err(e) = r {
            log::warn!("apply_layout: failed to update '{}': {}", id, e);
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }
    for (id, result) in load_results {
        if let Err(e) = result {
            log::warn!("apply_layout: failed to load '{}': {}", id, e);
            if first_err.is_none() {
                first_err = Some(e);
            }
        }
    }

    // 第四阶段：显隐按快照（淡入淡出；load 默认 show + 桥烘焙淡入，
    // 已存在的隐藏窗按快照恢复）
    for (id, snap) in &layout.skins {
        if skipped.contains(id) {
            continue;
        }
        if let Some(win) = state.registry.get(id) {
            let visible = win.is_visible().unwrap_or(true);
            if snap.visible && !visible {
                factory::show_skin_window_fade(app, id);
            }
            if !snap.visible && visible {
                factory::hide_skin_window_fade(app, id);
            }
        }
        applied += 1;
    }

    {
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        config::save_config(&state.config_dir, &cfg)
            .map_err(|e| trf(&state.lang(), Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    // 托盘勾选/子菜单与管理器徽标按真实窗口状态刷新（显隐变化的统一漏斗）
    crate::hotkey::sync_tray_toggle_item(app);
    if let Some(e) = first_err {
        return Err(e);
    }
    Ok(LayoutApplyOutcome { applied, skipped })
}

/// 布局方案整体写（面板的重命名/删除/排序统一入口——与 set_skin_groups
/// 同款「前端持有完整状态、操作后整体回写」哲学）。白名单归一：
/// 名称 trim 后 1–64 字符、id 去重（保首个）、总数 ≤64。
#[tauri::command]
pub fn set_layouts(
    window: tauri::WebviewWindow,
    app: AppHandle,
    layouts: Vec<LayoutPreset>,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let mut clean: Vec<LayoutPreset> = Vec::new();
    for mut l in layouts {
        l.name = l.name.trim().to_string();
        if l.id.is_empty() || l.id.len() > 64 || l.name.is_empty() || l.name.chars().count() > 64 {
            continue;
        }
        if clean.iter().any(|x| x.id == l.id) {
            continue;
        }
        clean.push(l);
        if clean.len() >= 64 {
            break;
        }
    }
    {
        let mut config = state.config.lock().unwrap_or_else(|e| e.into_inner());
        config.layouts = clean;
        config::save_config(&state.config_dir, &config)
            .map_err(|e| trf(&lang, Key::ConfigSaveFailed, &[&e.to_string()]))?;
    }
    // 同 capture_layout：守卫先放再重建托盘菜单（std::Mutex 不可重入）
    crate::tray::rebuild_tray_menu(&app, &lang);
    Ok(())
}

/// apply_layout 的返回：applied = 成功应用的皮肤数；skipped = 方案里但
/// 磁盘已不存在的皮肤 id（前端提示「这些皮肤已被删除」）
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct LayoutApplyOutcome {
    pub applied: u32,
    pub skipped: Vec<String>,
}

/// 毫秒时间戳（布局 id 生成用；与 Date.now() 同语义，避免引入 chrono）
fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Startup hotkey-registration failure, if any (the configured combo).
/// Consumed once by the frontend on init, like take_pending_package_install.
#[tauri::command]
pub fn take_hotkey_error(window: tauri::WebviewWindow, app: AppHandle) -> Option<String> {
    require_manager(&window).ok()?;
    app.state::<AppState>()
        .hotkey_error
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

// ─── Utility ───

#[tauri::command]
pub fn open_skins_folder(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    // Ensure directory exists
    let _ = std::fs::create_dir_all(&state.skins_dir);
    let path = state.skins_dir.to_string_lossy().to_string();
    open_path(&path, &lang)
}

#[tauri::command]
pub fn open_skin_folder(
    window: tauri::WebviewWindow,
    app: AppHandle,
    skin_id: String,
) -> Result<(), String> {
    require_manager(&window)?;
    let state = app.state::<AppState>();
    let lang = state.lang();
    let skin_path = find_skin_dir(&state, &skin_id)
        .ok_or_else(|| trf(&lang, Key::SkinFolderNotFound, &[skin_id.as_str()]))?;
    open_path(&skin_path.to_string_lossy(), &lang)
}

/// "Open in file manager" via explorer (std::process::Command).
fn open_path(path: &str, lang: &str) -> Result<(), String> {
    std::process::Command::new("explorer")
        .arg(path)
        .spawn()
        .map_err(|e| trf(lang, Key::OpenFailed, &[&e.to_string()]))?;
    Ok(())
}

// ─── System Fonts ───

/// Enumerate installed font families (Windows: GDI EnumFontFamiliesExW).
/// Feeds the "font" custom-setting control in the manager.
#[tauri::command]
pub fn list_system_fonts(window: tauri::WebviewWindow) -> Result<Vec<String>, String> {
    require_manager(&window)?;
    Ok(enum_system_fonts())
}

// ─── GPU Adapters ───

/// Enumerate GPU adapters for the manager's `gpu_adapter` setting control
///（下拉项展示型号名，值存 LUID）。名称可重复、枚举顺序会变，LUID 才是
/// 稳定标识——皮肤侧按 LUID 精确匹配，失配回退首项。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct GpuAdapterItem {
    pub name: String,
    pub luid: String,
    pub gpu_type: String,
    pub usage: f32,
}

#[tauri::command]
pub fn list_gpu_adapters(window: tauri::WebviewWindow) -> Result<Vec<GpuAdapterItem>, String> {
    require_manager(&window)?;
    Ok(crate::skin_api::gpu::collect()
        .into_iter()
        .map(|g| GpuAdapterItem {
            name: g.name,
            luid: g.luid,
            gpu_type: g.gpu_type,
            usage: g.usage,
        })
        .collect())
}

// ─── Printers ───

/// 本机打印机清单，供管理器的 `printer` 设置控件生成下拉项。
///
/// 与 `gpu_adapter` 的差别是刻意的：GPU 存 LUID（名称可重复、驱动更新会变），
/// 打印机**直接存名字**——打印机名本身就是用户看得懂、且 `skin_print` 的
/// `printer` 入参直接吃的标识，没有第二个稳定 id 可存。删机/改名后皮肤手里
/// 的旧名字传给 `skin_print` 会回报 `printer_unavailable`（不会静默换机），
/// 配置页则把当前值原样保留成一项，防显示跳变。
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(export, export_to = "../../src/js/types/gen/"))]
#[derive(serde::Serialize)]
pub struct PrinterItem {
    pub name: String,
    pub driver: String,
    pub port: String,
    pub is_default: bool,
    pub offline: bool,
}

#[tauri::command]
pub fn list_printers(window: tauri::WebviewWindow) -> Result<Vec<PrinterItem>, String> {
    require_manager(&window)?;
    Ok(enum_printers())
}

/// winspool 的两趟调用：第一趟只为探所需字节数（返回 FALSE + 需要的字节数是
/// 预期路径），第二趟真取。任何失败都归空清单——配置页宁可少几项，也不能因为
/// 枚举失败而打不开。默认机名另走 `GetDefaultPrinterW`，同样是两趟。
#[cfg(target_os = "windows")]
fn enum_printers() -> Vec<PrinterItem> {
    use std::mem;
    use windows::Win32::Graphics::Printing::{
        EnumPrintersW, GetDefaultPrinterW, PRINTER_ATTRIBUTE_DEFAULT,
        PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_ENUM_CONNECTIONS, PRINTER_ENUM_LOCAL,
        PRINTER_INFO_2W,
    };

    /// 读到 NUL 为止（上限兜底，防坏驱动给出不终止的缓冲区）
    unsafe fn wide(p: *const u16) -> String {
        if p.is_null() {
            return String::new();
        }
        let mut n = 0usize;
        while n < 4096 && *p.add(n) != 0 {
            n += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
    }

    let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
    let mut needed: u32 = 0;
    let mut returned: u32 = 0;

    // 第一趟：空缓冲探尺寸
    unsafe {
        let _ = EnumPrintersW(
            flags,
            windows::core::PCWSTR(std::ptr::null()),
            2,
            None,
            &mut needed,
            &mut returned,
        );
    }
    if needed == 0 {
        return Vec::new();
    }

    let mut buf = vec![0u8; needed as usize];
    let ok = unsafe {
        EnumPrintersW(
            flags,
            windows::core::PCWSTR(std::ptr::null()),
            2,
            Some(&mut buf),
            &mut needed,
            &mut returned,
        )
    };
    if ok.is_err() || returned == 0 {
        return Vec::new();
    }

    // 默认机名（同样两趟；取不到就都不标默认，下拉仍可用）
    let mut def_len: u32 = 0;
    // 第一趟必返 FALSE（缓冲区不够），只取 def_len
    let _ = unsafe { GetDefaultPrinterW(None, &mut def_len) };
    let mut default_name = String::new();
    if def_len > 1 {
        let mut w = vec![0u16; def_len as usize];
        let got =
            unsafe { GetDefaultPrinterW(Some(windows::core::PWSTR(w.as_mut_ptr())), &mut def_len) };
        if got.as_bool() {
            default_name = unsafe { wide(w.as_ptr()) };
        }
    }

    let items = buf.as_ptr() as *const PRINTER_INFO_2W;
    let mut out = Vec::with_capacity(returned as usize);
    for i in 0..returned as usize {
        // 对齐检查：level 2 数组按结构体对齐排布，winspool 保证这一点；
        // 万一驱动返回畸形缓冲，宁可跳过也不越界读
        let p = unsafe { items.add(i) };
        if !(p as usize).is_multiple_of(mem::align_of::<PRINTER_INFO_2W>()) {
            continue;
        }
        let info = unsafe { &*p };
        let name = unsafe { wide(info.pPrinterName.0 as *const u16) };
        if name.is_empty() {
            continue;
        }
        out.push(PrinterItem {
            is_default: name == default_name || (info.Attributes & PRINTER_ATTRIBUTE_DEFAULT) != 0,
            offline: (info.Attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE) != 0,
            name,
            driver: unsafe { wide(info.pDriverName.0 as *const u16) },
            port: unsafe { wide(info.pPortName.0 as *const u16) },
        });
    }
    out
}

#[cfg(target_os = "windows")]
fn enum_system_fonts() -> Vec<String> {
    use windows::Win32::Foundation::LPARAM;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, DEFAULT_CHARSET, DeleteDC, EnumFontFamiliesExW, LOGFONTW, TEXTMETRICW,
    };

    unsafe extern "system" fn collect(
        lf: *const LOGFONTW,
        _tm: *const TEXTMETRICW,
        _font_type: u32,
        lparam: LPARAM,
    ) -> i32 {
        let fonts = &mut *(lparam.0 as *mut Vec<String>);
        let face = &(*lf).lfFaceName;
        let len = face.iter().position(|&c| c == 0).unwrap_or(face.len());
        let name = String::from_utf16_lossy(&face[..len]);
        // Skip "@"-prefixed vertical (rotated) font variants
        if !name.starts_with('@') {
            fonts.push(name);
        }
        1
    }

    let mut fonts: Vec<String> = Vec::new();
    unsafe {
        let hdc = CreateCompatibleDC(None);
        if !hdc.0.is_null() {
            let lf = LOGFONTW {
                lfCharSet: DEFAULT_CHARSET,
                ..Default::default()
            };
            EnumFontFamiliesExW(
                hdc,
                &lf,
                Some(collect),
                LPARAM(&mut fonts as *mut _ as isize),
                0,
            );
            let _ = DeleteDC(hdc);
        }
    }
    fonts.sort();
    fonts.dedup();
    fonts
}

// ─── Log Window ───

/// 日志窗口专属命令的身份校验（与 require_manager 同理：自定义命令对任何
/// 窗口开放，皮肤可经注入桥直达，必须按 label 把关——缓冲里可能有其它
/// 皮肤的消息和内部路径，不能放给皮肤读）。
fn require_log_window(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "log" {
        Ok(())
    } else {
        let lang = window.app_handle().state::<AppState>().lang();
        Err(tr(&lang, Key::LogWindowOnly).to_string())
    }
}

/// 设置页「打开日志窗口」。已开着则提到前台；否则仿管理器窗建一个
/// 无边框小窗。theme/lang 烘焙进 URL query（与皮肤窗烘焙 opacity 同
/// 一模式）——日志窗不是管理器窗，调不动 get_app_config。
/// 必须 async + spawn_blocking：同步命令在主线程的 WebView2 IPC 回调
/// 上下文里执行，就地 build() 新窗口会把主线程卡死在 wry 建窗路径上
/// （整窗无响应，实测复现）；皮肤建窗走同一路径（load_skin_impl）。
#[tauri::command]
pub async fn open_log_window(window: tauri::WebviewWindow, app: AppHandle) -> Result<(), String> {
    require_manager(&window)?;
    let outer_lang = app.state::<AppState>().lang();
    tauri::async_runtime::spawn_blocking(move || open_log_window_impl(&app))
        .await
        .map_err(|e| trf(&outer_lang, Key::TaskFailed, &[&e.to_string()]))?
}

/// open_log_window 的内部实现（进程内调用见 load_skin_impl 注释同款约定）。
pub(crate) fn open_log_window_impl(app: &AppHandle) -> Result<(), String> {
    if let Some(w) = app.get_webview_window("log") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    let (theme, lang) = {
        let state = app.state::<AppState>();
        // current_theme 解析 auto（theme-boot.js 只认 light/dark，日志窗此前
        // 直接下发原始 theme="auto" 使引导失效）；std Mutex 不可重入，故先
        // 取 lang、再单独解析主题（审查 A-12）
        let lang = state
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .language
            .clone();
        (config::current_theme(&state), lang)
    };
    // 首帧底色与管理器同款（审查 A-12）：WebView2 异步初始化 + 页面加载期间
    // 不再露白色底；配色值与 style.css 的 --bg-app 双主题同值
    let (bg_r, bg_g, bg_b) = if theme == "dark" {
        (0x26, 0x2e, 0x39)
    } else {
        (0xf4, 0xf8, 0xfb)
    };
    let win = tauri::WebviewWindowBuilder::new(
        app,
        "log",
        tauri::WebviewUrl::App(format!("log.html?theme={}&lang={}", theme, lang).into()),
    )
    .background_color(tauri::webview::Color(bg_r, bg_g, bg_b, 255))
    // 浏览器参数（全环境统一，纪律见 factory::WEBVIEW_BROWSER_ARGS 头注）
    .additional_browser_args(factory::browser_args())
    .title("Driftlet")
    .inner_size(860.0, 540.0)
    .min_inner_size(560.0, 360.0)
    // 同管理器窗：无边框建窗 + apply_native_frame 补「无标题栏原生窗框」
    .decorations(false)
    .shadow(false)
    .resizable(true)
    .center()
    .build();
    // check-then-build 竞态：双击/连点时两个调用都查不到窗口、都 build，
    // 第二个 label 冲突——build 失败且窗口此刻已存在时降级为唤出
    let win = match win {
        Ok(w) => w,
        Err(e) => {
            if let Some(w) = app.get_webview_window("log") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
                return Ok(());
            }
            return Err(e.to_string());
        }
    };

    #[cfg(target_os = "windows")]
    {
        if let Ok(hwnd) = win.hwnd() {
            // SetWindowSubclass 必须在窗口属主线程调用，本函数跑在
            // spawn_blocking worker 上——转交主线程执行（窗框几帧内补上，
            // 期间是既有的无边框观感，无标题栏闪现风险：tao 对无边框窗
            // 本就归零 NCCALCSIZE）
            let hwnd_val = hwnd.0 as isize;
            if let Err(e) = app.run_on_main_thread(move || {
                if !crate::apply_native_frame(hwnd_val) {
                    log::error!("apply_native_frame: SetWindowSubclass failed for log window");
                }
            }) {
                log::error!("run_on_main_thread failed for log window frame: {}", e);
            }
            // 同管理器窗：任务栏按钮/悬停预览图标（见 apply_window_icon 注释）
            crate::apply_window_icon(hwnd_val);
        }
        // 右键菜单 / F5·Ctrl+R 等浏览器加速键屏蔽（异步初始化重试，同管理器窗）
        factory::spawn_webview_hardening_retry(app, "log");
        // 渲染进程崩溃自愈挂接（同皮肤窗，见 window/recovery.rs 头注）
        crate::window::recovery::reset_recovery_state("log");
        crate::window::recovery::spawn_process_failed_guard(&win);
    }
    Ok(())
}

/// 日志窗口打开时拉全量快照（之后经 "app-log-added" 事件增量，按 seq 去重）。
#[tauri::command]
pub fn get_app_log(window: tauri::WebviewWindow) -> Result<Vec<crate::app_log::LogEntry>, String> {
    require_log_window(&window)?;
    Ok(crate::app_log::window_entries())
}

/// 清空后端环形缓冲（前端按返回的 seq 水位保留更晚的条目——水位及以
/// 下的迟到条目由前端丢弃，见 app_log::clear_with_watermark）。
#[tauri::command]
pub fn clear_app_log(window: tauri::WebviewWindow) -> Result<u64, String> {
    require_log_window(&window)?;
    Ok(crate::app_log::clear_with_watermark())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 打印机枚举探针：`EnumPrintersW` 的缓冲/对齐/默认机判定只能在真机上验，
    /// CI runner 没有打印机时只会回空清单。跑法：
    /// `cargo test -- --ignored probe_printers --nocapture`
    /// 删除成功要把该文件夹的待删条目摘干净（含上一次 --defer 留下的名字），
    /// 否则清单里会留着指向不存在目录的条目——1.3.0 他实测后就留着这样一条。
    #[test]
    fn clear_pending_removal_drops_both_spellings() {
        let root = std::path::Path::new(&std::env::temp_dir()).join(format!(
            "driftlet-pend-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        write_pending_removals(
            &root,
            &[
                "keep-me".to_string(),
                "gone".to_string(),
                ".removed-gone".to_string(),
            ],
        )
        .unwrap();
        clear_pending_removal(&root, "gone");
        assert_eq!(read_pending_removals(&root), vec!["keep-me".to_string()]);
        // 不存在的名字不清、不写盘也不报错
        clear_pending_removal(&root, "nobody");
        assert_eq!(read_pending_removals(&root), vec!["keep-me".to_string()]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 延迟移除：目录改不动时**摘掉清单文件**让皮肤从扫描里消失，并把文件夹名
    /// 登记进 sidecar；启动补删删得掉就出清单、删不掉留到下轮。
    #[test]
    fn defer_hides_the_skin_and_records_the_folder() {
        let root = std::env::temp_dir().join(format!(
            "driftlet-def-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let skins = root.join("skins");
        let cfg = root.join("config");
        std::fs::create_dir_all(&cfg).unwrap();
        let skin = skins.join("held-skin");
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::write(
            skin.join("skin.json"),
            r#"{"id":"held-skin","name":"H","version":"1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(skin.join("index.html"), "<html></html>").unwrap();

        // 正常路径先确认 defer 不影响 Done
        assert!(matches!(
            remove_skin_folder(&skin, "held-skin", true).unwrap(),
            Removal::Done
        ));

        // 让位失败 + defer：把文件夹里的 skin.json 改名，扫描即跳过
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::write(
            skin.join("skin.json"),
            r#"{"id":"held-skin","name":"H","version":"1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(skin.join("index.html"), "<html></html>").unwrap();
        assert!(
            crate::skin::loader::scan_skins_directory(&skins)
                .iter()
                .any(|s| s.id == "held-skin")
        );
        // 造一个改不动的目录：目录里留一个打开着的文件（Windows 不让改名带打开
        // 句柄的目录），这才是"某个进程把这里当工作目录/开着里面的文件"的等价形态
        let aside = skins.join(".removed-held-skin");
        std::fs::create_dir_all(&aside).unwrap();
        let holder = std::fs::File::create(skin.join("open.bin")).unwrap();
        let res = remove_skin_folder(&skin, "held-skin", true);
        // 无论走成 Deferred 还是 Err，都不允许出现「文件已删、目录还在」
        match res {
            Ok(Removal::Deferred(name)) => {
                assert!(!name.is_empty());
                assert!(skin.join("index.html").exists(), "让位失败却删掉了文件");
                assert!(
                    !skin.join("skin.json").exists(),
                    "清单没摘掉 = 皮肤还在扫描里"
                );
                note_pending_removal(&cfg, &name).unwrap();
                assert_eq!(read_pending_removals(&cfg), vec![name.clone()]);
                // 重复登记不产生第二条
                note_pending_removal(&cfg, &name).unwrap();
                assert_eq!(read_pending_removals(&cfg).len(), 1);
                drop(holder);
                std::fs::remove_dir_all(&aside).unwrap();
                assert_eq!(finish_pending_removals(&cfg, &skins), 1);
                assert!(read_pending_removals(&cfg).is_empty());
            }
            Ok(Removal::Done) => {
                // 打开着的文件句柄挡不住目录改名（实测），所以单测里通常走这条；
                // Deferred 分支由运行期用"目录被当工作目录"的场景验（os error 32）
                drop(holder);
                let _ = std::fs::remove_dir_all(&skin);
            }
            Err(_) => {
                drop(holder);
                assert!(skin.join("index.html").exists(), "改名失败时不该动任何文件");
            }
        }

        // 清单里不认识的形态一律跳过（这是磁盘上的可改文件，不能变成任意删除入口）
        write_pending_removals(&cfg, &["..".into(), "../../evil".into()]).unwrap();
        std::fs::write(root.join("evil"), "x").unwrap();
        finish_pending_removals(&cfg, &skins);
        assert!(root.join("evil").exists(), "越界条目不该被当成删除目标");
        assert!(read_pending_removals(&cfg).is_empty(), "非法条目该被丢掉");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 移除的顺序闸：**让位失败必须发生在任何注册项清理之前**。否则又回到
    /// 「文件删了一半、config 已摘除」的中间态（1.3.0 实测症状）。
    /// `send-event` 注入的脚本必须是**固定形状**：只有一句 dispatchEvent，
    /// 名字与 detail 都成字面量——这是它与「任意 eval」的全部区别。
    #[test]
    fn skin_event_script_is_a_fixed_dispatch_shape() {
        let detail = serde_json::to_string(&serde_json::json!({"a": "b<c};alert(1)//"})).unwrap();
        let script = skin_event_script("x-cli-refresh", &detail);
        assert!(
            script.starts_with("(function(){var n=\"x-cli-refresh\",d="),
            "{}",
            script
        );
        assert!(
            script.ends_with(";document.dispatchEvent(new CustomEvent(n,{detail:d}));})();"),
            "{}",
            script
        );
        // 载荷里的危险片段全被关在字符串字面量里：可执行语句数没变
        assert_eq!(script.matches("dispatchEvent").count(), 1);
        assert!(!script.contains("alert(1);"), "载荷逃出了字符串: {script}");
        assert!(script.contains("alert(1)"), "载荷本身该原样保留");
        // 名字里的引号转义掉，不会提前收尾
        let sneaky = skin_event_script("a\";evil();", &serde_json::to_string(&1).unwrap());
        assert_eq!(sneaky.matches("evil").count(), 1, "{sneaky}");
        assert!(sneaky.contains("\\"), "引号没转义: {sneaky}");
    }

    #[test]
    fn remove_moves_folder_aside_before_touching_config() {
        let src = include_str!("commands.rs");
        let body = src
            .split("pub(crate) async fn remove_skin_impl")
            .nth(1)
            .expect("remove_skin_impl 应存在")
            .split(
                "
}
",
            )
            .next()
            .unwrap_or_default();
        let aside = body.find("remove_skin_folder(").expect("移除应先改名让位");
        let cfg = body
            .find("loaded_skins.retain(")
            .expect("注册项清理应在其后");
        assert!(
            aside < cfg,
            "顺序倒了：让位失败时会留下「半删目录 + 已摘注册项」"
        );
    }

    /// `remove_skin_folder` 的原子性：**改名让位失败时一个文件都不许动**。
    /// Windows 的 remove_dir_all 是「先删文件、最后 rmdir」，目录被占用（实测是
    /// 某个 shell 的当前目录在里面）时会留下文件已没、目录还在的半删空壳。
    #[test]
    fn remove_skin_folder_never_leaves_a_half_deleted_tree() {
        let root = std::env::temp_dir().join(format!(
            "driftlet-rm-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let skins = root.join("skins");
        let skin = skins.join("gone-skin");
        std::fs::create_dir_all(skin.join("sub")).unwrap();
        std::fs::write(skin.join("index.html"), "<html></html>").unwrap();
        std::fs::write(skin.join("sub/keep.txt"), "x").unwrap();

        // ① 正常路径：目录消失，且不留 .removed- 残骸
        remove_skin_folder(&skin, "gone-skin", false).unwrap();
        assert!(!skin.exists(), "让位后原目录应消失");
        assert!(
            !skins.join(".removed-gone-skin").exists(),
            "物理删应收尾，不留待删副本"
        );

        // ② 上一次移除留下的待删副本（.removed- 非空目录）先清掉，本次照样成功
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::write(skin.join("index.html"), "<html></html>").unwrap();
        let stale = skins.join(".removed-gone-skin");
        std::fs::create_dir_all(stale.join("junk")).unwrap();
        std::fs::write(stale.join("junk/left.txt"), "x").unwrap();
        remove_skin_folder(&skin, "gone-skin", false).unwrap();
        assert!(
            !skin.exists() && !stale.exists(),
            "旧残骸不该挡住移除: {:?}",
            stale
        );

        // ③ 改名失败（源目录都不在）= 一点没动，报的是让位失败而不是静默成功
        assert!(remove_skin_folder(&skin, "gone-skin", false).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "hardware probe — run manually with --nocapture"]
    fn probe_printers() {
        let rows = enum_printers();
        println!("=== {} printer(s) ===", rows.len());
        for r in rows {
            println!(
                "  name={:?} default={} offline={} driver={:?} port={:?}",
                r.name, r.is_default, r.offline, r.driver, r.port
            );
        }
    }
    use crate::skin::types::{SkinSettingDef, SkinSettingKind};
    use skin_schema::SkinSettingOption;

    /// 用户协议双语言文件（安装器许可页 LicenseLangString + 关于页
    /// get_user_agreement 的同一对事实源）：防拆错/防 BOM 丢失/防串语言
    #[test]
    fn user_agreement_files_bom_and_language_split() {
        let zh = include_str!("../windows/installer-license-zh.txt");
        let en = include_str!("../windows/installer-license-en.txt");
        assert!(
            zh.starts_with('\u{feff}') && en.starts_with('\u{feff}'),
            "NSIS 许可页要求两份协议文件都是 UTF-8 带 BOM（无 BOM 运行期按 ANSI 解码，中文全乱码）"
        );
        assert!(zh.contains("最终用户协议"), "中文协议缺标题");
        assert!(en.contains("END USER AGREEMENT"), "英文协议缺标题");
        assert!(
            !zh.contains("END USER AGREEMENT"),
            "中文版应为纯中文，不得混入英文条款正文"
        );
        assert!(
            !en.contains("最终用户协议"),
            "英文版应为纯英文，不得混入中文条款正文"
        );
        // 双版章节数一致（中文 一~十 / 英文 1.~10.），防单边漏改
        let zh_sections = zh.matches("\n\n一、").count()
            + zh.matches("\n\n二、").count()
            + zh.matches("\n\n三、").count()
            + zh.matches("\n\n四、").count()
            + zh.matches("\n\n五、").count()
            + zh.matches("\n\n六、").count()
            + zh.matches("\n\n七、").count()
            + zh.matches("\n\n八、").count()
            + zh.matches("\n\n九、").count()
            + zh.matches("\n\n十、").count();
        let en_sections = en.matches("\n\n1. ").count()
            + en.matches("\n\n2. ").count()
            + en.matches("\n\n3. ").count()
            + en.matches("\n\n4. ").count()
            + en.matches("\n\n5. ").count()
            + en.matches("\n\n6. ").count()
            + en.matches("\n\n7. ").count()
            + en.matches("\n\n8. ").count()
            + en.matches("\n\n9. ").count()
            + en.matches("\n\n10. ").count();
        assert_eq!(zh_sections, en_sections, "中英协议章节数不一致（单边漏改）");
        assert_eq!(
            zh_sections, 10,
            "协议应为十条（增删章节时同步双版并更新本断言）"
        );
    }

    /// Tests exercise validation logic, not wording — always use zh-CN.
    fn validate_custom_setting_zh(
        def: &SkinSettingDef,
        value: &serde_json::Value,
    ) -> Result<serde_json::Value, String> {
        validate_custom_setting(def, value, "zh-CN")
    }

    fn def(kind: SkinSettingKind) -> SkinSettingDef {
        SkinSettingDef {
            key: "k".into(),
            kind,
            label_zh: None,
            label_en: None,
            description_zh: None,
            description_en: None,
            group_zh: None,
            group_en: None,
            default: None,
            min: None,
            max: None,
            step: None,
            options: vec![],
            filters: vec![],
        }
    }

    fn with_options(kind: SkinSettingKind, values: &[&str]) -> SkinSettingDef {
        SkinSettingDef {
            options: values
                .iter()
                .map(|v| SkinSettingOption {
                    value: v.to_string(),
                    label_zh: None,
                    label_en: None,
                })
                .collect(),
            ..def(kind)
        }
    }

    #[test]
    fn validates_time() {
        let d = def(SkinSettingKind::Time);
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("07:30")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("23:59")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("07:30:05")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("23:59:59")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("25:00")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("7:30")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("12:60")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("12:00:60")).is_err());
    }

    #[test]
    fn validates_weekdays() {
        let d = def(SkinSettingKind::Weekdays);
        // 去重并按周一至周日归一化顺序
        let v = validate_custom_setting_zh(&d, &serde_json::json!(["sun", "mon", "sun"])).unwrap();
        assert_eq!(v, serde_json::json!(["mon", "sun"]));
        assert!(validate_custom_setting_zh(&d, &serde_json::json!([])).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(["funday"])).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("mon")).is_err());
    }

    #[test]
    fn validates_datetasklist() {
        let d = def(SkinSettingKind::DateTaskList);
        let ok = serde_json::json!([
            {"time": "2026-07-20 12:00:01", "text": "写周报"},
            {"time": "", "text": "未定时任务"}
        ]);
        assert!(validate_custom_setting_zh(&d, &ok).is_ok());
        // 秒为 00 时 datetime-local 会省略秒段 —— 归一化为 HH:MM:SS
        let short = serde_json::json!([{"time": "2026-07-22 09:00", "text": "晨会"}]);
        let v = validate_custom_setting_zh(&d, &short).unwrap();
        assert_eq!(v[0]["time"], "2026-07-22 09:00:00");
        let bad_time = serde_json::json!([{"time": "2026-07-20", "text": "x"}]);
        assert!(validate_custom_setting_zh(&d, &bad_time).is_err());
        let missing_text = serde_json::json!([{"time": "2026-07-20 12:00:01"}]);
        assert!(validate_custom_setting_zh(&d, &missing_text).is_err());
        let not_obj = serde_json::json!(["x"]);
        assert!(validate_custom_setting_zh(&d, &not_obj).is_err());
        // 超长文本截断
        let long = "x".repeat(300);
        let v = validate_custom_setting_zh(&d, &serde_json::json!([{"time": "", "text": long}]))
            .unwrap();
        assert_eq!(v[0]["text"].as_str().unwrap().chars().count(), 200);
    }

    #[test]
    fn clamps_zoom() {
        assert_eq!(clamp_zoom(1.0), 1.0);
        assert_eq!(clamp_zoom(0.9), 0.9);
        assert_eq!(clamp_zoom(0.1), skin_schema::MIN_ZOOM);
        assert_eq!(clamp_zoom(5.0), skin_schema::MAX_ZOOM);
        assert_eq!(clamp_zoom(f64::NAN), 1.0);
        assert_eq!(clamp_zoom(f64::INFINITY), 1.0);
    }

    #[test]
    fn validates_todolist() {
        let d = def(SkinSettingKind::TodoList);
        let ok = serde_json::json!([
            {"text": "写周报", "done": true},
            {"text": "给绿植浇水", "done": false}
        ]);
        assert_eq!(validate_custom_setting_zh(&d, &ok).unwrap(), ok);
        // done 缺省补 false
        let v = validate_custom_setting_zh(&d, &serde_json::json!([{"text": "x"}])).unwrap();
        assert_eq!(v, serde_json::json!([{"text": "x", "done": false}]));
        // 非数组 / 非 object / 缺 text 均报错
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("x")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(["x"])).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!([{"done": true}])).is_err());
        // 超长文本截断
        let long = "x".repeat(300);
        let v = validate_custom_setting_zh(&d, &serde_json::json!([{"text": long, "done": false}]))
            .unwrap();
        assert_eq!(v[0]["text"].as_str().unwrap().chars().count(), 200);
    }

    #[test]
    fn validates_datetime() {
        let d = def(SkinSettingKind::DateTime);
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!("2026-07-20 12:00")).unwrap(),
            serde_json::json!("2026-07-20 12:00:00")
        );
        // 空串 = 未设
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!("")).unwrap(),
            serde_json::json!("")
        );
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-07-20")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-13-01 00:00")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(42)).is_err());
    }

    #[test]
    fn validates_password() {
        let d = def(SkinSettingKind::Password);
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!("s3cret")).unwrap(),
            serde_json::json!("s3cret")
        );
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(42)).is_err());
        // 与 text 同款 256 字符截断
        let long = "x".repeat(300);
        let v = validate_custom_setting_zh(&d, &serde_json::json!(long)).unwrap();
        assert_eq!(v.as_str().unwrap().chars().count(), 256);
    }

    #[test]
    fn validates_font() {
        let d = def(SkinSettingKind::Font);
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("Microsoft YaHei UI")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(42)).is_err());
    }

    #[test]
    fn validates_date() {
        let d = def(SkinSettingKind::Date);
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-02-29")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-13-01")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-01-32")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("2026-1-01")).is_err());
    }

    #[test]
    fn validates_timerange() {
        let d = def(SkinSettingKind::TimeRange);
        let ok = serde_json::json!({"start": "2026-07-20 12:00:01", "end": "2026-08-20 00:00:01"});
        assert!(validate_custom_setting_zh(&d, &ok).is_ok());
        // 秒为 00 时 datetime-local 会省略秒段 —— 归一化为 HH:MM:SS
        let short = serde_json::json!({"start": "2026-07-20 12:00", "end": "2026-08-20 00:00"});
        let v = validate_custom_setting_zh(&d, &short).unwrap();
        assert_eq!(v["start"], "2026-07-20 12:00:00");
        assert_eq!(v["end"], "2026-08-20 00:00:00");
        // empty = unset, allowed
        let unset = serde_json::json!({"start": "", "end": ""});
        assert!(validate_custom_setting_zh(&d, &unset).is_ok());
        let bad = serde_json::json!({"start": "2026-07-20", "end": "2026-08-20 00:00:01"});
        assert!(validate_custom_setting_zh(&d, &bad).is_err());
        let bad_sec = serde_json::json!({"start": "2026-07-20 12:00:60", "end": ""});
        assert!(validate_custom_setting_zh(&d, &bad_sec).is_err());
        let missing = serde_json::json!({"start": "2026-07-20 12:00:01"});
        assert!(validate_custom_setting_zh(&d, &missing).is_err());
    }

    #[test]
    fn validates_multiselect() {
        let d = with_options(SkinSettingKind::MultiSelect, &["a", "b"]);
        // duplicates removed, order kept
        let v = validate_custom_setting_zh(&d, &serde_json::json!(["a", "b", "a"])).unwrap();
        assert_eq!(v, serde_json::json!(["a", "b"]));
        assert!(validate_custom_setting_zh(&d, &serde_json::json!([])).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!(["c"])).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("a")).is_err());
    }

    #[test]
    fn validates_radio() {
        let d = with_options(SkinSettingKind::Radio, &["day", "night"]);
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("day")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("dusk")).is_err());
    }

    /// 窗口属性写路径的广播完备性（面板显示脱节事故的结构性防线）：
    /// 每个 set_skin_*_impl 的函数体必须出现 emit_window_config_changed——
    /// 漏发 = 右键菜单/皮肤自控改了窗口属性而打开中的管理器面板不知情。
    /// 与 policy.rs 闸门完备性测试同思路（源码段扫描）：marker 写成拼装串，
    /// 避免本测试自身的字符串字面量被误扫。
    /// 注：`pub(crate) fn set_skin_*` 这个前缀**只留给窗口属性写路径**——
    /// 皮肤设置的写路径叫 write_/clear_skin_custom_setting，否则会被这里当成
    /// 窗口属性 setter 要求广播（1.3.0 加 CLI set-setting 时踩过）。
    #[test]
    fn window_config_setters_all_broadcast() {
        let src = include_str!("commands.rs");
        // marker 带行首换行：真函数定义必在行首，本测试自身的字符串字面量
        // （转义写法，源码里是反斜杠+n 两个字符）不会被误扫
        let marker = "\npub(crate) fn set_skin_";
        let needle = concat!("emit_window_config", "_changed");
        let mut names = Vec::new();
        let mut rest = src;
        while let Some(i) = rest.find(marker) {
            let after = &rest[i + marker.len()..];
            let name = after.split('(').next().unwrap_or("").trim();
            if name.is_empty() {
                panic!("setter scan: empty name after marker");
            }
            // 函数体段：到最近的下一个顶层项边界（同 policy.rs fn_segment；
            // 行注释剥离后再断言——注释里抄一行广播文本不得骗过核对）
            let end = [
                "\nfn ", "\npub", "\nstatic", "\nconst", "\nstruct", "\nimpl", "\nmod", "\n///",
                "\n//", "\n#[",
            ]
            .iter()
            .filter_map(|m| after[1..].find(m).map(|j| j + 1))
            .min()
            .unwrap_or(after.len());
            let body = after[..end]
                .lines()
                .map(|l| l.split("//").next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n");
            names.push(name.to_string());
            assert!(
                body.contains(needle),
                "set_skin_{} 未经 emit_window_config_changed 广播——窗口属性变更会绕开管理器实时同步",
                name
            );
            rest = &after[1..];
        }
        // 钉住当前集合规模：新增窗口属性写路径必须广播并更新此处计数
        assert_eq!(
            names.len(),
            10,
            "set_skin_*_impl 集合变化（{:?}）——新写路径必须广播并更新此计数",
            names
        );
    }

    #[test]
    fn validates_palette_with_alpha() {
        let d = def(SkinSettingKind::Palette);
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#ff3333")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#ff3333cc")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#FF3333FF")).is_ok());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#ff333")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#ff3333c")).is_err());
        assert!(validate_custom_setting_zh(&d, &serde_json::json!("#gg3333ff")).is_err());
    }

    /// 数值设置校验后落盘：整数值不留 `.0`（`45.0` 会让人怀疑没写进去，1.3.0
    /// 实测），带小数的值原样保留。
    #[test]
    fn slider_clamps_to_bounds() {
        let mut d = def(SkinSettingKind::Slider);
        d.min = Some(0.0);
        d.max = Some(100.0);
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!(150)).unwrap(),
            serde_json::json!(100)
        );
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!(-5)).unwrap(),
            serde_json::json!(0)
        );
        assert_eq!(
            validate_custom_setting_zh(&d, &serde_json::json!(60)).unwrap(),
            serde_json::json!(60)
        );
        let mut e = def(SkinSettingKind::Slider);
        e.min = Some(0.0);
        e.max = Some(1.0);
        assert_eq!(
            validate_custom_setting_zh(&e, &serde_json::json!(0.5)).unwrap(),
            serde_json::json!(0.5)
        );
    }

    #[test]
    fn tasklist_truncates_silently() {
        let d = def(SkinSettingKind::TaskList);
        // 501 items → capped at 500
        let many: Vec<String> = (0..501).map(|i| i.to_string()).collect();
        let v = validate_custom_setting_zh(&d, &serde_json::json!(many)).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 500);
        // overlong item → 200 chars
        let long = "x".repeat(300);
        let v = validate_custom_setting_zh(&d, &serde_json::json!([long])).unwrap();
        assert_eq!(v[0].as_str().unwrap().chars().count(), 200);
        // non-string item → error
        assert!(validate_custom_setting_zh(&d, &serde_json::json!([1])).is_err());
    }

    /// 从源同步副本的三段式重放：内容换源、身份与设置值保留、origin 刷新、
    /// 让位备份清零
    #[test]
    fn replay_source_into_copy_replays_and_preserves() {
        let root = std::env::temp_dir().join(format!(
            "driftlet-replay-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let skins_dir = root.join("skins");
        let copy_dir = skins_dir.join("flip-clock-copy");
        let source_dir = skins_dir.join("flip-clock");
        std::fs::create_dir_all(&copy_dir).unwrap();
        std::fs::create_dir_all(&source_dir).unwrap();

        // 副本：自定义名 + 设置值 + 旧 origin 标记
        std::fs::write(
            copy_dir.join("skin.json"),
            r#"{"id":"flip-clock-copy","name":"我的时钟","name_en":"My Clock","version":"1.0.0","x-driftlet-origin":"flip-clock@1.0.0"}"#,
        )
        .unwrap();
        std::fs::write(copy_dir.join("index.html"), "<html>copy-old</html>").unwrap();
        std::fs::write(copy_dir.join("settings.json"), r#"{"city":"tokyo"}"#).unwrap();
        // 源：新版内容 + 新文件 + 新版本号
        std::fs::write(
            source_dir.join("skin.json"),
            r#"{"id":"flip-clock","name":"翻页时钟","version":"2.0.0"}"#,
        )
        .unwrap();
        std::fs::write(source_dir.join("index.html"), "<html>source-new</html>").unwrap();
        std::fs::write(source_dir.join("new.js"), "// new").unwrap();

        let mk_skin = |dir: &std::path::Path, id: &str| {
            let manifest = loader::load_skin_manifest(dir).unwrap();
            crate::skin::types::Skin {
                id: id.to_string(),
                origin: if id == "flip-clock-copy" {
                    Some("flip-clock@1.0.0".to_string())
                } else {
                    None
                },
                manifest,
                directory: dir.to_path_buf(),
            }
        };
        let copy = mk_skin(&copy_dir, "flip-clock-copy");
        let source = mk_skin(&source_dir, "flip-clock");

        replay_source_into_copy(&copy, &source).unwrap();

        // 内容换源：新文件进来、旧内容被替换
        assert_eq!(
            std::fs::read_to_string(copy_dir.join("index.html")).unwrap(),
            "<html>source-new</html>"
        );
        assert!(copy_dir.join("new.js").is_file());
        // 设置值保留
        let settings = crate::skin::settings::load_skin_settings(&copy_dir);
        assert_eq!(settings["city"], "tokyo");
        // 身份保留 + origin 刷新（副本 fixture 用的是旧字段名 name——断言
        // 改写后迁入 name_zh 且旧键被摘除，migration 勿回归）
        let text = std::fs::read_to_string(copy_dir.join("skin.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["id"], "flip-clock-copy");
        assert_eq!(json["name_zh"], "我的时钟");
        assert!(
            json.get("name").is_none(),
            "旧键 name 必须被摘除（duplicate field 拒载防护）"
        );
        assert_eq!(json["name_en"], "My Clock");
        assert_eq!(json["version"], "2.0.0");
        assert_eq!(json["x-driftlet-origin"], "flip-clock@2.0.0");
        // 让位备份清零（点开头目录）
        assert!(!skins_dir.join(".flip-clock-copy.old").exists());

        let _ = std::fs::remove_dir_all(&root);
    }
}
