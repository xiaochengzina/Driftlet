// 一次性转换器：给剩余文件加 @ts-check，并把
//   recv.querySelector('lit')  →  $('lit', recv)
//   recv.querySelectorAll('lit') →  $$('lit', recv)
// 只处理「接收者是简单表达式 + 参数是单行字符串字面量」的安全形态，
// 其余一律跳过并报告，交给人逐处判断（绝不猜类型）。跑完即删。
const fs = require("fs");
const path = require("path");
const DIR = "D:/Dev/Driftlet/src/js";
const files = ["about.js","api.js","app.js","focus.js","install-wizard.js","layouts.js","log.js","settings.js","skin-editor.js","skin-list.js","toast.js","update-check.js"];

const SIMPLE = /^[A-Za-z_$][\w$.]*(\?\.[\w$]+)*$/;   // identifier / member / optional chain
const report = [];

for (const f of files) {
  const p = path.join(DIR, f);
  let src = fs.readFileSync(p, "utf8");
  if (!src.startsWith("// @ts-check")) src = "// @ts-check\n" + src;

  let usedDollar = false, usedDollars = false, skipped = 0;

  // 单次替换扫描：手工找括号，避免正则吃掉嵌套
  const out = [];
  let i = 0;
  while (i < src.length) {
    const mAll = /\.querySelectorAll\(/.exec(src.slice(i, i + 22));
    const mOne = /\.querySelector\(/.exec(src.slice(i, i + 20));
    const m = mAll && (!mOne || mAll.index <= mOne.index) ? { kind: "all", at: i + mAll.index, len: mAll[0].length }
              : mOne ? { kind: "one", at: i + mOne.index, len: mOne[0].length } : null;
    if (!m) { out.push(src.slice(i)); break; }
    out.push(src.slice(i, m.at));
    // 回溯接收者
    let head = out.join("");
    const recvMatch = /([A-Za-z_$][\w$.]*(?:\?\.[\w$]+)*)\s*$/.exec(head);
    const recv = recvMatch ? recvMatch[1] : null;
    let after = head.slice(0, recvMatch ? recvMatch.index : head.length);
    // 参数：读到一个闭合引号，再要求紧跟 ')'
    let j = m.at + m.len;
    const q = src[j];
    if (!recv || !SIMPLE.test(recv) || !"'\"`".includes(q)) {
      skipped++;
      out.push(head.slice(after.length));
      i = m.at + m.len;
      continue;
    }
    let k = j + 1;
    while (k < src.length && src[k] !== q) { if (src[k] === "\\") k++; k++; }
    if (k >= src.length) { skipped++; out.push(head.slice(after.length)); i = m.at + m.len; continue; }
    const lit = src.slice(j, k + 1);
    let close = k + 1;
    // 允许 querySelectorAll 后面紧跟 .map/.forEach/.length 等——只需闭合括号
    if (src[close] !== ")") {
      skipped++;
      out.push(head.slice(after.length));
      i = m.at + m.len;
      continue;
    }
    const fn = m.kind === "all" ? "$$" : "$";
    if (m.kind === "all") usedDollars = true; else usedDollar = true;
    const recvArg = recv === "document" ? "" : `, ${recv}`;
    out.push(after + `${fn}(${lit}${recvArg})`);
    i = close + 1;
  }
  src = out.join("");

  const need = [usedDollar ? "$" : null, usedDollars ? "$$" : null].filter(Boolean);
  if (need.length) {
    const hasDom = /import\s*\{([^}]*)\}\s*from\s*['"]\.\/dom\.js['"]/.exec(src);
    if (hasDom) {
      const cur = hasDom[1].split(",").map((s) => s.trim()).filter(Boolean);
      const add = need.filter((n) => !cur.includes(n));
      if (add.length) {
        src = src.replace(hasDom[0], `import { ${[...cur, ...add].join(", ")} } from './dom.js'`);
      }
    } else {
      src = src.replace(/^/, `import { ${need.join(", ")} } from './dom.js';\n`);
    }
  }
  fs.writeFileSync(p, src);
  report.push(`${f.padEnd(18)} $=${usedDollar} $$=${usedDollars} 跳过=${skipped}`);
}
console.log(report.join("\n"));
