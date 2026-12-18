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
  ; skipped on silent/passive uninstalls) — our custom installer.nsi drops that
  ; checkbox; the choice now comes from un.DriftletAskKeepData (a Yes/No box
  ; asked at the top of the Uninstall section, default Yes = erase) which sets
  ; $DriftletKeepData. Silent / passive / update runs never ask, so they keep
  ; the historical behaviour: erase.
  ; NEVER on updates ($UpdateMode = 1): the incoming version keeps the
  ; user's config and skins — and the running update installer itself lives
  ; in $INSTDIR\update, so wiping the root would break the update mid-flight.
  ${If} $UpdateMode <> 1
    ${If} $DriftletKeepData = 1
      ; 保留数据：只清非用户内容。$INSTDIR\update 是更新下载目录
      ; （Driftlet-update-setup.exe + 版本标记 + .part 分段），不是用户数据；
      ; config/skins 留在 exe 旁，两个 AppData 根（含 WebView2 的 EBWebView）
      ; 也一并保留，之后重新安装可直接复用。最后试一次非递归 RMDir：目录空了
      ; 就顺手收掉壳，没空（正常情况就是没空）则静默失败，无碍。
      RMDir /r "$INSTDIR\update"
      RMDir "$INSTDIR"
    ${Else}
      RMDir /r /REBOOTOK "$INSTDIR"
    ${EndIf}
    ; 注册表两条分支都删：里面只有安装位置与安装期语言，不含用户内容，留着
    ; 反而会让下一次安装的"恢复上次安装位置"指到一个已不存在的目录。
    DeleteRegValue HKCU "${MANUPRODUCTKEY}" "Installer Language"
    DeleteRegKey SHCTX "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty SHCTX "${MANUKEY}"
    DeleteRegKey /ifempty HKCU "${MANUPRODUCTKEY}"
    DeleteRegKey /ifempty HKCU "${MANUKEY}"
    ${If} $DriftletKeepData <> 1
      SetShellVarContext current
      RmDir /r "$APPDATA\${BUNDLEID}"
      RmDir /r "$LOCALAPPDATA\${BUNDLEID}"
    ${EndIf}
  ${EndIf}
!macroend
