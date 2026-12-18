fn main() {
    // **必须让构建脚本盯住前端产物**：tauri-build 只对 tauri.conf.json /
    // capabilities / bundle resources 发 cargo:rerun-if-changed，不管前端产物目录
    // （实测 target/release/build/driftlet-*/output 的 directive 列表里没有 dist）。
    // 于是改了 src/js 并重新 vite build 之后，`cargo build --release` 认为一切
    // 未变、直接复用上次产物，链接进去的还是旧的压缩资源——前端静默发旧、全程
    // 无报错（2026-12-18 实机撞中：步进器改动装到机器上不生效，exe 内嵌 chunk 名
    // 与 dist/assets 对不上）。
    //
    // 盯的文件是**内容指纹**而不是 ../dist 目录，因为 cargo 比的是给定路径自身的
    // mtime：vite build 每次都清空重建 dist，盯目录会让每次 `cargo build` /
    // `cargo test` 都白重编 app crate（实测 187s）。指纹由前端构建这一步写
    // （package.json 的 build = vite build && node tools/hash-dist.mjs），只在
    // dist 内容真变了才更新 mtime。实测两个方向都对：
    //   dist 内容变 → 指纹变 → cargo 重编（187s）；
    //   内容没变（哪怕 vite 重跑过）→ 指纹不动 → cargo 跳过（0.7s）。
    // 注意别指望它省 `npm run tauri build` 的时间：那条路径下 tauri CLI 每次都会
    // 让 app crate 重编（实测 build.rs 根本不重跑，194s 是 crate 自身的编译链接），
    // 与这条 directive 无关——加它只为正确性，不为提速。
    println!("cargo:rerun-if-changed=.dist-fingerprint");

    // app 清单改由下面的 compile_for_everything 统一嵌入，这里必须让 tauri 的
    // winres 资源不再带 RT_MANIFEST——否则 bins 会吃到两份 MANIFEST/1
    // （CVTRES CVT1100「资源重复」，LNK1123）。
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest()),
    )
    .expect("tauri_build failed");

    // comctl32 v6 激活上下文（内容与 tauri 默认 app manifest 相同）。不能只靠
    // tauri_build 内嵌：它只发 rustc-link-arg-bins 覆盖 bins，而 cargo test
    // 的 lib 单元测试二进制没有清单，进程无 v6 激活上下文时 vendored
    // tauri-runtime-wry 消息框静态导入的 TaskDialogIndirect 会解析到
    // System32 的 comctl32 v5（无该导出），加载期即 0xc0000139 起不来。
    // compile_for_everything 发 plain rustc-link-arg，覆盖 lib 测试二进制；
    // rustc-link-arg-tests 只认 tests/ 集成测试目标（本 crate 没有，勿用）。
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile_for_everything("windows/app-manifest.rc", embed_resource::NONE)
            .manifest_optional()
            .unwrap();
    }
}
