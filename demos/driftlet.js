/**
 * driftlet.js — Driftlet 皮肤桥的可选封装（copy 进你的皮肤文件夹即可用）
 *
 * 用法：
 *   <script src="driftlet.js"></script>   <!-- 在你的主脚本之前引入 -->
 *   const [cpu] = await Driftlet.getCpuInfo();
 *
 * - 只是把 window.driftlet.invoke('命令', 参数) 包成命名函数，无任何魔法；
 *   命令契约（参数形状、返回结构、权限声明）以《皮肤开发指南》§5 为准。
 * - 桥不存在时（纯浏览器打开页面调试，指南 §7.2）所有命令 reject 一个
 *   明确的 Error —— 用 .catch 或 try/catch 兜住即可正常离线渲染。
 * - 配套 driftlet.d.ts：同目录引入即可获得编辑器自动补全与类型检查。
 */
'use strict';

window.Driftlet = (() => {
  const bridge = () => window.driftlet || window.__DESK_PP__;

  function call(cmd, args) {
    const b = bridge();
    if (!b || typeof b.invoke !== 'function') {
      return Promise.reject(new Error('Driftlet bridge is not available (not running inside the host)'));
    }
    return b.invoke(cmd, args || {});
  }

  return {
    /** 当前生效的设置值（key → value；password 类型的键恒为空串，用 getSetting 读） */
    get settings() { return bridge()?.settings || {}; },
    /** 管理器界面语言（"zh-CN" / "en"） */
    get language() { return bridge()?.language || 'zh-CN'; },
    /** 管理器当前主题（"light" / "dark"；auto 已由后端折算成具体值） */
    get theme() { return bridge()?.theme || 'light'; },
    /** 宿主版本号（如 "1.0.5"）：能力探测用，按数字段比较 */
    get hostVersion() { return bridge()?.hostVersion || ''; },

    // ── 系统信息（只读，sys_info 低危）。速率类读数首次调用返回 0（基线），建议每秒轮询 ──
    getCpuInfo: () => call('get_cpu_info'),
    getGpuInfo: () => call('get_gpu_info'),
    getMemoryInfo: () => call('get_memory_info'),
    getDisksInfo: () => call('get_disks_info'),
    getDiskSpace: (path) => call('get_disk_space', { path }),
    getNetworkInfo: () => call('get_network_info'),
    getOsInfo: () => call('get_os_info'),
    getProcesses: (sort, limit) => call('get_processes', { sort, limit }),
    getBatteryInfo: () => call('get_battery_info'),
    getIdleTime: () => call('get_idle_time'),
    getForegroundWindowInfo: () => call('get_foreground_window_info'),
    getMonitors: () => call('get_monitors'),
    getSystemTheme: () => call('get_system_theme'),   // Windows 系统级 "light"/"dark"（AppsUseLightTheme）

    // ── 音频与播放状态读取（media 低危，读取与控制同权；麦克风归 mic）──
    getVolume: () => call('get_volume'),
    getMediaInfo: () => call('get_media_info'),       // 无播放会话时 resolve null
    getAudioSpectrum: (bands) => call('get_audio_spectrum', { bands }),

    // ── 皮肤目录文件（免权限；沙箱限自身目录，binary: true 时 base64 收发）──
    readFile: (path, binary) => call('skin_read_file', { path, binary }),
    writeFile: (path, data, binary) => call('skin_write_file', { path, data, binary }),
    listDir: (path) => call('skin_list_dir', { path }),
    deleteFile: (path) => call('skin_delete_file', { path }),

    // ── 设置读写与日志（免权限；只能读写自己声明过的 key）──
    getSetting: (key) => call('skin_get_setting', { key }),
    setSetting: (key, value) => call('skin_set_setting', { key, value }),
    log: (message, level) => call('skin_log', { level, message }),
    // 隐藏任意已加载皮肤窗口（省略 id = 自己，免权限；指定他人需 control 权限）
    hideSkin: (skinId) => call('skin_hide', { skinId }),
    // 显示任意已加载皮肤窗口（同上；只显示不抢焦点）
    showSkin: (skinId) => call('skin_show', { skinId }),
    // 皮肤间广播（免权限；所有已加载皮肤含自己都会收到 desk-skin-message）
    broadcast: (channel, payload) => call('skin_broadcast', { channel, payload }),
    // 给自己的右键菜单注册自定义项（免权限；≤8 条，id 小写 ≤32 字符、
    // 文案 ≤40，支持 checked 勾选态与 label_zh/label_en 双语）
    setMenuItems: (items) => call('skin_set_menu_items', { items }),

    // ── 敏感能力（需在 skin.json 声明对应 permissions）──
    readRegistryValue: (root, path, name) => call('read_registry_value', { root, path, name }),  // registry
    runCommand: (command, args, timeoutMs) => call('run_command', { command, args, timeoutMs }), // shell
    setVolume: (volumePct) => call('set_volume', { volumePct }),    // media（0–100，越界钳制）
    setMute: (muted) => call('set_mute', { muted }),                // media
    mediaControl: (action) => call('media_control', { action }),    // media
    mediaSeek: (positionSecs) => call('media_seek', { positionSecs }), // media（绝对秒数寻址；源不支持寻址时 resolve false）
    readClipboardText: () => call('read_clipboard_text'),           // clipboard
    writeClipboardText: (text) => call('write_clipboard_text', { text }), // clipboard
    openExternal: (target) => call('open_external', { target }),    // URI 白名单：http(s) 目标 open_link 或 system；mailto/ms-settings 需 system；本地路径一律拒绝
    showNotification: (title, body) => call('show_notification', { title, body }), // notify（低危）
    // 权限 print（低危）：把本皮肤自己的文档静默送打印机，全程不弹框。入参键名
    // 就是命令契约（snake_case，跨版本不改，见指南 §5「静默打印」），故原样透传、
    // 不做驼峰翻译；回执 'succeeded' | 'printer_unavailable'，运行时过旧、设备离线
    // 或 30 秒内无回执一律 reject。与 window.print() 是同一条渲染路径，
    // 本命令只替代「弹框 + 人点确认」那一段。限流 1 次/秒。
    print: (options) => call('skin_print', options || {}),
    lockWorkstation: () => call('lock_workstation'),                // system（等同 Win+L）
    monitorOff: () => call('monitor_off'),                          // system（灭屏，任意输入唤醒）
    sleep: () => call('sleep'),                                     // system（系统进入睡眠）
    powerControl: (action) => call('power_control', { action }),    // system（shutdown/restart/logoff；不带 force，应用可阻止）
    emptyRecycleBin: () => call('empty_recycle_bin'),               // system（带系统确认框；已空直接成功）
    getMicSpectrum: (bands) => call('get_mic_spectrum', { bands }), // mic
    readAnyFile: (path, binary) => call('skin_read_any_file', { path, binary }),   // file_system（任意绝对路径；错误透传系统报错）
    writeAnyFile: (path, data, binary) => call('skin_write_any_file', { path, data, binary }), // file_system（父目录自动创建）
    listAnyDir: (path) => call('skin_list_any_dir', { path }),   // file_system（与 listDir 同款条目结构）
    createAnyDir: (path) => call('skin_create_any_dir', { path }), // file_system（含多级，已存在视为成功）
    deleteAnyPath: (path, recursive) => call('skin_delete_any_path', { path, recursive }), // file_system（目录树须 recursive: true）
    // file_system：外部文件的引用 URL（<img src> / CSS url() 直接用，不经 JS 内存）
    // 协议源口径与管理器一致（api.ts）：Windows = http://skin.localhost，其余平台 skin://localhost
    fileUrl: (path) => (navigator.userAgent.includes('Windows') ? 'http://skin.localhost' : 'skin://localhost')
      + '/__fs__?path=' + encodeURIComponent(path),
    listSkins: () => call('skin_list_skins'),       // control（已安装皮肤清单：id/name/version/loaded/hidden）
    getWindowConfig: (skinId) => call('skin_get_window_config', { skinId }),  // 省略 id = 自己，免权限；他人需 control
    setWindowConfig: (skinId, patch) => call('skin_set_window_config', { skinId, patch }), // 省略 id = 改自己全键免权限；他人需 control
    loadSkin: (skinId) => call('skin_load', { skinId }),        // 省略 id = 自己免权限；他人需 control
    unloadSkin: (skinId) => call('skin_unload', { skinId }),    // 同上（目标是自己时 fire-and-forget，返回值不可依赖）
    reloadSkin: (skinId) => call('skin_reload', { skinId }),    // 同上
    httpRequest: (url, opts) => call('http_request', {          // network 低危（绕 CORS 读响应；页面 fetch 的受限通道仍在闸外）
      url,
      method: opts?.method,
      headers: opts?.headers,
      body: opts?.body,
      timeoutMs: opts?.timeoutMs,
      binary: opts?.binary,                                     // true 时 body 按 base64 收发，响应含 headers
    }),

    // ── 事件助手（返回解绑函数）──
    /** 管理器改了本皮肤的设置：fn(key, value)；__DESK_PP__.settings 已同步 */
    onSettingChanged(fn) {
      const h = (e) => fn(e.detail?.key, e.detail?.value);
      document.addEventListener('desk-setting-changed', h);
      return () => document.removeEventListener('desk-setting-changed', h);
    },
    /** 管理器切换了界面语言：fn(language)，language 为 "zh-CN" / "en" */
    onLanguageChanged(fn) {
      const h = (e) => fn(e.detail?.language);
      document.addEventListener('desk-language-changed', h);
      return () => document.removeEventListener('desk-language-changed', h);
    },
    /** 管理器切换了主题：fn(theme)，theme 为 "light" / "dark"（已是折算值） */
    onThemeChanged(fn) {
      const h = (e) => fn(e.detail?.theme);
      document.addEventListener('desk-theme-changed', h);
      return () => document.removeEventListener('desk-theme-changed', h);
    },
    /** 其他皮肤（或自己）经 broadcast 发来消息：fn(channel, payload, fromSkinId) */
    onSkinMessage(fn) {
      const h = (e) => fn(e.detail?.channel, e.detail?.payload, e.detail?.from);
      document.addEventListener('desk-skin-message', h);
      return () => document.removeEventListener('desk-skin-message', h);
    },
    /** 本皮肤的窗口配置被改（管理器面板或 control 命令均可触发）：fn(key, value)，
        key 为 opacity/placement/click_through/position_locked/resizable/zoom/edge_snap/snap_gap/position/size 之一 */
    onWindowConfigChanged(fn) {
      const h = (e) => fn(e.detail?.key, e.detail?.value);
      document.addEventListener('desk-window-config-changed', h);
      return () => document.removeEventListener('desk-window-config-changed', h);
    },
    /** 用户点了本皮肤的自定义右键菜单项：fn(id)——与 setMenuItems 配套 */
    onMenuItem(fn) {
      const h = (e) => fn(e.detail?.id);
      document.addEventListener('desk-skin-menu-item', h);
      return () => document.removeEventListener('desk-skin-menu-item', h);
    },
  };
})();
