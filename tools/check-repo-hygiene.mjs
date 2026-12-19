#!/usr/bin/env node
/**
 * check-repo-hygiene.mjs —— 仓库卫生检查（CI 与本地共用，零依赖 Node 脚本）。
 *
 * 把 2026-09 全量文档审查发现的「靠人记」漂移项固化成自动闸门：
 *   1. 版本号四处一致（package.json / package-lock.json ×2 / Cargo.toml / tauri.conf.json）
 *   2. i18n 中英键对等（src/js/i18n.ts 两个字典的键集合逐一对称）
 *   3. 三对双版文档结构对拍（章节数与代码块数两版相等——不钉死数字，等式即不变量；
 *      文件缺失在本项即报错）
 *   4. 浮层内取控件必须带作用域根（.confirm-btn / .panel-close / .confirm-dialog
 *      这类会在多个浮层重复出现的 class，禁止全文档检索——见该段事故依据）
 *
 * 用法：node tools/check-repo-hygiene.mjs（任一检查失败即 exit 1）。
 * 注意：package-lock.json 含空字符串键，pwsh 的 ConvertFrom-Json 会炸——所以用 Node。
 */
import { readFile, readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const failures = [];
const ok = (msg) => console.log("  ✓ " + msg);
const bad = (msg) => { failures.push(msg); console.log("  ✗ " + msg); };
const FENCE = /^\x60\x60\x60/gm; // 三个反引号开头的行（代码块围栏）

// ─── 1. 版本号四处一致 ───
console.log("[1/5] 版本号四处一致");
{
  const pkg = JSON.parse(await readFile(join(root, "package.json"), "utf8"));
  const lock = JSON.parse(await readFile(join(root, "package-lock.json"), "utf8"));
  const cargo = await readFile(join(root, "src-tauri/Cargo.toml"), "utf8");
  const conf = JSON.parse(await readFile(join(root, "src-tauri/tauri.conf.json"), "utf8"));
  const cargoVer = cargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  const spots = {
    "package.json": pkg.version,
    "package-lock.json (name)": lock.version,
    "package-lock.json (packages root)": lock.packages?.[""]?.version,
    "src-tauri/Cargo.toml": cargoVer,
    "src-tauri/tauri.conf.json": conf.version,
  };
  const vals = new Set(Object.values(spots));
  if (vals.size === 1 && pkg.version) ok("五处全部 = " + pkg.version);
  else bad("版本号不一致：" + Object.entries(spots).map(([k, v]) => k + "=" + v).join(", "));
}

// ─── 2. i18n 中英键对等 ───
console.log("[2/5] i18n 中英键对等");
{
  const src = await readFile(join(root, "src/js/i18n.ts"), "utf8");
  const starts = [...src.matchAll(/^  ('zh-CN'|en): \{/gm)];
  const blocks = {};
  for (let i = 0; i < starts.length; i++) {
    const name = starts[i][1].replaceAll("'", "");
    const s = starts[i].index + starts[i][0].length;
    const e = i + 1 < starts.length ? starts[i + 1].index : src.indexOf("\n};", s);
    const body = src.slice(s, e);
    // 缩进纪律（审查 B-2）：键行必须恰为 4 空格缩进——此前 2 空格的键
    // 会同时逃过下面的键集合核对（正则需要 ^    ），闸门静默漏检。这里
    // 显式把畸形缩进报为失败。
    const malformed = [
      ...body.matchAll(/^(?! {4}')[ \t]*'([a-zA-Z0-9._-]+)':/gm),
    ].map((m) => m[1]);
    if (malformed.length) {
      bad(
        name + " 块存在非 4 空格缩进的键（会逃过键对等核对）：" +
          JSON.stringify(malformed),
      );
    }
    blocks[name] = new Set([...body.matchAll(/^    '([a-zA-Z0-9._-]+)':/gm)].map((m) => m[1]));
  }
  const zh = blocks["zh-CN"], en = blocks["en"];
  if (!zh || !en) bad("语言块解析失败（期望 'zh-CN' 与 en 两块）");
  else {
    const onlyZh = [...zh].filter((k) => !en.has(k));
    const onlyEn = [...en].filter((k) => !zh.has(k));
    if (!onlyZh.length && !onlyEn.length) ok("zh-CN " + zh.size + " 键 = en " + en.size + " 键，零单边键");
    else bad("单边键：仅 zh " + JSON.stringify(onlyZh) + " / 仅 en " + JSON.stringify(onlyEn));
  }
}

// ─── 3. 三对双版文档结构对拍 ───
console.log("[3/5] 双版文档结构对拍（## 章节数 / 代码块数 / 文件存在）");
{
  const pairs = [
    ["docs/皮肤开发指南.md", "docs/skin-development-guide.md"],
    ["docs/关键机制.md", "docs/critical-mechanisms.md"],
    ["docs/架构与机制总览.md", "docs/architecture-and-mechanisms.md"],
  ];
  for (const [zh, en] of pairs) {
    let a, b;
    try {
      a = await readFile(join(root, zh), "utf8");
      b = await readFile(join(root, en), "utf8");
    } catch {
      bad("文件缺失：" + zh + " 或 " + en);
      continue;
    }
    const count = (s, re) => (s.match(re) || []).length;
    const metrics = [["## 章节", /^## /gm], ["代码块围栏", FENCE]];
    const diffs = metrics.map(([l, re]) => [l, count(a, re), count(b, re)]).filter(([, x, y]) => x !== y);
    if (!diffs.length) ok(zh + " ↔ " + en + "（章节 " + count(a, /^## /gm) + "、围栏 " + count(a, FENCE) + " 两版相等）");
    else bad(zh + " ↔ " + en + " 失同步：" + diffs.map(([l, x, y]) => l + " " + x + " vs " + y).join("，"));
  }
}

// ─── 4. 浮层选择器必须带作用域根 ───
console.log("[4/5] 浮层内取控件必须带作用域根");
{
  // 事故依据（2026-12-18）：confirmDialog 的取消/确认钮一度写成
  // `$button('.confirm-btn.cancel')`（全文档检索），而布局面板的「保存当前」
  // 自身就是 .confirm-btn.primary 且在 DOM 里更早——确认框的点击被接到别人
  // 身上。这两类 class 会在多个浮层里重复出现，故静态钉住：取值必须带第二个
  // 参数（root）。
  const files = await readdir(join(root, "src/js"));
  const offenders = [];
  for (const name of files.filter((f) => f.endsWith(".ts"))) {
    const src = await readFile(join(root, "src/js", name), "utf8");
    const re = /(?<![\w$.])\$(?:input|select|button|text)?\(\s*(['"`])([^'"`]*)\1\s*\)/g;
    for (const m of src.matchAll(re)) {
      if (/\.(confirm-btn|panel-close|confirm-dialog)\b/.test(m[2])) {
        const line = src.slice(0, m.index).split("\n").length;
        offenders.push(`${name}:${line} ${m[0]}`);
      }
    }
  }
  if (!offenders.length) ok("无全文档检索的浮层控件取值（.confirm-btn / .panel-close / .confirm-dialog）");
  else offenders.forEach((o) => bad("浮层控件取值缺作用域根：" + o));
}

// ─── 5. 控件类型表与代码对表 ───
console.log("[5/5] 控件类型表与 SkinSettingKind 对表");
{
  const raw = await readFile(join(root, "src/js/types/gen/SkinSettingKind.ts"), "utf8").catch(() => "");
  const kinds = (raw.match(/"([a-z_]+)"/g) || []).map((x) => x.replace(/"/g, ""));
  if (!kinds.length) {
    bad("读不到 src/js/types/gen/SkinSettingKind.ts 的类型联合（先跑 cargo test 生成）");
  } else {
    const files = ["README.md", "README_EN.md", "docs/皮肤开发指南.md", "docs/skin-development-guide.md"];
    const NL = String.fromCharCode(10);
    const drift = [];
    for (const f of files) {
      const lines = (await readFile(join(root, f), "utf8")).split(NL);
      const hdr = lines.findIndex((l) => {
        const t = l.trim();
        const tl = t.toLowerCase();
        return t.startsWith("|") && (t.includes("值格式") || tl.includes("value format"));
      });
      if (hdr < 0) {
        drift.push(f + "（没定位到 type 表头）");
        continue;
      }
      const rows = [];
      for (const l of lines.slice(hdr + 2)) {
        const t = l.trim();
        if (!t.startsWith("|")) break;
        const cells = t.split("|").map((c) => c.trim());
        if (cells.length > 1 && cells[1].startsWith("`") && cells[1].endsWith("`")) {
          rows.push(cells[1].slice(1, -1));
        }
      }
      const miss = kinds.filter((k) => !rows.includes(k));
      if (miss.length) drift.push(f + " 缺 " + miss.join("/"));
    }
    if (drift.length) bad("控件类型表没覆盖代码里的全部类型：" + drift.join(" | "));
    else ok(kinds.length + " 种控件在 README 双版与指南双版的 type 表里全部列出");
  }
}

console.log("");
if (failures.length) {
  console.error("仓库卫生检查未通过（" + failures.length + " 项）：");
  failures.forEach((f) => console.error("  - " + f));
  process.exit(1);
}
console.log("仓库卫生检查全部通过。");
