; NSIS installer hooks (wired via tauri.conf.json: bundle.windows.nsis.installerHooks).
;
; Point the .dskin file type icon at the bundled dskin.ico instead of the app
; exe icon. The installer creates the association (including a DefaultIcon
; value of "$INSTDIR\Driftlet.exe,0") before NSIS_HOOK_POSTINSTALL runs, so
; this simply overwrites that value. Uninstall needs no registry hook:
; APP_UNASSOCIATE deletes the whole ProgID key.
;
; NOTE: the ProgID below is `bundle.fileAssociations[0].name` from
; tauri.conf.json ("Driftlet Skin Package") — keep the two in sync.
;
; UPDATEFILEASSOC (from FileAssociation.nsh, included by the tauri template
; before this file) calls SHChangeNotify(SHCNE_ASSOCCHANGED) so Explorer
; re-reads the association immediately — without it the icon only appears
; after a manual icon-cache refresh. The template itself never calls it,
; neither on install nor on uninstall, so both hooks must.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr SHCTX "Software\Classes\Driftlet Skin Package\DefaultIcon" "" "$\"$INSTDIR\dskin.ico$\",0"
  !insertmacro UPDATEFILEASSOC
  ; Persist the installer language (HKCU\${MANUPRODUCTKEY}\Installer Language)
  ; exactly as MUI_LANGDLL_DISPLAY would. The uninstaller reads it via
  ; MUI_UNGETLANGUAGE — without it, uninstalling shows a language-selection
  ; dialog because two languages are now bundled and nothing recorded the
  ; install-time choice.
  WriteRegStr HKCU "${MANUPRODUCTKEY}" "Installer Language" $LANGUAGE
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  !insertmacro UPDATEFILEASSOC
  ; Two kinds of leftovers the template never removes:
  ; 1) Everything else under the install root. resolve_portable_dir keeps
  ;    config/skins NEXT TO THE EXE for writable install locations (falling
  ;    back to %APPDATA% for protected ones like Program Files), and the
  ;    updater's download dir sits at $INSTDIR\update (Driftlet-update-setup.exe
  ;    + version marker + .part segments). The template only deletes the files
  ;    it installed itself, then does a non-recursive RMDir on $INSTDIR —
  ;    which fails while ANY of these remain, leaving the whole install
  ;    directory behind (previously the hook deleted only config/skins, so a
  ;    downloaded update package orphaned the entire install root). So the
  ;    hook recursively deletes $INSTDIR itself — files the user dropped
  ;    there are removed too; that is the documented, intended behavior.
  ;    /REBOOTOK sweeps up anything still locked at uninstall time.
  ; 2) Registry keys written at install (${MANUPRODUCTKEY}, and our
  ;    "Installer Language" value).
  ; Remove them unconditionally (idempotent). The stock template gated the
  ; %APPDATA% part behind a "Delete app data" checkbox (default UNCHECKED,
  ; skipped on silent/passive uninstalls) — our custom installer.nsi drops
  ; that checkbox entirely, so this hook is the single deletion path.
  ; NEVER on updates ($UpdateMode = 1): the incoming version keeps the
  ; user's config and skins — and the running update installer itself lives
  ; in $INSTDIR\update, so wiping the root would break the update mid-flight.
  ${If} $UpdateMode <> 1
    RMDir /r /REBOOTOK "$INSTDIR"
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
    SetShellVarContext current
    RmDir /r "$APPDATA\${BUNDLEID}"
    RmDir /r "$LOCALAPPDATA\${BUNDLEID}"
  ${EndIf}
!macroend

; ── 向导字体：改用各语言的平台原生 UI 字体 ────────────────────────────────
;
; NSIS 的界面字体**不在 MUI 里设**（MUI2 没有 MUI_FONT，全量 grep NSIS 的
; Include 与 Contrib/Modern UI 2 都搜不到这个键）。真正生效的地方是**语言文件
; 表头第 7/8 行**（`# Font and size - dash (-) means default` 下面那两行）：
; makensis 编译期读进去，安装运行时据此 CreateFont 应用到对话框与全部控件。
; MUI2 页眉/标题用的 `$(^Font)` 也来自同一处。
;
; 出厂默认值让向导显旧，且两种语言旧的原因不同：
;   English.nlf    → `-` / `-`  ⇒ NSIS 默认（≈Tahoma 8，Win9x 观感）
;   SimpChinese.nlf→ `宋体` / `9` ⇒ 宋点阵感，Windows 11 早就不用它做 UI 字体
; 所以按语言各给平台原生 UI 面：英文 Segoe UI 9、中文 微软雅黑 UI 9
; （**不用一个 Segoe UI 通吃**：它没有中文字形，只能靠 GDI 字体回退，
; 回退到谁是系统配置说了算，不是我们能定的）。
;
; 本文件在 `!include "{{installer_hooks}}"` 处被以**绝对路径**引入，故
; `${__FILEDIR__}` 解析为 src-tauri\windows（实测：FD=<include 文件自身目录>），
; 下面这两个 .nlf 是 NSIS 3.11 出厂语言文件的副本，**只改了表头字体两行**，
; 译文一字未动。升级 NSIS 时要重新对表（译文会随上游更新）。
!define DRIFTLET_LANGDIR "${__FILEDIR__}\langfiles"
