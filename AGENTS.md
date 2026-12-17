# AGENTS.md

Driftlet —— Windows 桌面挂件 / 桌面工具平台（Tauri v2 + WebView2 + 原生 JS 管理器，刻意不用前端框架）。皮肤有两条产品属性：桌面美化（挂件）与桌面工具（读信息、控本机、出结果），两者共用同一份 `skin.json` 规范与同一套权限模型——改功能时别把它只当装饰件，也别把它只当工具。

## 常用命令

- `npm run tauri dev`：开发模式跑应用（debug 构建，含皮肤热重载 watcher）
- `npx vite build`：前端构建（多页：index.html + log.html）
- `npm run typecheck`：前端类型闸（`tsc --noEmit`，`checkJs` 全开，`src/js/` 每个模块都受检）
- `cargo test --manifest-path src-tauri/Cargo.toml`：后端全量测试（改动后必跑）
- pack-skin 重建：`cargo build --release --manifest-path tools/pack-skin/Cargo.toml`，再把 `target/release/pack-skin.exe` 复制覆盖 `tools/pack-skin.exe`

## 硬性约定

1. **文档双版同步**：三对必须成对更新——`docs/皮肤开发指南.md` ↔ `skin-development-guide.md`、`docs/关键机制.md` ↔ `critical-mechanisms.md`、`docs/架构与机制总览.md` ↔ `architecture-and-mechanisms.md`。变更记录不落 CHANGELOG 文件，由 GitHub releases 页承载（发布时写中英双语 notes，英文版现译）。
2. **清单契约走 `tools/skin-schema`**：`skin.json` 的数据结构（SkinManifest / SkinSettingKind / SkinSettingDef / SkinSettingOption / WindowDefaults）、安全上限、校验内核（id / entry / 保留设备名 / 版本段）、打包排除清单与预览探尺寸函数都在这个 crate 里**单点定义**，宿主 `src-tauri` 与打包端 `tools/pack-skin` 同时依赖它——新增此类内容一律加进 crate，禁止在任何一侧另写一份（历史上这里是手工镜像 + 对拍脚本，2026-12-17 已由共享 crate 取代）。改完 crate 必须重建并入库 `tools/pack-skin.exe`（见「常用命令」），并抽查一次打包结果（同一皮肤：条目清单与逐文件内容哈希应与改前一致）。
3. **版本号四处一致**：`package.json` / `package-lock.json` / `src-tauri/Cargo.toml` / `src-tauri/tauri.conf.json`。
4. **命令闸门**：`skin_api/` 新增敏感命令必须过 `require_perm`；管理器命令必须首行 `require_manager`；日志缓冲读取必须过 `require_log_window`。自定义命令对任何窗口开放，身份只认窗口 label。**任何新命令（不论有无闸）必须在 `src-tauri/src/policy.rs` 的 `COMMAND_POLICIES` 策略表登记档位**——完备性测试核对 generate_handler! 清单 ↔ 策略表双向一致、且函数体出现对应闸门标记，漏登记即测试红。
5. **vendored 补丁**：`src-tauri/vendor/` 内的本地补丁以 `NOTE(driftlet)` 标注（tauri-runtime-wry / tray-icon），升级依赖时必须保留，勿直接覆盖。
6. **行尾**：`.gitattributes` 已定 `* text=auto eol=lf`（`*.ps1` 为 CRLF）。`git status` 出现无内容差异的脏文件时先查行尾。
7. **生成物**：`dist/`、`node_modules/`、`target/` 不入库；`src-tauri/gen/schemas/` 是知情入库（编辑器补全 capabilities 用），插件/capabilities 变更后随构建 regenerate 一并提交。
8. **实机测试**：每次正式版发布前由维护者本人用发布候选安装包把主要路径手工完整过一遍，不过不得发布。发布流程见 `docs/架构与机制总览.md` §13。

## 提交与文档

- 提交信息：详细中文 conventional 风格（`feat:` / `fix:` / `refactor:` / `chore:` / `docs:`），涉及关键机制的变更把事故依据写进提交信息或 `docs/关键机制.md`（该文件是「勿回归」清单，不是可选读物）。
- **releases 页更新说明面向仓库读者（1.2.1 起定案，单仓库后仍适用）**：不写过程性内容——内部工具链名（.agents 技能）、开发流程叙述（子代理审查/主控亲验/维护者定案/双版同步/⭑ 回归条目）、簿记数字（策略表 N/M）；技术细节以仓库代码与仓库文档（关键机制/皮肤开发指南/README）为准。开发中又拆除、未随任何发行版落地的功能不写（同版又增又删是内部过程）；本次发布周期内未发布的功能在周期内被修改/迭代也不另写说明（它本来就没发布过——只写最终落地形态）。**更新说明要精简**：写用户能感知的变化，不写实现细节清单。
- 前端无框架：`src/js/` 原生 JS 模块；转义/弹窗/DOM 取值等公共件在 `src/js/dom.js`，不要再复制第三份。取元素统一用类型化的 `$(sel, root)` / `$$(sel, root)`（返回 `HTMLElement`，免逐点断言），不要散写 `root.querySelector`。
- 前端 IPC 载荷类型**由 Rust 生成**：ts-rs 在 `cargo test` 时把结构体导出到 `src/js/types/gen/`，`src/types/ipc.d.ts` 只做「全局名 → 生成类型」的一行别名。改结构体字段不需动前端，但必须提交生成物（CI 有 `git status --porcelain src/js/types/gen` 漂移闸；用 status 不用 diff，新增派生的生成物是未跟踪文件，diff 看不见）；**不要在 `ipc.d.ts` 里手抄字段**。
- 前端类型闸已全开：`tsconfig.json` 是 `allowJs + checkJs: true`（strict 暂关），`src/js/` 15 个模块**全部在检查范围内且当前 0 错误**——新增 JS 文件自动被检查，不需要再写 `// @ts-check`。改动后跑 `npm run typecheck`（CI 有闸）。取 DOM 一律用 `dom.js` 的 `$ / $$ / $input / $select / $button / $text` 与事件窄化助手 `inputOf / selectOf / formOf / elOf / closestEl`，不要散写行内 cast。
- **不要把 `src/js/*.js` 改名成 `.ts`**（2026-12-18 实测立项后撤回）：两道硬门槛。① TS 要求类字段显式声明，本项目 8 个类 66 个字段都在方法里 `this.x = ...` 惰性赋值，改名即 1096 错；② **更关键——TypeScript 在 `.ts` 文件里不采纳 JSDoc 类型标注**（`@type/@param/@returns` 只在 checkJs 的 `.js` 中生效），改名后现有 150+ 处 JSDoc 断言与助手签名全部失效（实测 548 错，典型症状是 `$()` 的 `root` 参数从 `ParentNode` 退化成 `Document`）。真要转，等于把 JSDoc 逐条重写成 TS 语法，属另一轮工程。用 `any` 或索引签名压绿一律禁止。
