# AGENTS.md

Driftlet —— Windows 桌面挂件平台（Tauri v2 + WebView2 + 原生 JS 管理器，刻意不用前端框架）。

## 常用命令

- `npm run tauri dev`：开发模式跑应用（debug 构建，含皮肤热重载 watcher）
- `npx vite build`：前端构建（多页：index.html + log.html）
- `cargo test --manifest-path src-tauri/Cargo.toml`：后端全量测试（改动后必跑）
- pack-skin 重建：`cargo build --release --manifest-path tools/pack-skin/Cargo.toml`，再把 `target/release/pack-skin.exe` 复制覆盖 `tools/pack-skin.exe`

## 硬性约定

1. **文档双版同步**：三对必须成对更新——`docs/皮肤开发指南.md` ↔ `skin-development-guide.md`、`docs/关键机制.md` ↔ `critical-mechanisms.md`、`docs/架构与机制总览.md` ↔ `architecture-and-mechanisms.md`。变更记录不落 CHANGELOG 文件，由 GitHub releases 页承载（发布时写中英双语 notes，英文版现译）。
2. **pack-skin 镜像同步**：`src-tauri/src/skin/types.rs`（SkinManifest / SkinSettingKind / SkinSettingDef / WindowDefaults）、`loader.rs` 的校验函数与 window 默认值钳制、`package.rs` 的安全上限，在 `tools/pack-skin/src/main.rs` 有手工镜像——改动必须同步并重建 exe（exe 入库，供创作者免环境使用）。
3. **版本号四处一致**：`package.json` / `package-lock.json` / `src-tauri/Cargo.toml` / `src-tauri/tauri.conf.json`。
4. **命令闸门**：`skin_api/` 新增敏感命令必须过 `require_perm`；管理器命令必须首行 `require_manager`；日志缓冲读取必须过 `require_log_window`。自定义命令对任何窗口开放，身份只认窗口 label。**任何新命令（不论有无闸）必须在 `src-tauri/src/policy.rs` 的 `COMMAND_POLICIES` 策略表登记档位**——完备性测试核对 generate_handler! 清单 ↔ 策略表双向一致、且函数体出现对应闸门标记，漏登记即测试红。
5. **vendored 补丁**：`src-tauri/vendor/` 内的本地补丁以 `NOTE(driftlet)` 标注（tauri-runtime-wry / tray-icon），升级依赖时必须保留，勿直接覆盖。
6. **行尾**：`.gitattributes` 已定 `* text=auto eol=lf`（`*.ps1` 为 CRLF）。`git status` 出现无内容差异的脏文件时先查行尾。
7. **生成物**：`dist/`、`node_modules/`、`target/` 不入库；`src-tauri/gen/schemas/` 是知情入库（编辑器补全 capabilities 用），插件/capabilities 变更后随构建 regenerate 一并提交。
8. **实机测试**：每次正式版发布前由维护者本人用发布候选安装包把主要路径手工完整过一遍，不过不得发布。手工清单不入库——新增/变更功能时把「步骤 + 预期」（历史事故修复加 ⭑ 回归标记）写进对应提交信息，供下版复用；发布流程见 `docs/架构与机制总览.md` §13。

## 提交与文档

- 提交信息：详细中文 conventional 风格（`feat:` / `fix:` / `refactor:` / `chore:` / `docs:`），涉及关键机制的变更把事故依据写进提交信息或 `docs/关键机制.md`（该文件是「勿回归」清单，不是可选读物）。
- **releases 页更新说明面向仓库读者（1.2.1 起定案，单仓库后仍适用）**：不写过程性内容——内部工具链名（.agents 技能）、开发流程叙述（子代理审查/主控亲验/维护者定案/双版同步/⭑ 回归条目）、簿记数字（策略表 N/M）；技术细节以仓库代码与仓库文档（关键机制/皮肤开发指南/README）为准。开发中又拆除、未随任何发行版落地的功能不写（同版又增又删是内部过程）；本次发布周期内未发布的功能在周期内被修改/迭代也不另写说明（它本来就没发布过——只写最终落地形态）。**更新说明要精简**：写用户能感知的变化，不写实现细节清单。
- 前端无框架：`src/js/` 原生 JS 模块；转义/弹窗等公共件在 `src/js/dom.js`，不要再复制第三份。
