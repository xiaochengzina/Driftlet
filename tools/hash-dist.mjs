// 给 src-tauri/build.rs 写前端内容指纹。
//
// 为什么需要：tauri-build 只对 tauri.conf.json / capabilities / bundle resources 发
// cargo:rerun-if-changed，不管前端产物目录。若 build.rs 直接盯 ../dist，就会踩到
// cargo 的另一个行为——它比的是**目录自身的 mtime**，而 vite build 每次都会重写
// dist（emptyOutDir 删了再建），于是每次 `npm run tauri build` 都强制重编整个
// app crate（本机实测多花约 3 分钟），哪怕前端一个字节都没变。
//
// 所以改成：由前端构建这一步算出 dist 的**内容**指纹，只在内容真的变了时才重写
// 指纹文件；build.rs 盯这个文件。mtime 变了但内容没变 → 指纹不变 → 不重编；
// 前端真改了 → 指纹变 → 构建脚本重跑 → 资源重新嵌入。
//
// 用法：作为 package.json 的 build 脚本尾巴（vite build && node tools/hash-dist.mjs），
// 不要单独手跑在 vite 之前。
import { createHash } from "node:crypto";
import { readdirSync, readFileSync, statSync, existsSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const distDir = join(root, "dist");
const stampFile = join(root, "src-tauri", ".dist-fingerprint");

if (!existsSync(distDir)) {
  console.error("hash-dist: dist/ 不存在——先跑 vite build（本脚本挂在它的 build 脚本尾巴上）");
  process.exit(1);
}

function walk(dir) {
  const out = [];
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    if (statSync(full).isDirectory()) out.push(...walk(full));
    else out.push(full);
  }
  return out;
}

// 路径用正斜杠归一（跨机器/跨 checkout 稳定），内容逐个 sha256，再整体哈希
const h = createHash("sha256");
for (const file of walk(distDir).sort()) {
  h.update(relative(distDir, file).split(sep).join("/"));
  h.update("\0");
  h.update(createHash("sha256").update(readFileSync(file)).digest());
  h.update("\0");
}
const digest = h.digest("hex");

const current = existsSync(stampFile) ? readFileSync(stampFile, "utf8").trim() : null;
if (current === digest) {
  // 关键：不写文件 → mtime 不变 → cargo 认为依赖没变 → 不重跑构建脚本
  console.log("hash-dist: dist 内容未变，指纹保持 " + digest.slice(0, 16) + "…");
} else {
  mkdirSync(dirname(stampFile), { recursive: true });
  writeFileSync(stampFile, digest + "\n", "utf8");
  console.log(
    "hash-dist: 指纹已更新 " +
      (current ? current.slice(0, 16) + "…" : "(无)") +
      " -> " + digest.slice(0, 16) + "…",
  );
}
