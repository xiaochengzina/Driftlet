# Driftlet

> 中文版 | [English](README_EN.md)

[![CI](https://github.com/xiaochengzina/Driftlet/actions/workflows/ci.yml/badge.svg)](https://github.com/xiaochengzina/Driftlet/actions/workflows/ci.yml) [![License: GPL v3](https://img.shields.io/github/license/xiaochengzina/Driftlet)](LICENSE) [![GitHub release](https://img.shields.io/github/v/release/xiaochengzina/Driftlet)](https://github.com/xiaochengzina/Driftlet/releases) ![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11-blue)

一款基于 Tauri 2 + Vite / 原生 TypeScript 构建的 Windows 桌面皮肤管理器——既是桌面挂件平台，也是桌面工具平台。支持将网页以桌面小部件（Widget）形式呈现，提供透明窗口、无边框窗口、窗口置顶以及固定窗口至桌面。

**Driftlet 有两条产品属性**：一是**桌面美化 / 挂件**（把网页做成常驻桌面的小组件，好看就是第一目的）；二是**桌面工具**（把网页做成能干活的桌面小工具——读信息、控本机、出结果）。两者共用同一份 `skin.json` 规范、同一套 13 种权限模型、同一个渲染容器：**不是两个产品，是同一件事的两种用法。**

![桌面小组件实机截图](docs/screenshots/zh-00-desktop-widgets.jpg)

| 浅色主题 | 深色主题 |
|:---:|:---:|
| ![管理器主界面（浅色）](docs/screenshots/zh-01-manager-light.png) | ![管理器主界面（深色）](docs/screenshots/zh-02-manager-dark.png) |

---

## 定位：两类用法

| 用法 | 第一目的 | 仓库里的现成例子 |
|---|---|---|
| **桌面美化 / 挂件** | 好看、氛围、桌面上的一小块存在感 | 内置「屿 · Isles」族的 `isles-clock` / `isles-calendar` / `isles-weather` / `isles-countdown` / `isles-timer` |
| **桌面工具** | 干活：读信息、控制本机、产出结果 | 内置 `isles-monitor`（系统监视）；演示皮肤 `sys-monitor`（系统监视全家桶）/ `media-hub`（音量·播控·频谱）/ `toolbox`（剪贴板·文件·注册表）/ `deepseek-balance`（联网查余额 + 预警通知）/ `power-tools`（任意路径读写·窗口控制）/ `web-view`（把任意站点页面做成桌面面板）；以及标签/票据的静默打印链路（`skin_print` + `printer` 设置控件） |

分野的标准很朴素：**把这个皮肤关掉，你会不会少知道一件事、或者少做成一件事。** 会——它是工具；不会——它是装饰。两类写法完全一样（一个文件夹 + 一份 `skin.json`），区别只在于声明了哪些权限、页面里做了什么。所以一个皮肤也可以是混血：`isles-monitor` 既是有版式的桌面装饰，也是一件监视工具。

## 功能

- 安装、卸载、加载、重新加载皮肤
- 以 `.dskin` 皮肤包（zip 格式）安装/更新皮肤，更新保留用户设置数据
- 双击 `.dskin` 文件直接唤起安装引导页（安装版注册文件关联）
- 皮肤权限模型：敏感能力需在 `skin.json` 声明 `permissions`（注册表 / Shell / 系统控制（打开链接/电源与回收站）/ 剪贴板 / 麦克风 / 任意路径文件读写 / 皮肤窗口控制 / 媒体控制 / 系统通知 / 静默打印 / 系统信息 / 网络请求 / 打开链接共 13 种），安装引导页逐条展示并按高危/中危/低危三档分级标注（见「安全模型」）

| 安装引导页 |
|:---:|
| ![安装引导页](docs/screenshots/zh-07-install-wizard.png) |

- 皮肤自定义设置：`skin.json` 声明配置项（24 种控件 + 分组 + 描述），配置面板自动生成
- 调整皮肤的不透明度、位置、大小、缩放比例（「窗口」页可开拖拽缩放：显示边框提示，拖边缘/四角直接调整；缩放比例 50%–200% 整体缩放窗口与内容）
- 窗口放置双态：置顶 / 贴在桌面（默认贴在桌面）、禁止拖动
- 鼠标穿透（皮肤「窗口」页开关，默认关）：点击/滚动穿透到下层窗口或桌面，配合贴桌面即成纯展示挂件
- 为皮肤截取预览图
- 托盘图标管理；主窗口关闭即销毁以回收渲染进程内存（约 80MB），从托盘唤回时重建（页面重载约 1 秒）
- 同源皮肤默认共享渲染进程（内存占用约降四分之一），渲染进程崩溃/卡死自动重载恢复，频繁崩溃自动回退每皮肤独立进程并提示
- 开机自启、暗/亮主题切换
- 右键皮肤窗口打开皮肤菜单（打开配置 / 刷新 / 隐藏 / 卸载，另有窗口行为快捷开关段：置顶/禁止拖动/鼠标穿透/拖拽调整大小/边缘吸附；皮肤可注册自定义菜单项）
- 专注模式：一键（导航栏面板 / 全局热键 / 托盘勾选）进入免打扰桌面——按动作档隐藏（默认，秒回、状态不丢）/ 冻结（画面定格、CPU 大降，皮肤仍在）/ 卸载（回收全部内存）所有非白名单皮肤，退出时按进入快照恢复；白名单按皮肤勾选豁免，三种动作档都不碰；可选全屏应用（游戏 / 全屏视频）自动进入、全屏结束 5 秒后自动退出；模式态与快照持久化，应用退出/崩溃后重启按快照恢复。热键默认 Ctrl+Shift+Alt+D，可在专注模式面板中修改或禁用

| 皮肤设置 | 专注模式 |
|:---:|:---:|
| ![编辑器·皮肤设置页签](docs/screenshots/zh-03-editor-skin-settings.png) | ![专注模式面板](docs/screenshots/zh-04-focus-mode.png) |

- 托盘「皮肤显隐」子菜单：每个已加载皮肤一行勾选，点击即切换该皮肤显隐，勾选态与编辑器、右键菜单、全局快捷键实时同步；皮肤窗口按 Alt+F4 只是隐藏（不销毁），经此处勾选或编辑器按钮唤回
- 托盘「皮肤冻结」子菜单：每个已加载皮肤一行勾选，勾选后该皮肤画面定格在桌面（约 1fps 慢速续动、动画暂停），CPU 大降；取消勾选立即原速恢复；皮肤编辑器「窗口」页操作区与皮肤右键菜单也有「冻结皮肤 / 取消冻结」入口
- 托盘「刷新所有皮肤」/「卸载所有皮肤」：一键整批重载或整批卸载全部已加载皮肤
- 隐藏皮肤自动暂停渲染（默认开，设置页可关）：隐藏的皮肤按浏览器后台标签页节流，动画与渲染暂停、定时器降频；计时器类皮肤隐藏超过 5 分钟后到点提醒最晚约晚 1 分钟
- 皮肤专属显隐快捷键：每个皮肤可在编辑器配一个组合键，按下单独切换该皮肤显隐（与全局热键/其他皮肤重复或系统占用时拒绝保存）
- 管理器与皮肤窗口已屏蔽 F5 等浏览器刷新/导航快捷键，页面不可经按键刷新，窗口生命周期完全归管理器
- 布局备份：设置页一键导出/导入全部配置与皮肤（单个 zip 备份文件，适合换机与分享布局；导入前展示包内皮肤的权限声明，与安装引导页同口径；支持选择性导入——审查框勾选皮肤即转合并模式，只替换勾选皮肤并并入其配置与布局方案，其余数据不动）
- 布局方案：把当前桌面状态（加载集 + 各皮肤位置/尺寸/显隐）存为命名方案，一键应用切换，托盘菜单同步列出可应用

| 设置 | 布局方案 |
|:---:|:---:|
| ![设置页](docs/screenshots/zh-05-settings.png) | ![布局方案面板](docs/screenshots/zh-06-layouts.png) |

- 皮肤分组管理：自定义分组、折叠、改名与勾选式成员编辑；组内批量加载/卸载/隐藏/显示，可整组连同皮肤一并删除（两段式确认）
- **命令行控制面**：安装版的 `driftlet.exe` 同时是命令行工具——`driftlet.exe --help` 看全部命令，`status` / `list` / `window` / `layouts` 只读随时可用（`list <皮肤 id>` 逐项给出该皮肤每个设置项的当前值与来源，`window <皮肤 id>` 读窗口配置），`logs` 读宿主警告与皮肤 console 报错（也是读，但日志行会带路径与 URL，所以跟在开关后面），`load` / `unload` / `install` / `remove` / `apply-layout`（按名字或 id 套用）/ `set-setting` / `set-window` / `send-event`（给皮肤页面发一条自定义事件）（改窗口配置）/ `backup-export` / `backup-import` 属写操作、需先在设置页「高级」打开「允许命令行控制本机 Driftlet」（**默认关**）。写操作里凡有可靠逆操作的（加载/卸载、改设置、改窗口配置、全新安装、套用布局）都能在管理器通知栏一键撤销；删除皮肤、整体覆盖的备份导入、备份导出、以及覆盖安装没有可靠逆操作，界面就不给撤销钮。`--json` 输出稳定错误码，适合脚本与编码 agent 接入。**`backup-import` 需两步**：第一条命令只摊开包内皮肤与权限声明并给出确认 id，`driftlet.exe confirm <id>` 才真执行覆盖（确认 id 绑定包内容，两步之间换包即失效）
- 皮肤多开：同一皮肤可创建副本独立运行（独立设置/预览/权限），源皮肤更新后「从源同步」一键追平
- 启动更新检测（默认开，可在设置中关闭）：发现 GitHub 新版本后立即弹提示并后台自动下载安装包——直连与加速镜像多通道竞速 + 分段并行（国内直连慢/失败不再只能手动去网页下载，安装包官方 SHA-256 全程校验），下载期间显示进度条，完成主钮即转「立即安装」；下载失败才降级为「前往下载页面」
- 「关于」面板（导航栏钉底）：应用版本、公开仓库地址（一键在系统浏览器打开）、用户协议全文（与安装器许可页同一来源，随界面语言切换中英版本），以及手动「检查更新」入口

---

## 环境要求

- Windows 10/11（部分功能依赖 Win32 API）
- Node.js ≥ 22（`package.json` 的 `engines` 已钉下限，CI 用 22）
- Rust / Cargo（Tauri 2 需要）
- WebView2 Runtime（Win11 已自带；需 ≥ 111，即 2023 年 3 月后的常青版本——默认皮肤的容器查询/color-mix 基线。安装/更新时安装器会自动升级过旧运行时；装好之后又变旧的，启动时会弹提醒并给一键更新入口；**完全无网络的机器**：Release 页另提供文件名带 `-offline` 的离线安装包，内嵌完整运行时，安装全程零网络——已装的旧运行时也会用它就地升级，不碰在线更新）

---

## 快速开始

```bash
# 克隆仓库
git clone <仓库地址>
cd Driftlet

# 安装依赖
npm install

# 开发模式
npm run tauri dev

# 构建生产包
npm run tauri build
```

---

## 项目结构

```
├── src/                  # 前端源码
│   ├── js/               # 原生 TypeScript（app.ts 入口）
│   └── css/              # 样式
├── src-tauri/src/        # Rust 后端
│   ├── commands.rs       # Tauri IPC 命令（管理器命令统一 require_manager 把关）
│   ├── lib.rs            # 应用启动、状态、自动加载
│   ├── desktop.rs        # Windows "贴在桌面" 实现
│   ├── window/factory.rs # 皮肤窗口创建 / 无边框子类
│   ├── window/snap.rs    # 边缘吸附（WM_MOVING 中就地改写坐标）
│   ├── skin/             # 皮肤扫描、加载、配置、.dskin 包安装
│   └── skin_api/         # 皮肤可调的系统信息与敏感能力命令（require_perm 鉴权）
├── src-tauri/capabilities/ # 窗口权限：default.json（主窗口）/ log.json（日志窗口）/ skin.json（皮肤窗口，空权限）
├── examples/             # 官方皮肤族「屿 · Isles」开发源（shared 基座 / isles-* 皮肤，随安装包内置为「默认皮肤」组）
├── demos/                # 演示皮肤源（参考实现，以独立 .dskin 分发，不随安装包打包）
│   ├── controls-demo/        # 全部设置控件演示（中英双语、界面语言跟随管理器）
│   ├── sys-monitor/          # 系统监视（只读系统信息接口全家桶）
│   ├── media-hub/            # 媒体控制台（音量/媒体/频谱/通知）
│   ├── toolbox/              # 本机工具箱（剪贴板/文件/注册表/命令/外链/电源/设置读写）
│   ├── deepseek-balance/     # DeepSeek 余额自动查询（联网皮肤参考，预警+系统通知+充值页，password 存 API Key）
│   ├── power-tools/          # 权限能力演示（任意路径文件读写 file_system 高危 / 皮肤窗口配置控制 control 中危）
│   ├── web-view/             # 网页内嵌（iframe 嵌任意站点页面的通用皮肤：本地外壳 + 桥全功能，零权限）
│   ├── driftlet.js           # 可选封装：命令命名函数 + 事件助手（复制进皮肤文件夹即用）
│   └── driftlet.d.ts         # 桥与全部命令的类型定义（编辑器自动补全）
├── tools/
│   └── skin-schema/      # 皮肤清单与打包契约的唯一事实源（宿主 GUI 与 CLI 共用）
└── docs/                 # 开发文档
    ├── 皮肤开发指南.md    # 皮肤创作者接口文档与规范
    ├── skin-development-guide.md   # 皮肤开发指南（英文对照）
    ├── 关键机制.md        # 窗口 / 桌面层级实现细节（勿回归）
    ├── critical-mechanisms.md      # 关键机制（英文对照）
    ├── 架构与机制总览.md  # 开发者全览（架构/运行机制/设计决策，合并关键机制内容）
    └── architecture-and-mechanisms.md  # 架构与机制总览（英文对照）
```

---

## 皮肤开发

> 完整接口文档与规范见 [`docs/皮肤开发指南.md`](docs/皮肤开发指南.md)，本节为快速上手。

开发构建（`npm run tauri dev`）下皮肤文件保存后可自动重载（防抖 300ms），无需手动右键刷新；热重载默认关闭，在设置页开启后生效。

皮肤是一个独立文件夹，至少包含：

```
my-skin/
├── skin.json        # 皮肤元信息 / 窗口默认配置
├── index.html       # 入口页面
└── ...              # 图片、css、js 等资源（均在皮肤文件夹内）
```

### skin.json 示例

```json
{
  "id": "my-skin",
  "name_zh": "我的皮肤",
  "name_en": "My Skin",
  "version": "1.0.0",
  "author": "You",
  "description_zh": "一个简单的桌面挂件",
  "description_en": "A simple desktop widget",
  "entry": "index.html",
  "window": {
    "width": 300,
    "height": 200,
    "transparent": true,
    "always_on_top": false,
    "on_desktop": true,
    "resizable": false,
    "zoom": 1.0,
    "opacity": 0.95
  }
}
```

### 可拖动区域

在 HTML 中给元素加上 `.drag-region` 类即可拖动皮肤窗口：

```html
<div class="drag-region">
  <!-- 这里的内容可以拖动窗口 -->
</div>
```

### 自适应布局

皮肤窗口尺寸随时可能被用户改变（管理器面板调数值，或 `resizable` 开启后拖拽边框），皮肤布局必须自适应：元素不得超出窗口可视区、不出现窗口级滚动条。规范与两种范式（缩放自适应 / 填充+内部滚动）见 `docs/皮肤开发指南.md` §3.3，示例皮肤已按此改造。

### 调用后端命令

皮肤内通过注入桥调用后端命令（推荐入口 `window.driftlet`；`window.__DESK_PP__` 是同一对象的历史名称，永久兼容）：

```js
if (window.driftlet?.invoke) {
  const [cpu] = await window.driftlet.invoke('get_cpu_info');
  console.log(cpu.usage); // 总使用率 %；速率类读数首调为 0（基线），建议每秒轮询
}
```

可选封装 `demos/driftlet.js` 把命令包成 `Driftlet.getCpuInfo()` 这类命名函数（配 `driftlet.d.ts` 有编辑器补全）；完整命令清单与契约见 `docs/皮肤开发指南.md` 第 5 章。

### 自定义设置

皮肤可以在 `skin.json` 里用 `settings` 数组声明配置项，管理器的配置面板会出现独立的「皮肤设置」页签，按声明自动生成对应控件，值随全局配置持久化：

```json
"settings": [
  { "key": "title",        "type": "text",        "label_zh": "标题",     "default": "Hello" },
  { "key": "notes",        "type": "longtext",    "label_zh": "备注",     "default": "" },
  { "key": "alarm_time",   "type": "time",        "label_zh": "闹钟时间", "default": "07:30" },
  { "key": "start_date",   "type": "date",        "label_zh": "开始日期", "default": "2026-01-01" },
  { "key": "show_seconds", "type": "boolean",     "label_zh": "显示秒针", "default": true },
  { "key": "features",     "type": "multiselect", "label_zh": "启用功能", "default": ["a"],
    "options": [ { "value": "a", "label_zh": "功能 A" }, { "value": "b", "label_zh": "功能 B" } ] },
  { "key": "mode",         "type": "radio",       "label_zh": "模式",     "default": "auto",
    "options": [ { "value": "day", "label_zh": "白天" }, { "value": "night", "label_zh": "夜晚" }, { "value": "auto" } ] },
  { "key": "accent_color", "type": "palette",     "label_zh": "主题色",   "default": "#ff3333",
    "options": [ { "value": "#ff3333" }, { "value": "#4da3ff" } ] },
  { "key": "active_range", "type": "timerange",   "label_zh": "生效时段",
    "default": { "start": "2026-07-20 12:00:00", "end": "2026-08-20 00:00:00" } },
  { "key": "level",        "type": "slider",      "label_zh": "强度",     "default": 60, "min": 0, "max": 100, "step": 1 },
  { "key": "refresh_ms",   "type": "number",      "label_zh": "刷新间隔", "default": 1000, "min": 100, "max": 10000 },
  { "key": "tasks",        "type": "tasklist",    "label_zh": "任务列表", "default": ["示例任务"] }
]
```

支持的 `type` 与值格式：

| type | 控件 | 值格式 | 说明 |
|------|------|--------|------|
| `text` | 短文本输入 | `"字符串"` | ≤256 字符 |
| `longtext` | 长文本输入 | `"字符串"` | 多行，≤4000 字符 |
| `password` | 密码输入（掩码显示） | `"字符串"` | ≤256 字符；值不注入页面，读取方式见表下说明 |
| `time` | 时间选择（24h，精确到秒） | `"HH:MM"` 或 `"HH:MM:SS"` | |
| `date` | 日期选择 | `"YYYY-MM-DD"` | |
| `datetime` | 日期时间选择 | `"YYYY-MM-DD HH:MM:SS"` | 空串 = 未设置 |
| `boolean` | 单选开关 | `true / false` | |
| `multiselect` | 多选开关组 | `["a","b"]` | 需 `options`，值为选中项子集 |
| `radio` | 互斥开关组 | `"a"` | 需 `options`，组内只选一个 |
| `weekdays` | 星期选择 | `["mon","wed"]` | 周一至周日多选，固定选项 |
| `select` | 下拉选择 | `"a"` | 需 `options` |
| `font` | 字体选择 | `"Microsoft YaHei UI"` | 枚举系统已安装字体，空串 = 默认 |
| `palette` | 调色板 | `"#rrggbb"` 或 `"#rrggbbaa"` | `options` 作预设色（可省略，含自定义取色与透明度滑块） |
| `number` | 数字输入 | `数字` | 可选 `min` / `max` / `step` |
| `slider` | 滑动条 | `数字` | 可选 `min` / `max` / `step`，缺省 0/100/1 |
| `stepper` | 数字步进器 | `数字` | −/＋ 按钮按 `step` 增减（缺省 1），可选 `min` / `max`（到界禁用） |
| `timerange` | 时间范围（精确到秒） | `{ "start": "YYYY-MM-DD HH:MM:SS", "end": "..." }` | 空串表示未设置 |
| `tasklist` | 任务列表（增删改） | `["条目1","条目2"]` | |
| `todolist` | 待办任务列表（勾选） | `[{ "text": "...", "done": true }]` | 皮肤可经 `skin_set_setting` 写回 |
| `datetasklist` | 日期任务列表 | `[{ "time": "YYYY-MM-DD HH:MM:SS", "text": "..." }]` | 每条任务带日期时间，time 可空 |
| `file` | 文件选择器 | `"D:\\pics\\cat.png"` | 管理器弹系统对话框，值为绝对路径（≤1024 字符），空串 = 未选；`filters` 限扩展名 |
| `directory` | 文件夹选择器 | `"D:\\data"` | 同上，选文件夹；`filters` 忽略 |
| `gpu_adapter` | GPU 适配器选择 | `"0x0001A2B3_0x0000F0E1"` | 管理器运行时枚举本机 GPU 生成下拉；值 = LUID 稳定标识，空串 = 首项（自动） |
| `printer` | 打印机选择 | "HP LaserJet M110w" | 管理器运行时枚举本机打印机生成下拉（带默认/离线标注）；值 = 打印机名，空串 = 系统默认，供 `skin_print` 指名用 |

`password` 类型的值**不随桥的 `settings` 烘焙进页面**（skin:// 全皮肤同源，注入页面会被其他皮肤抓取）；皮肤内改用 `skin_get_setting` 命令按需读取——`await driftlet.invoke('skin_get_setting', { key: 'my_key' })`，身份取自调用窗口，只能读到自己的值。

`options` 的 `label_zh` 均可省略，回退显示 `value`；每个设置项还可用 `description_zh` 加一句说明，显示在控件标签下方（文案字段成对为 `*_zh` / `*_en`，界面语言优先、缺失回退另一种；旧字段名 `label` / `description` 仍被接受，规则见 `docs/皮肤开发指南.md` §4.5）：

```json
{ "key": "level", "type": "slider", "label_zh": "强度", "description_zh": "0 到 100，影响粒子数量", "default": 60 }
```

### 分组

设置项可用 `group_zh` / `group_en` 指定分组名（旧字段名 `group` 仍被接受），「皮肤设置」页会把同组控件归到一张卡片里（与「窗口」页的分节样式一致）。组按首次出现的顺序排列，未指定分组名的控件归入最前面的无标题卡片：

```json
"settings": [
  { "key": "title", "type": "text", "label_zh": "标题", "group_zh": "文本", "default": "Hello" },
  { "key": "notes", "type": "longtext", "label_zh": "备注", "group_zh": "文本", "default": "" },
  { "key": "accent_color", "type": "palette", "label_zh": "主题色", "group_zh": "外观", "default": "#ff3333" }
]
```

皮肤内读取与监听：

```js
// 初始值：页面加载前已由注入桥烘焙好
const settings = window.driftlet?.settings || {};
console.log(settings.accent_color);

// 运行时变更：管理器里改设置后实时推送，无需重载
document.addEventListener('desk-setting-changed', (e) => {
  const { key, value } = e.detail;
  // 应用新值……
});
```

参考示例：`demos/controls-demo`（全部 24 种控件演示，界面语言跟随管理器）。

### 安装皮肤

1. 管理器点击「+ 添加皮肤」，选择 `.dskin` 皮肤包（更新时保留用户设置数据）。
2. 安装版可直接**双击 `.dskin` 文件**：唤起 Driftlet 并弹出安装引导页，确认后安装（文件关联由安装程序注册，绿色 exe 无此入口）。
3. 开发期可直接把皮肤文件夹复制到 `<安装目录>\skins\`。

`.dskin` 就是把皮肤文件夹打成 zip（`skin.json` 在根目录且声明 `id`/`version`）后改扩展名。两种打包方式，走的是同一套校验与排除规则：

- 管理器里点「打包 .dskin」——先弹窗确认皮肤信息（可改名称/作者/版本，只影响导出的包，不动本地皮肤），再选保存位置。
- 命令行（无需 Node.js / Rust 环境，安装目录里的 Driftlet 自带）：

```
driftlet.exe pack <皮肤文件夹> [输出目录] [--name 名称] [--author 作者] [--version 1.2.3]
```

详见 `docs/皮肤开发指南.md` 第 8 节。

---

## 安全模型

第三方皮肤 = **能联网的本机代码**（完整 Chromium 网页 + 后端命令调用），请按此信任模型对待。Driftlet 的防线：

- **无需管理员权限**：全部能力在标准用户下可用（程序清单 asInvoker）；若被已提权的终端/启动器拉起，启动时提醒一次（说明影响：shell 权限皮肤可静默以管理员权限执行命令、Explorer 拖 .dskin 被拦截可改用双击/文件选择器）——「是」= 继续运行以后不再提示，「否」= 退出（`DRIFTLET_ALLOW_ELEVATED=1` 同样放行；debug 构建默认不提醒）。不自动降级：任务计划代起触发安全软件行为检测、令牌 API 依赖管理员特权（标准用户提权拉起时不可用），均已实测移除。

- **权限声明**：注册表、Shell、系统控制（打开链接/锁屏/睡眠/关机/清空回收站）、剪贴板、麦克风、任意路径文件读写（`file_system`）、皮肤窗口配置与生命周期控制（`control`）、媒体读取与控制（`media`）、系统通知（`notify`）、静默打印（`print`）、只读系统信息（`sys_info`）、网络请求（`network`）、打开网页链接（`open_link`）共 13 种敏感能力，皮肤必须在 `skin.json` 声明 `permissions` 才可调用，后端逐命令强制校验；安装引导页逐条展示声明并按三档分级标注（高危 `shell` / `system` / `file_system` 标红，中危 `registry` / `clipboard` / `mic` / `control` 标黄，低危 `media` / `notify` / `print` / `sys_info` / `network` / `open_link` 标蓝）。静默打印不越皮肤目录沙箱、不读用户数据，但会直接出纸（无对话框确认），故仍在安装页明示。打开链接只收 http(s)/mailto/ms-settings URI 白名单——本地路径面整体裁撤（可执行扩展名黑名单是追不上执行面的负枚举），确需打开本地文件的皮肤走 `shell` 权限明示。
- **管理器命令仅管理器窗口可调**：加载/卸载/设置等全部管理命令校验调用方窗口身份，皮肤窗口调用一律拒绝（仅拖动/边框缩放等少数无害自作用命令例外——逐条枚举以 `policy.rs` 为准）。全部 IPC 命令在 `src-tauri/src/policy.rs` 的策略表逐条登记调用方档位，完备性测试强制「新命令必须登记且函数体带对应闸门」——漏设防即测试失败，不靠人肉核对。
- **命令行控制面默认关**：`driftlet.exe` 的控制面走本机命名管道，入口不是 Tauri 命令，因此 `policy.rs` 那张表覆盖不到它——它有自己的 op 档位表（`cli_proto.rs`，只读 / 写两档，穷尽 match + 完备性测试）。每个请求要带上配置目录里的 `cli.token`（`%LOCALAPPDATA%`，ACL 只授当前用户与 SYSTEM）：这条边界挡住的是**其它登录用户与误连另一个实例**；同一用户下已运行的进程读得到该文件，所以真正的防线是**写操作默认关**——打开开关即向本机以你的身份运行的任何进程开放全部写操作（含「导入备份」的整体覆盖），设置页文案按此写明。「导入备份」额外要多一步 `confirm`（先返回包内皮肤与权限声明），但那是**防误操作**——同用户进程读得到第一步的结果，照样能走完第二步，所以它不构成权限边界。只读命令（`status` / `list`）不受开关限制，但 `list` 里 password 类设置连值带清单默认一起以掩码出口。
- **皮肤窗口零授权**：皮肤窗口的 capabilities 不授予任何 Tauri 核心/插件权限，只能经注入桥 `__DESK_PP__.invoke` 调后端命令。
- **文件沙箱**：皮肤的文件读写限定在自身目录内（拒绝绝对路径与 `..` 逃逸），`skin.json` / `settings.json` 禁写禁删；声明了 `file_system` 的皮肤也不得变更应用数据根（skins/config）、更新目录与程序目录——防止改写 skin.json 静默提权、或改写宿主会执行的文件（安装包/exe/dll）。
- **更新通道完整性**：安装包自动下载时记录 SHA-256（版本标记内），「立即安装」执行前复核标记完整 + 版本新于当前 + 文件哈希一致，缺一即拒——用户确认的「安装官方更新」不能执行被第三方改写过的安装包。
- **设置值跨皮肤隔离**：`settings.json` 被 skin:// 协议拦截（含 8.3 短名、ADS 等绕过手段），A 皮肤读不到 B 皮肤的设置；`password` 类型值不落页面，由 `skin_get_setting` 按窗口身份下发。
- **`.dskin` 安装防护**：解压防 zip-slip 与 zip 炸弹（按实际解压字节计量），体积/文件数上限 256MB / 1GB / 10000；staging 回滚式安装，失败不破坏旧版本。

---

## Code signing policy（代码签名政策）

**当前发布的安装包未进行代码签名。**

- **当前状态**：Release 工作流产出未签名安装包（`driftlet-setup-unsigned`）。Windows Defender / 杀软可能对未签名的 Tauri/Rust 桌面应用产生机器学习误报（如 Trojan:Win32/Bearfoos.A!ml）——这是未签名二进制的已知现象，非恶意软件。
- **误报处置**：先验证、后提交——检出先确认该机 Defender 安全情报已最新（[签名库更新页](https://www.microsoft.com/en-us/wdsi/defenderupdates)）；仍检出才向 [Microsoft 误报门户](https://www.microsoft.com/en-us/wdsi/filesubmission) 提交（选 "incorrect detection"，并附检出机经 `mpcmdrun.exe -GetFiles` 生成的 `MPSupportFiles.cab` 诊断数据；无实际检出的预防性提交会被零检出关单，没有作用）。
- **未来计划**：待项目获得更广泛的社区认可后申请免费代码签名；或考虑购买商业代码签名证书（如 Azure Trusted Signing）。
- **可验证构建**：安装包由公开仓库的 GitHub Actions 工作流（`.github/workflows/release.yml`）构建，每个产物都对应一次公开提交，任何人可比对源码与产物。

---

## 隐私

本应用**无账号、无遥测、无使用统计、无广告追踪**，不收集也不向任何服务器传输可识别个人身份的信息；配置、皮肤与皮肤设置值全部留在本机（见「运行时数据位置」，安装版卸载时随应用数据一并删除）。应用自身仅有以下四类网络行为：

1. **启动更新检测**（默认开，可在设置中完全关闭）：向 `api.github.com` 查询本仓库最新 release，请求只携带 `User-Agent`（形如 `Driftlet/1.2.3`，含应用名与当前版本号），不携带任何用户数据。
2. **安装包下载**（仅在发现新版本且你在更新弹窗中确认后）：从 GitHub releases 或源码中列明的公共镜像前缀下载安装包，全程校验官方 SHA-256。
3. **打开链接**：仅在你点击「前往下载」等按钮时，用系统默认浏览器打开固定地址。
4. **安装器**：系统缺少 WebView2 运行时，安装程序会从微软官方链接（`go.microsoft.com`）下载其引导程序。

除上述四类外，应用自身不发起任何网络请求。**第三方皮肤**是你自行选择安装的本机代码：声明 `network` 权限的皮肤可自行联网（包括第三方服务，并可能携带你在该皮肤设置中主动填写的凭据，如 API Key）；安装引导页会逐条展示权限声明并按风险分级，确认后才安装。皮肤作者的数据处理行为不在本节覆盖范围内，请按皮肤的可信度自行判断。

---

## 运行时数据位置

所有数据都随安装目录走（便携模式）：

- 皮肤目录：`<安装目录>\skins\`
- 全局配置：`<安装目录>\config\config.json`（窗口页数据与全局设置）
- 皮肤设置值：`<安装目录>\skins\<皮肤id>\settings.json`（「皮肤设置」页的用户值，随皮肤文件夹走，更新皮肤时保留）

说明：旧版本存放在 `%APPDATA%\com.driftlet.app\` 的配置会在首次启动时自动迁移；安装目录不可写（如受保护的 Program Files）时回退到 `%APPDATA%\com.driftlet.app\`。

---

## 注意事项

- "窗口置顶" / "贴在桌面" 二选一，始终启用其中一种，默认 "贴在桌面"。
- 皮肤窗口采用自定义 Win32 子类保持无边框，改动窗口 / 桌面层级相关代码前请先阅读 `docs/关键机制.md`。
- 皮肤资源统一通过 `skin://` 自定义协议加载，外部文件引用请放在皮肤文件夹内。

---

## 开发/构建命令

```bash
npm run dev           # 仅启动 Vite 前端
npm run build         # 构建前端到 dist/
npm run tauri dev     # 开发模式（前端 + Tauri）
npm run tauri build   # 生产构建安装包
npm run build:installers # 一次编译产出两个安装包：标准版 + 离线版（内嵌 WebView2 完整运行时，打离线版时需联网拉取一次；离线版先打并立刻改名 <-offline> 后缀，与标准版互不覆盖）
```

安装包产物（仅 NSIS，`bundle.targets = ["nsis"]`；安装器中英双语自动跟随系统 UI 语言）：

- NSIS：`src-tauri/target/release/bundle/nsis/Driftlet_<版本>_x64-setup.exe`（离线版为 `..._x64-setup-offline.exe`）

说明：`nsis.languages = ["English", "SimpChinese"]`——运行时按系统语言自动匹配，无匹配回退数组**首位**，故 English 必须在前（中文系统 → 简体中文，其余 → English）。曾同时产出 MSI，现已不再生成。

后端单独检查：

```bash
cd src-tauri
cargo check
cargo build --release
```
