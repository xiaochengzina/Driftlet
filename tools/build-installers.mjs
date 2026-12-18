#!/usr/bin/env node
/**
 * build-installers.mjs —— 一次编译，同时产出标准版与离线版两个 NSIS 安装包。
 * 本地与 CI 同一入口（npm run build:installers）。
 *
 * 为什么不是跑两遍 `tauri build`：本机实测一次 `tauri build` 约 194s，其中约
 * 183s 是 app crate 的编译+链接，makensis 只占约 6s。跑两遍等于把编译付两次。
 * `tauri bundle` 是「只对已经 build 好的二进制打包」的独立子命令（CLI 帮助原文：
 * already built by `tauri build`），且支持 `-c` 合并覆盖配置，所以：
 *   ① tauri build --no-bundle      —— 编译一次（含 beforeBuildCommand 的前端构建）
 *   ② tauri bundle -c offline.conf —— 离线包，立刻改名加 <-offline> 后缀
 *   ③ tauri bundle                 —— 标准包，写标准名
 * 顺序是刻意的：bundler 两种档位都写同一个标准名（Driftlet_<版本>_x64-setup.exe），
 * 先出离线包并立刻改名，标准包最后写标准名，就不会互相覆盖——也就不再需要旧脚本
 * 那套「保护既有标准包 → 构建 → 恢复」的临时挪动（那是为「跑两遍完整 build」
 * 设计的，编译一次之后没有窗口期需要保护）。
 *
 * 离线包这一步要联网拉微软的 WebView2 完整运行时（bundler 的缓存键是重定向后
 * CDN URL 里的 GUID，每次不同，所以不会复用历史缓存）。拉不到时本脚本**不中断**：
 * 继续把标准包打完，最后统一报错——否则一个网络问题会连标准包一起丢掉。
 */
import { existsSync, readFileSync, statSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { renameOfflineInstaller } from "./rename-offline-installer.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const tauriCli = join(root, "node_modules/@tauri-apps/cli/tauri.js");
const version = JSON.parse(readFileSync(join(root, "src-tauri/tauri.conf.json"), "utf8")).version;
const dir = join(root, "src-tauri/target/release/bundle/nsis");
const standardPath = join(dir, `Driftlet_${version}_x64-setup.exe`);
const offlinePath = join(dir, `Driftlet_${version}_x64-setup-offline.exe`);

function tauri(args, label) {
  const t0 = Date.now();
  console.log(`[build:installers] ${label}：tauri ${args.join(" ")}`);
  const r = spawnSync(process.execPath, [tauriCli, ...args], { stdio: "inherit" });
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (r.error) throw r.error;
  console.log(`[build:installers] ${label} 结束，用时 ${secs}s，exit ${r.status}`);
  return { ok: r.status === 0, secs };
}

function report(label, p) {
  if (!existsSync(p)) {
    console.log(`[build:installers]   ${label}: 缺失`);
    return false;
  }
  console.log(`[build:installers]   ${label}: ${p}（${statSync(p).size} 字节）`);
  return true;
}

// ① 编译（含前端构建）
const build = tauri(["build", "--no-bundle"], "① 编译");
if (!build.ok) {
  console.error("[build:installers] 编译失败，终止");
  process.exit(1);
}

// ② 离线包：先打、立刻改名，避免与标准包同名互相覆盖
const offline = tauri(
  ["bundle", "-b", "nsis", "-c", "src-tauri/tauri.offline.conf.json"],
  "② 离线包",
);
let offlineOut = null;
if (offline.ok) {
  offlineOut = renameOfflineInstaller(root);
  if (!offlineOut) console.error("[build:installers] 离线包改名失败：找不到标准名产物");
} else {
  console.error(
    "[build:installers] 离线包打包失败（多半是拉不到微软 WebView2 离线运行时；" +
      "bundler 的缓存键是重定向后 CDN URL 的 GUID，每次都要重新联网）。继续打标准包。",
  );
}

// ③ 标准包
const std = tauri(["bundle", "-b", "nsis"], "③ 标准包");
const stdOk = std.ok && existsSync(standardPath);

console.log("[build:installers] 产物：");
const hasStd = report("标准版", standardPath);
const hasOffline = report("离线版", offlinePath);

if (!hasStd || !hasOffline) {
  console.error("[build:installers] 两个包没有都产出——见上面的失败原因");
  process.exit(1);
}
