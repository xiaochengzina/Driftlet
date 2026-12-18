Unicode true
ManifestDPIAware true
; Add in `dpiAwareness` `PerMonitorV2` to manifest for Windows 10 1607+ (note this should not affect lower versions since they should be able to ignore this and pick up `dpiAware` `true` set by `ManifestDPIAware true`)
; Currently undocumented on NSIS's website but is in the Docs folder of source tree, see
; https://github.com/kichik/nsis/blob/5fc0b87b819a9eec006df4967d08e522ddd651c9/Docs/src/attributes.but#L286-L300
; https://github.com/tauri-apps/tauri/pull/10106
ManifestDPIAwareness PerMonitorV2

!if "{{compression}}" == "none"
  SetCompress off
!else
  ; Set the compression algorithm. We default to LZMA.
  SetCompressor /SOLID "{{compression}}"
!endif

; Keep above !include to stay ahead of any plugin command
; see https://github.com/tauri-apps/tauri/pull/15422#discussion_r3289239624
{{#if signed_plugins_path}}
!addplugindir "{{signed_plugins_path}}"
{{/if}}

!include MUI2.nsh
!include FileFunc.nsh
!include x64.nsh
!include WordFunc.nsh
!include "utils.nsh"
!include "FileAssociation.nsh"
!include "Win\COM.nsh"
!include "Win\Propkey.nsh"
!include "StrFunc.nsh"
${StrCase}
${StrLoc}

{{#if installer_hooks}}
!include "{{installer_hooks}}"
{{/if}}

!define WEBVIEW2APPGUID "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

!define MANUFACTURER "{{manufacturer}}"
!define PRODUCTNAME "{{product_name}}"
!define VERSION "{{version}}"
!define VERSIONWITHBUILD "{{version_with_build}}"
!define HOMEPAGE "{{homepage}}"
!define INSTALLMODE "{{install_mode}}"
!define LICENSE "{{license}}"
!define INSTALLERICON "{{installer_icon}}"
!define SIDEBARIMAGE "{{sidebar_image}}"
!define HEADERIMAGE "{{header_image}}"
!define UNINSTALLERICON "{{uninstaller_icon}}"
!define UNINSTALLERHEADERIMAGE "{{uninstaller_header_image}}"
!define MAINBINARYNAME "{{main_binary_name}}"
!define MAINBINARYSRCPATH "{{main_binary_path}}"
!define BUNDLEID "{{bundle_id}}"
!define COPYRIGHT "{{copyright}}"
!define OUTFILE "{{out_file}}"
!define ARCH "{{arch}}"
!define ADDITIONALPLUGINSPATH "{{additional_plugins_path}}"
!define ALLOWDOWNGRADES "{{allow_downgrades}}"
!define DISPLAYLANGUAGESELECTOR "{{display_language_selector}}"
!define INSTALLWEBVIEW2MODE "{{install_webview2_mode}}"
!define WEBVIEW2INSTALLERARGS "{{webview2_installer_args}}"
!define WEBVIEW2BOOTSTRAPPERPATH "{{webview2_bootstrapper_path}}"
!define WEBVIEW2INSTALLERPATH "{{webview2_installer_path}}"
!define MINIMUMWEBVIEW2VERSION "{{minimum_webview2_version}}"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCTNAME}"
!define MANUKEY "Software\${MANUFACTURER}"
!define MANUPRODUCTKEY "${MANUKEY}\${PRODUCTNAME}"
!define UNINSTALLERSIGNCOMMAND "{{uninstaller_sign_cmd}}"
!define ESTIMATEDSIZE "{{estimated_size}}"
!define STARTMENUFOLDER "{{start_menu_folder}}"

Var DriftletLicenseFont   ; 许可正文控件的字体句柄（建一次，页面每次显示复用）
Var PassiveMode
Var UpdateMode
Var NoShortcutMode
Var WixMode
Var OldMainBinaryName

Name "${PRODUCTNAME}"
; Driftlet customization: the stock line uses ${COPYRIGHT}, which the
; bundler only fills from a copyright config this project doesn't set -
; an empty branding text makes every installer page fall back to NSIS's
; default "Nullsoft Install System vX.X" in the bottom corner. Show
; product + version instead.
BrandingText "${PRODUCTNAME} ${VERSION}"
OutFile "${OUTFILE}"

; We don't actually use this value as default install path,
; it's just for nsis to append the product name folder in the directory selector
; https://nsis.sourceforge.io/Reference/InstallDir
!define PLACEHOLDER_INSTALL_DIR "placeholder\${PRODUCTNAME}"
InstallDir "${PLACEHOLDER_INSTALL_DIR}"

VIProductVersion "${VERSIONWITHBUILD}"
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME}"
VIAddVersionKey "LegalCopyright" "${COPYRIGHT}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

# additional plugins
!addplugindir "${ADDITIONALPLUGINSPATH}"

; Uninstaller signing command
!if "${UNINSTALLERSIGNCOMMAND}" != ""
  !uninstfinalize '${UNINSTALLERSIGNCOMMAND}'
!endif

; Handle install mode, `perUser`, `perMachine` or `both`
!if "${INSTALLMODE}" == "perMachine"
  RequestExecutionLevel admin
!endif

!if "${INSTALLMODE}" == "currentUser"
  RequestExecutionLevel user
!endif

!if "${INSTALLMODE}" == "both"
  !define MULTIUSER_MUI
  !define MULTIUSER_INSTALLMODE_INSTDIR "${PRODUCTNAME}"
  !define MULTIUSER_INSTALLMODE_COMMANDLINE
  !if "${ARCH}" == "x64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !else if "${ARCH}" == "arm64"
    !define MULTIUSER_USE_PROGRAMFILES64
  !endif
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_KEY "${UNINSTKEY}"
  !define MULTIUSER_INSTALLMODE_DEFAULT_REGISTRY_VALUENAME "CurrentUser"
  !define MULTIUSER_INSTALLMODEPAGE_SHOWUSERNAME
  !define MULTIUSER_INSTALLMODE_FUNCTION RestorePreviousInstallLocation
  !define MULTIUSER_EXECUTIONLEVEL Highest
  !include MultiUser.nsh
!endif

; Installer icon
!if "${INSTALLERICON}" != ""
  !define MUI_ICON "${INSTALLERICON}"
!endif

; Installer sidebar image
!if "${SIDEBARIMAGE}" != ""
  !define MUI_WELCOMEFINISHPAGE_BITMAP "${SIDEBARIMAGE}"
!endif

; Enable header images for installer and uninstaller pages when either image is configured.
!if "${HEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE
!else if "${UNINSTALLERHEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE
!endif

; Installer header image
!if "${HEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE_BITMAP "${HEADERIMAGE}"
!endif

; Uninstaller header image
!if "${UNINSTALLERHEADERIMAGE}" != ""
  !define MUI_HEADERIMAGE_UNBITMAP "${UNINSTALLERHEADERIMAGE}"
!endif

; Uninstaller icon
!if "${UNINSTALLERICON}" != ""
  !define MUI_UNICON "${UNINSTALLERICON}"
!endif

; Define registry key to store installer language
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${MANUPRODUCTKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

; Installer pages, must be ordered as they appear
; 1. Welcome Page
; Driftlet customization: the stock MUI welcome text claims all other apps
; must be closed before installing (to update system files without reboot).
; Not true here — only Driftlet itself is restarted, already covered by the
; appRunning checks — so the text is replaced via MUI_WELCOMEPAGE_TEXT with
; a per-language LangString (defined below, next to `autostart`; forward
; LangString references resolve fine, same as the finish-page label).
!define MUI_WELCOMEPAGE_TEXT "$(driftletWelcomeText)"
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME

; 2. License Page
; Driftlet customization: the stock page is gated on the ${LICENSE} define,
; which has no corresponding config field in @tauri-apps/cli 2.11.4's
; NSISConfig (setting one fails config validation) — so we hardwire our own
; agreement file. makensis compiles with the nsis/<arch> dir as cwd (set by
; tauri-bundler), and the dir depth is constant (nsis/<arch> -> nsis ->
; <profile> -> target -> src-tauri), making this relative path
; profile/arch/machine independent. An upgraded cli that changes the bundler
; layout must re-verify it (same re-sync checkpoint as the other template
; customizations in docs/关键机制.md).
;
; Per-language agreement: the license text is a LangString resolved at page
; display time, so Chinese installers get the pure-Chinese text and everyone
; else the English text (LicenseLangString definitions live right after the
; MUI_LANGUAGE inserts below — forward references resolve fine).
; Driftlet customization: the agreement body never follows the installer font.
; The license text area is a RichEdit built by the NSIS stub (control 1000, see
; MUI2's Pages/License.nsh: `GetDlgItem ... 1000`), and unlike the static
; labels it does NOT inherit the dialog font — it keeps RichEdit's own default
; face (serif Latin + bitmap-looking CJK), which is exactly the mismatch visible
; on the license page after the Segoe UI / 微软雅黑 UI switch. Fix: hand that one
; control the language font explicitly every time the page shows. Same
; `$(^Font)`/`$(^FontSize)` pair MUI2 uses for its own header font, so this
; tracks the .nlf header (see installer-hooks.nsh) instead of hardcoding a face.
Function DriftletLicensePageShow
  ${If} $DriftletLicenseFont == ""
    CreateFont $DriftletLicenseFont "$(^Font)" "$(^FontSize)" "400"
  ${EndIf}
  ; 控件句柄：MUI2 在调我们的 SHOW 之前已经 FindWindow/GetDlgItem 过一次
  ; （Pages/License.nsh:125-128），所以直接复用它的变量——**许可页的父窗口是子对话框
  ; `#32770`，不是 $HWNDPARENT**，按 $HWNDPARENT 取 1000 号会得到空句柄，
  ; 消息静默丢弃（第一版就栽在这里：编译通过、截图不变）。取不到时按同一路径自取。
  StrCpy $R0 "$mui.LicensePage.LicenseText"
  ${If} $R0 == ""
    FindWindow $R3 "#32770" "" $HWNDPARENT
    GetDlgItem $R0 $R3 1000
  ${EndIf}
  ${If} $R0 == ""
    Return
  ${EndIf}
  SendMessage $R0 ${WM_SETFONT} $DriftletLicenseFont 1

  ; 兜底（与 WM_SETFONT 同时发，省得再跑一轮）：RichEdit 里**字符格式优先于控件
  ; 字体**，只发 WM_SETFONT 时某些版本/主题下正文仍按默认面渲染。再发一次
  ; EM_SETCHARFORMAT(0x0444) + SCF_ALL(4)，dwMask = CFM_SIZE(0x1)|CFM_FACE(0x00020000)。
  ; 结构体是 CHARFORMAT2W，本机按 wingdi.h 字段顺序用 ctypes 实测布局：
  ;   cbSize@0 dwMask@4 dwEffects@8 yHeight@12 xOffset@16 crTextColor@20
  ;   bCharSet@24 bPitchAndFamily@25 szFaceName@26(WCHAR[32]) wWeight@90 sSpacing@92
  ;   crBackColor@96（**94..95 是对齐填充，必须显式 &i 2 占位**）… 总 120 字节
  ;   （ANSI 版同序为 88 字节，与公开值一致，可反证该布局正确）
  ; yHeight 单位是缇（twips）= 磅 × 20；bCharSet=1(DEFAULT_CHARSET)；
  ; 掩码未涉及的字段一律显式写 0，不把 System::Alloc 的未初始化内存交给系统读。
  StrCpy $R1 "$(^FontSize)"
  IntOp $R1 $R1 * 20
  System::Alloc 120
  Pop $R2
  System::Call "*$R2(i 120, i 0x00020001, i 0, i $R1, i 0, i 0, b 1, b 0, &w 32 '$(^Font)', h 0, h 0, &i 2, i 0, i 0, i 0, h 0, h 0, b 0, b 0, b 0, b 0, i 0)"
  ; 同一条消息发两次，wParam 不同、各管一半（微软文档：EM_SETCHARFORMAT 的
  ; wParam「如果此参数为零，则设置默认字符格式」，另有 SCF_DEFAULT 同义）：
  ;   wParam = 0        → 设**默认字符格式**：此后灌进来的文本按它排（NSIS 是在
  ;                       页面建好后才把协议文本流进控件，只发 SCF_ALL 会赶在前面）
  ;   wParam = SCF_ALL(4) → 重排**已存在**的文本（页面二次进入、或文本先于回调时就靠它）
  ; 不用 EM_SETDEFAULTCHARFORMAT(0x047B)：本机 SDK 的 richedit.h 里没有该定义
  ; （只到 EM_SETCHARFORMAT = WM_USER+68），发一个无法就地核实的常量不值得，
  ; 文档化的 wParam=0 是同一件事。
  SendMessage $R0 0x0444 0 $R2
  SendMessage $R0 0x0444 4 $R2
  System::Free $R2
FunctionEnd

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW DriftletLicensePageShow
!insertmacro MUI_PAGE_LICENSE $(driftletLicenseData)

; 3. Install mode (if it is set to `both`)
!if "${INSTALLMODE}" == "both"
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !insertmacro MULTIUSER_PAGE_INSTALLMODE
!endif

; 4. Custom page to ask user if he wants to reinstall/uninstall
;    only if a previous installation was detected
Var ReinstallPageCheck
Page custom PageReinstall PageLeaveReinstall
Function PageReinstall
  ; Uninstall previous WiX installation if exists.
  ;
  ; A WiX installer stores the installation info in registry
  ; using a UUID and so we have to loop through all keys under
  ; `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall`
  ; and check if `DisplayName` and `Publisher` keys match ${PRODUCTNAME} and ${MANUFACTURER}
  ;
  ; This has a potential issue that there maybe another installation that matches
  ; our ${PRODUCTNAME} and ${MANUFACTURER} but wasn't installed by our WiX installer,
  ; however, this should be fine since the user will have to confirm the uninstallation
  ; and they can chose to abort it if doesn't make sense.
  StrCpy $0 0
  wix_loop:
    EnumRegKey $1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall" $0
    StrCmp $1 "" wix_loop_done ; Exit loop if there is no more keys to loop on
    IntOp $0 $0 + 1
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "DisplayName"
    ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "Publisher"
    StrCmp "$R0$R1" "${PRODUCTNAME}${MANUFACTURER}" 0 wix_loop
    ReadRegStr $R0 HKLM "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1" "UninstallString"
    ${StrCase} $R1 $R0 "L"
    ${StrLoc} $R0 $R1 "msiexec" ">"
    StrCmp $R0 0 0 wix_loop_done
    StrCpy $WixMode 1
    StrCpy $R6 "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$1"
    Goto compare_version
  wix_loop_done:

  ; Check if there is an existing installation, if not, abort the reinstall page
  ReadRegStr $R0 SHCTX "${UNINSTKEY}" ""
  ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
  ${IfThen} "$R0$R1" == "" ${|} Abort ${|}

  ; Compare this installar version with the existing installation
  ; and modify the messages presented to the user accordingly
  compare_version:
  StrCpy $R4 "$(older)"
  ${If} $WixMode = 1
    ReadRegStr $R0 HKLM "$R6" "DisplayVersion"
  ${Else}
    ReadRegStr $R0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${EndIf}
  ${IfThen} $R0 == "" ${|} StrCpy $R4 "$(unknown)" ${|}

  nsis_tauri_utils::SemverCompare "${VERSION}" $R0
  Pop $R0
  ; Reinstalling the same version
  ${If} $R0 = 0
    ; Driftlet customization: all three strings are our own driftlet*
    ; LangStrings (defined below) — the stock same-version prompt and the
    ; "add or reinstall" label read like translated filler, and the
    ; uninstall label must warn that data will be erased (the POSTUNINSTALL
    ; hook always wipes app data, same as the upgrade branch).
    StrCpy $R1 "$(driftletSameVersionPrompt)"
    StrCpy $R2 "$(driftletReinstallApp)"
    StrCpy $R3 "$(driftletUninstallApp)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(chooseMaintenanceOption)"
  ; Upgrading
  ${ElseIf} $R0 = 1
    StrCpy $R1 "$(driftletUpgradePrompt)"
    ; Driftlet customization: overwrite install is now the first (default)
    ; option; uninstalling first wipes app data, so it is the second option
    ; and says so. The bundled lang-file labels (uninstallBeforeInstalling /
    ; dontUninstall) are bundler output and can't be edited — our own
    ; LangStrings are defined below, next to `autostart`.
    StrCpy $R2 "$(driftletOverwriteInstall)"
    StrCpy $R3 "$(driftletUninstallFirst)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(choowHowToInstall)"
  ; Downgrading
  ${ElseIf} $R0 = -1
    ; Driftlet customization: the two options are swapped/renamed as in the
    ; upgrade branch, and the wordy stock prompt is replaced by our own —
    ; downgrading is genuinely discouraged, so "uninstall first" remains
    ; the recommendation.
    StrCpy $R1 "$(driftletDowngradePrompt)"
    !if "${ALLOWDOWNGRADES}" == "true"
      StrCpy $R2 "$(driftletOverwriteInstall)"
    !else
      StrCpy $R2 "$(driftletOverwriteDowngradeDisabled)"
    !endif
    StrCpy $R3 "$(driftletUninstallFirst)"
    !insertmacro MUI_HEADER_TEXT "$(alreadyInstalled)" "$(choowHowToInstall)"
  ${Else}
    Abort
  ${EndIf}

  ; Skip showing the page if passive
  ;
  ; Note that we don't call this earlier at the begining
  ; of this function because we need to populate some variables
  ; related to current installed version if detected and whether
  ; we are downgrading or not.
  ${If} $PassiveMode = 1
    Call PageLeaveReinstall
  ${Else}
    nsDialogs::Create 1018
    Pop $R4
    ${IfThen} $(^RTL) = 1 ${|} nsDialogs::SetRTL $(^RTL) ${|}

    ${NSD_CreateLabel} 0 0 100% 24u $R1
    Pop $R1

    ${NSD_CreateRadioButton} 30u 50u -30u 8u $R2
    Pop $R2
    ${NSD_OnClick} $R2 PageReinstallUpdateSelection

    ${NSD_CreateRadioButton} 30u 70u -30u 8u $R3
    Pop $R3
    ; Disable the overwrite option (the first radio after the Driftlet swap)
    ; if downgrading and downgrades are disabled, and force the default
    ; selection onto uninstall-first.
    !if "${ALLOWDOWNGRADES}" == "false"
      ${If} $R0 = -1
        EnableWindow $R2 0
        StrCpy $ReinstallPageCheck 2
      ${EndIf}
    !endif
    ${NSD_OnClick} $R3 PageReinstallUpdateSelection

    ; Check the first radio button if this the first time
    ; we enter this page or if the second button wasn't
    ; selected the last time we were on this page
    ${If} $ReinstallPageCheck <> 2
      SendMessage $R2 ${BM_SETCHECK} ${BST_CHECKED} 0
    ${Else}
      SendMessage $R3 ${BM_SETCHECK} ${BST_CHECKED} 0
    ${EndIf}

    ${NSD_SetFocus} $R2
    nsDialogs::Show
  ${EndIf}
FunctionEnd
Function PageReinstallUpdateSelection
  ${NSD_GetState} $R2 $R1
  ${If} $R1 == ${BST_CHECKED}
    StrCpy $ReinstallPageCheck 1
  ${Else}
    StrCpy $ReinstallPageCheck 2
  ${EndIf}
FunctionEnd
Function PageLeaveReinstall
  ${NSD_GetState} $R2 $R1

  ; If migrating from Wix, always uninstall
  ${If} $WixMode = 1
    Goto reinst_uninstall
  ${EndIf}

  ; In update mode, always proceeds without uninstalling
  ${If} $UpdateMode = 1
    Goto reinst_done
  ${EndIf}

  ; $R0 holds whether same(0)/upgrading(1)/downgrading(-1) version
  ; $R1 holds the radio buttons state:
  ;   1 => first choice was selected
  ;   0 => second choice was selected
  ${If} $R0 = 0 ; Same version, proceed
    ${If} $R1 = 1              ; User chose to add/reinstall
      Goto reinst_done
    ${Else}                    ; User chose to uninstall
      Goto reinst_uninstall
    ${EndIf}
  ${ElseIf} $R0 = 1 ; Upgrading
    ${If} $R1 = 1              ; User chose overwrite install (default)
      Goto reinst_done
    ${Else}                    ; User chose to uninstall first (data erased)
      Goto reinst_uninstall
    ${EndIf}
  ${ElseIf} $R0 = -1 ; Downgrading
    ${If} $R1 = 1              ; User chose overwrite install (default)
      Goto reinst_done
    ${Else}                    ; User chose to uninstall first (data erased)
      Goto reinst_uninstall
    ${EndIf}
  ${EndIf}

  reinst_uninstall:
    HideWindow
    ClearErrors

    ${If} $WixMode = 1
      ReadRegStr $R1 HKLM "$R6" "UninstallString"
      ExecWait '$R1' $0
    ${Else}
      ReadRegStr $4 SHCTX "${MANUPRODUCTKEY}" ""
      ReadRegStr $R1 SHCTX "${UNINSTKEY}" "UninstallString"
      ${IfThen} $UpdateMode = 1 ${|} StrCpy $R1 "$R1 /UPDATE" ${|} ; append /UPDATE
      ${IfThen} $PassiveMode = 1 ${|} StrCpy $R1 "$R1 /P" ${|} ; append /P
      StrCpy $R1 "$R1 _?=$4" ; append uninstall directory
      ExecWait '$R1' $0
    ${EndIf}

    BringToFront

    ${IfThen} ${Errors} ${|} StrCpy $0 2 ${|} ; ExecWait failed, set fake exit code

    ${If} $0 <> 0
    ${OrIf} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
      ; User cancelled wix uninstaller? return to select un/reinstall page
      ${If} $WixMode = 1
      ${AndIf} $0 = 1602
        Abort
      ${EndIf}

      ; User cancelled NSIS uninstaller? return to select un/reinstall page
      ${If} $0 = 1
        Abort
      ${EndIf}

      ; Other erros? show generic error message and return to select un/reinstall page
      MessageBox MB_ICONEXCLAMATION "$(unableToUninstall)"
      Abort
    ${EndIf}
  reinst_done:
FunctionEnd

; 5. Choose install directory page
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_DIRECTORY

; 6. Start menu shortcut page
Var AppStartMenuFolder
!if "${STARTMENUFOLDER}" != ""
  !define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
  !define MUI_STARTMENUPAGE_DEFAULTFOLDER "${STARTMENUFOLDER}"
!else
  !define MUI_PAGE_CUSTOMFUNCTION_PRE Skip
!endif
!insertmacro MUI_PAGE_STARTMENU Application $AppStartMenuFolder

; 7. Installation page
!insertmacro MUI_PAGE_INSTFILES

; 8. Finish page
;
; Don't auto jump to finish page after installation page,
; because the installation page has useful info that can be used debug any issues with the installer.
!define MUI_FINISHPAGE_NOAUTOCLOSE
; Use show readme button in the finish page as a button create a desktop shortcut
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateOrUpdateDesktopShortcut
; Show run app after installation.
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunMainBinary
; Driftlet customization: a third finish-page checkbox, "launch at login".
; MUI2 has only two stock checkbox slots (RUN / SHOWREADME, both taken
; above), so this one is hand-created in the page's SHOW callback at
; 120u/130u — 20u below SHOWREADME, the same spacing MUI2's Finish.nsh
; uses between stock checkboxes (TEXT_BOTTOM 85 → RUN 90 → README 110 →
; ours 130). The LEAVE callback mirrors auto-launch's registry behavior so
; the in-app settings toggle observes exactly the state chosen here.
Var AutostartCheckbox
Var AutostartCheckboxState
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishPageShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishPageLeave
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

Function RunMainBinary
  nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" ""
FunctionEnd

; First entry defaults to CHECKED — project decision: autostart is opt-out,
; not opt-in. Re-entries (Back → Next) restore the user's own choice instead.
Function FinishPageShow
  ${If} $AutostartCheckboxState == ""
    StrCpy $AutostartCheckboxState ${BST_CHECKED}
  ${EndIf}
  ${NSD_CreateCheckbox} 120u 130u 195u 10u "$(autostart)"
  Pop $AutostartCheckbox
  SetCtlColors $AutostartCheckbox "${MUI_TEXTCOLOR}" "${MUI_BGCOLOR}"
  SendMessage $AutostartCheckbox ${BM_SETCHECK} $AutostartCheckboxState 0
  ; Same checkbox-text fix MUI applies in high-contrast mode (bug #443)
  !ifndef MUI_FORCECLASSICCONTROLS
  ${If} ${IsHighContrastModeActive}
  !endif
    System::Call 'UXTHEME::SetWindowTheme(p$AutostartCheckbox,w" ",w" ")'
  !ifndef MUI_FORCECLASSICCONTROLS
  ${EndIf}
  !endif
FunctionEnd

; Apply on leave. Checked mirrors auto-launch::enable(): the Run value plus
; the StartupApproved "enabled" binary that Task Manager's Startup tab and
; the app's is_enabled() both read. Unchecked mirrors disable(): delete the
; Run value (idempotent). The value name "driftlet" is
; tauri-plugin-autostart's default app name (package_info().name = the
; crate name); registry value names are case-insensitive, so the stock
; uninstaller's "Driftlet" deletion covers it too.
Function FinishPageLeave
  ${NSD_GetState} $AutostartCheckbox $AutostartCheckboxState
  ${If} $AutostartCheckboxState = ${BST_CHECKED}
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "driftlet" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
    WriteRegBin HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "driftlet" "020000000000000000000000"
  ${Else}
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "driftlet"
  ${EndIf}
FunctionEnd

; Uninstaller Pages
; 1. Confirm uninstall page
; Driftlet customization: the stock template adds a `Delete app data` checkbox
; here (un.ConfirmShow/un.ConfirmLeave, gated on $DeleteAppDataCheckboxState).
; It is removed — app data is ALWAYS deleted on plain uninstall by
; NSIS_HOOK_POSTUNINSTALL (installer-hooks.nsh), which covers strictly more
; than the checkbox did (also $INSTDIR\config / $INSTDIR\skins next to the
; exe, never touched by the checkbox). Updates ($UpdateMode = 1) keep data.
!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!insertmacro MUI_UNPAGE_CONFIRM

; 2. Uninstalling Page
!insertmacro MUI_UNPAGE_INSTFILES

;Languages
{{#each languages}}
!insertmacro MUI_LANGUAGEEX "${DRIFTLET_LANGDIR}" "{{this}}"   ; Driftlet customization: 平台原生 UI 字体（见 installer-hooks.nsh）
{{/each}}
!insertmacro MUI_RESERVEFILE_LANGDLL
{{#each language_files}}
  !include "{{this}}"
{{/each}}

; Driftlet customization: per-language user agreement for the license page
; (referenced as $(driftletLicenseData) by MUI_PAGE_LICENSE above; the
; forward reference resolves at compile time). Chinese -> pure Chinese text,
; every other language -> English text. NOTE: forward slashes on purpose -
; the bundler renders this template with handlebars, and backslash-heavy
; literals are escape-minefields at every layer (JS string -> handlebars ->
; NSIS). NSIS/Windows accept "/" fine. Both files MUST be UTF-8 with BOM
; (without it makensis compiles silently but the runtime decodes as ANSI,
; garbling all Chinese on the license page).
LicenseLangString driftletLicenseData ${LANG_SIMPCHINESE} "../../../../windows/installer-license-zh.txt"
LicenseLangString driftletLicenseData ${LANG_ENGLISH} "../../../../windows/installer-license-en.txt"

; Driftlet customization: finish-page autostart checkbox label (used by
; FinishPageShow above). Worded exactly like the settings-panel toggle
; (i18n.ts settings.autostart) so the two never drift apart.
LangString autostart ${LANG_ENGLISH} "Launch at login"
LangString autostart ${LANG_SIMPCHINESE} "开机自启动"

; Driftlet customization: welcome-page text (referenced by the
; MUI_WELCOMEPAGE_TEXT define above) — replaces the stock paragraph that
; claims all other applications must be closed before installing (this
; installer doesn't need that). The agreement lives on the LICENSE
; page right after this one, so the welcome body is just the click-Next
; nudge - repeating the terms here would be noise.
LangString driftletWelcomeText ${LANG_ENGLISH} "Click Next to continue."
LangString driftletWelcomeText ${LANG_SIMPCHINESE} "点击 [下一步(N)] 继续安装。"

; Driftlet customization: reinstall-page prompts and radio labels (used by
; PageReinstall above; every user-visible string on this page is ours — the
; bundler's stock equivalents read like translated filler). The first
; option always keeps data and is the default; the uninstall option warns
; that data will be erased (the POSTUNINSTALL hook always wipes app data).
; $R4 in the upgrade prompt holds "$(older)"/"$(unknown)" at runtime
; ("旧的"/"未知" in Chinese).
LangString driftletOverwriteInstall ${LANG_ENGLISH} "Install over the current version (keeps your data)"
LangString driftletOverwriteInstall ${LANG_SIMPCHINESE} "覆盖安装（保留现有数据）"
LangString driftletUninstallFirst ${LANG_ENGLISH} "Uninstall the current version first (erases your data)"
LangString driftletUninstallFirst ${LANG_SIMPCHINESE} "先卸载现有版本再安装（数据将被清除）"
LangString driftletUninstallApp ${LANG_ENGLISH} "Uninstall ${PRODUCTNAME} (erases your data)"
LangString driftletUninstallApp ${LANG_SIMPCHINESE} "卸载 ${PRODUCTNAME}（数据将被清除）"
LangString driftletReinstallApp ${LANG_ENGLISH} "Reinstall (keeps your data)"
LangString driftletReinstallApp ${LANG_SIMPCHINESE} "重新安装（保留现有数据）"
LangString driftletSameVersionPrompt ${LANG_ENGLISH} "${PRODUCTNAME} ${VERSION} is already installed. Reinstalling keeps your data; uninstalling erases it. Choose an option and click Next to continue."
LangString driftletSameVersionPrompt ${LANG_SIMPCHINESE} "已安装 ${PRODUCTNAME} ${VERSION}。重新安装会保留现有数据，卸载则会清除全部数据。选择一项操作，点击 [下一步(N)] 继续。"
LangString driftletUpgradePrompt ${LANG_ENGLISH} "An $R4 version of ${PRODUCTNAME} is already installed - installing over it keeps your data. Choose an option and click Next to continue."
LangString driftletUpgradePrompt ${LANG_SIMPCHINESE} "已安装$R4版本的 ${PRODUCTNAME}，覆盖安装即可保留现有数据。选择一项操作，点击 [下一步(N)] 继续。"
; Downgrade: still warns and recommends uninstall-first (the stock
; equivalent was a wordy translation).
LangString driftletDowngradePrompt ${LANG_ENGLISH} "A newer version of ${PRODUCTNAME} is already installed, and downgrading is not recommended. Uninstalling first erases your data. Choose an option and click Next to continue."
LangString driftletDowngradePrompt ${LANG_SIMPCHINESE} "已安装更新版本的 ${PRODUCTNAME}，不推荐降级。建议先卸载现有版本再安装（数据将被清除）。选择一项操作，点击 [下一步(N)] 继续。"
; Only used when ALLOWDOWNGRADES == "false" (currently not the case).
LangString driftletOverwriteDowngradeDisabled ${LANG_ENGLISH} "Install over the current version (uninstall first to downgrade)"
LangString driftletOverwriteDowngradeDisabled ${LANG_SIMPCHINESE} "覆盖安装（降级请先卸载）"

Function .onInit
  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/NS" $NoShortcutMode
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  !if "${DISPLAYLANGUAGESELECTOR}" == "true"
    !insertmacro MUI_LANGDLL_DISPLAY
  !endif

  !insertmacro SetContext

  ${If} $INSTDIR == "${PLACEHOLDER_INSTALL_DIR}"
    ; Set default install location
    !if "${INSTALLMODE}" == "perMachine"
      ${If} ${RunningX64}
        !if "${ARCH}" == "x64"
          StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
        !else if "${ARCH}" == "arm64"
          StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
        !else
          StrCpy $INSTDIR "$PROGRAMFILES\${PRODUCTNAME}"
        !endif
      ${Else}
        StrCpy $INSTDIR "$PROGRAMFILES\${PRODUCTNAME}"
      ${EndIf}
    !else if "${INSTALLMODE}" == "currentUser"
      StrCpy $INSTDIR "$LOCALAPPDATA\${PRODUCTNAME}"
    !endif

    Call RestorePreviousInstallLocation
  ${EndIf}


  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_INIT
  !endif
FunctionEnd


Section EarlyChecks
  ; Abort silent installer if downgrades is disabled
  !if "${ALLOWDOWNGRADES}" == "false"
  ${If} ${Silent}
    ; If downgrading
    ${If} $R0 = -1
      System::Call 'kernel32::AttachConsole(i -1)i.r0'
      ${If} $0 <> 0
        System::Call 'kernel32::GetStdHandle(i -11)i.r0'
        System::call 'kernel32::SetConsoleTextAttribute(i r0, i 0x0004)' ; set red color
        FileWrite $0 "$(silentDowngrades)"
      ${EndIf}
      Abort
    ${EndIf}
  ${EndIf}
  !endif

SectionEnd

Section WebView2
  ; Check if Webview2 is already installed and skip this section
  ${If} ${RunningX64}
    ReadRegStr $4 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${Else}
    ReadRegStr $4 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${EndIf}
  ${If} $4 == ""
    ReadRegStr $4 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
  ${EndIf}

  ${If} $4 == ""
    ; Webview2 installation
    ;
    ; Skip if updating
    ${If} $UpdateMode <> 1
      !if "${INSTALLWEBVIEW2MODE}" == "downloadBootstrapper"
        Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        DetailPrint "$(webview2Downloading)"
        NSISdl::download "https://go.microsoft.com/fwlink/p/?LinkId=2124703" "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Pop $0
        ${If} $0 == "success"
          DetailPrint "$(webview2DownloadSuccess)"
        ${Else}
          DetailPrint "$(webview2DownloadError)"
          Abort "$(webview2AbortError)"
        ${EndIf}
        StrCpy $6 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Goto install_webview2
      !endif

      !if "${INSTALLWEBVIEW2MODE}" == "embedBootstrapper"
        Delete "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        File "/oname=$TEMP\MicrosoftEdgeWebview2Setup.exe" "${WEBVIEW2BOOTSTRAPPERPATH}"
        DetailPrint "$(installingWebview2)"
        StrCpy $6 "$TEMP\MicrosoftEdgeWebview2Setup.exe"
        Goto install_webview2
      !endif

      !if "${INSTALLWEBVIEW2MODE}" == "offlineInstaller"
        Delete "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
        File "/oname=$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe" "${WEBVIEW2INSTALLERPATH}"
        DetailPrint "$(installingWebview2)"
        StrCpy $6 "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
        Goto install_webview2
      !endif

      Goto webview2_done

      install_webview2:
        DetailPrint "$(installingWebview2)"
        ; $6 holds the path to the webview2 installer
        !if "${INSTALLWEBVIEW2MODE}" == "offlineInstaller"
          ; NOTE(driftlet) 自定义⑧：全新装运行时与升级同根因——per-machine
          ; 安装要管理员，非提权安装器 /silent 下必败（且此处失败会 Abort
          ; 终止整个安装）。交互场景一律 runas 弹 UAC（已提权时 runas 不弹
          ; 框、与 ExecWait 等价——不设判定分支，理由见自定义⑦）；静默模式
          ; 保持 ExecWait。引导程序两种模式无此问题（EdgeUpdate 服务代提权），
          ; 不走此分支。
          ${If} ${Silent}
            ExecWait "$6 ${WEBVIEW2INSTALLERARGS} /install" $1
          ${Else}
            ExecShellWait "runas" "$6" "${WEBVIEW2INSTALLERARGS} /install"
            Pop $1
          ${EndIf}
        !else
          ExecWait "$6 ${WEBVIEW2INSTALLERARGS} /install" $1
        !endif
        ; NOTE(driftlet) 自定义⑥：载荷用完即删——三种模式的安装器都解到
        ; %TEMP%（离线运行时 ~130MB，实机反馈装完残留不清），Delete 失败
        ;（占用中）静默跳过，无碍主流程。
        Delete "$6"
        ${If} $1 = 0
          DetailPrint "$(webview2InstallSuccess)"
        ${Else}
          ; NOTE(driftlet) 自定义⑨：载荷报错 ≠ 没装上（实机：EdgeUpdate 被精简的
          ; 机器上首跑报错、二跑直接跳过正常装——本体在、注册步报错）。先复验
          ; pv 再 Abort：pv 在 = 真装上，按成功走。
          ${If} ${RunningX64}
            ReadRegStr $4 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
          ${Else}
            ReadRegStr $4 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
          ${EndIf}
          ${If} $4 == ""
            ReadRegStr $4 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
          ${EndIf}
          ${If} $4 != ""
            DetailPrint "$(webview2InstallSuccess)"
          ${Else}
            DetailPrint "$(webview2InstallError)"
            Abort "$(webview2AbortError)"
          ${EndIf}
        ${EndIf}
      webview2_done:
    ${EndIf}
  ${Else}
    !if "${MINIMUMWEBVIEW2VERSION}" != ""
      ${VersionCompare} "${MINIMUMWEBVIEW2VERSION}" "$4" $R0
      ${If} $R0 = 1
        !if "${INSTALLWEBVIEW2MODE}" == "offlineInstaller"
          ; NOTE(driftlet) 自定义⑤：离线包升级旧运行时也必须用内嵌的离线运行时——
          ; 上游模板的 EdgeUpdate 在线升级在无网络机器上必然失败（实机反馈：
          ; 离线包却尝试在线更新 WebView2）。载荷与参数与安装段同款；失败可
          ; 重试/忽略（忽略 = 旧运行时装机，皮肤降级 + 启动提醒兜着）。
          ; NOTE(driftlet) 自定义⑥：~130MB 载荷跑完即删（成功失败都删，
          ; RETRY 由循环头重新释放；实机反馈残留 %TEMP%）。
          ; NOTE(driftlet) 自定义⑦：交互场景一律经 runas 弹 UAC 提权安装——
          ; Driftlet 默认 per-user 安装（NSIS 非提权），/silent 下离线运行时
          ; 安装器无法自提权升 per-machine 运行时（实机报错 -2147219416 /
          ; 0x80040828）。**不做 IsUserAnAdmin 判定分支**：已提权时 runas
          ; 不再弹框、与 ExecWait 等价，分支只剩误判面（fail-closed 加固曾
          ; 是其补丁，统一后整层拆除）。仅静默模式保留 ExecWait（自动化部署
          ; 不应半路弹 UAC，且静默上下文本多是管理员/SYSTEM）。提权取消或
          ; 仍败 → 回退 EdgeUpdate 在线升级（needsadmin=true 经系统服务自行
          ; 提权，标准包同路径、实机验证可用）→ 仍败才弹窗。
          update_webview_offline:
            DetailPrint "$(installingWebview2)"
            Delete "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
            File "/oname=$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe" "${WEBVIEW2INSTALLERPATH}"
            ${If} ${Silent}
              ExecWait '"$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe" ${WEBVIEW2INSTALLERARGS} /install' $1
            ${Else}
              ExecShellWait "runas" "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe" "${WEBVIEW2INSTALLERARGS} /install"
              Pop $1
            ${EndIf}
            Delete "$TEMP\MicrosoftEdgeWebView2RuntimeInstaller.exe"
            ${If} $1 = 0
              DetailPrint "$(webview2InstallSuccess)"
            ${Else}
              ; NOTE(driftlet) 自定义⑨：载荷报错 ≠ 没装上——EdgeUpdate 被精简的
              ; 机器上载荷能装完运行时本体、仅注册步报错（实机：首跑报 525064、
              ; 二跑直接跳过正常装）。先复验 pv 再判负，免误报与无谓在线回退：
              ; pv 在且 ≥ 地板 = 真装上（按成功走）；否则 $R0=1 走在线回退。
              ${If} ${RunningX64}
                ReadRegStr $4 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
              ${Else}
                ReadRegStr $4 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
              ${EndIf}
              ${If} $4 == ""
                ReadRegStr $4 HKCU "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2APPGUID}" "pv"
              ${EndIf}
              ${If} $4 != ""
                ${VersionCompare} "${MINIMUMWEBVIEW2VERSION}" "$4" $R0
              ${Else}
                StrCpy $R0 1
              ${EndIf}
              ${If} $R0 <> 1
                DetailPrint "$(webview2InstallSuccess)"
              ${Else}
              DetailPrint "$(webview2InstallError)"
              ; 回退 EdgeUpdate 在线升级（注册表定位与标准包分支同序；找不到
              ; EdgeUpdate 时 $1 保留离线失败码，直接进弹窗）。
              ${If} ${RunningX64}
                ReadRegStr $R1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate" "path"
              ${Else}
                ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\EdgeUpdate" "path"
              ${EndIf}
              ${If} $R1 == ""
                ReadRegStr $R1 HKCU "SOFTWARE\Microsoft\EdgeUpdate" "path"
              ${EndIf}
              ${If} $R1 != ""
                ExecWait `"$R1" /install appguid=${WEBVIEW2APPGUID}&needsadmin=true` $1
              ${EndIf}
              ${If} $1 = 0
                DetailPrint "$(webview2InstallSuccess)"
              ${Else}
                MessageBox MB_ICONEXCLAMATION|MB_ABORTRETRYIGNORE "$(webview2InstallError)" IDIGNORE ignore_offline IDRETRY update_webview_offline
                Quit
                ignore_offline:
              ${EndIf}
            ${EndIf}
            ${EndIf}
        !else
        update_webview:
          DetailPrint "$(installingWebview2)"
          ${If} ${RunningX64}
            ReadRegStr $R1 HKLM "SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate" "path"
          ${Else}
            ReadRegStr $R1 HKLM "SOFTWARE\Microsoft\EdgeUpdate" "path"
          ${EndIf}
          ${If} $R1 == ""
            ReadRegStr $R1 HKCU "SOFTWARE\Microsoft\EdgeUpdate" "path"
          ${EndIf}
          ${If} $R1 != ""
            ; Chromium updater docs: https://source.chromium.org/chromium/chromium/src/+/main:docs/updater/user_manual.md
            ; Modified from "HKEY_LOCAL_MACHINE\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\Microsoft EdgeWebView\ModifyPath"
            ExecWait `"$R1" /install appguid=${WEBVIEW2APPGUID}&needsadmin=true` $1
            ${If} $1 = 0
              DetailPrint "$(webview2InstallSuccess)"
            ${Else}
              MessageBox MB_ICONEXCLAMATION|MB_ABORTRETRYIGNORE "$(webview2InstallError)" IDIGNORE ignore IDRETRY update_webview
              Quit
              ignore:
            ${EndIf}
          ${EndIf}
        !endif
      ${EndIf}
    !endif
  ${EndIf}
SectionEnd

Section Install
  SetOutPath $INSTDIR

  !ifmacrodef NSIS_HOOK_PREINSTALL
    !insertmacro NSIS_HOOK_PREINSTALL
  !endif

  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; Copy main executable
  File "${MAINBINARYSRCPATH}"

  ; Copy resources
  {{#each resources_dirs}}
    CreateDirectory "$INSTDIR\\{{this}}"
  {{/each}}
  {{#each resources}}
    File /a "/oname={{this.[1]}}" "{{no-escape @key}}"
  {{/each}}

  ; Copy external binaries
  {{#each binaries}}
    File /a "/oname={{this}}" "{{no-escape @key}}"
  {{/each}}

  ; Create file associations
  {{#each file_associations as |association| ~}}
    {{#each association.ext as |ext| ~}}
       !insertmacro APP_ASSOCIATE "{{ext}}" "{{or association.name ext}}" "{{association-description association.description ext}}" "$INSTDIR\${MAINBINARYNAME}.exe,0" "Open with ${PRODUCTNAME}" "$INSTDIR\${MAINBINARYNAME}.exe $\"%1$\""
    {{/each}}
  {{/each}}

  ; Register deep links
  {{#each deep_link_protocols as |protocol| ~}}
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "URL Protocol" ""
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}" "" "URL:${BUNDLEID} protocol"
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}\DefaultIcon" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\",0"
    WriteRegStr SHCTX "Software\Classes\\{{protocol}}\shell\open\command" "" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
  {{/each}}

  ; Create uninstaller
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; Save $INSTDIR in registry for future installations
  WriteRegStr SHCTX "${MANUPRODUCTKEY}" "" $INSTDIR

  !if "${INSTALLMODE}" == "both"
    ; Save install mode to be selected by default for the next installation such as updating
    ; or when uninstalling
    WriteRegStr SHCTX "${UNINSTKEY}" $MultiUser.InstallMode 1
  !endif

  ; Remove old main binary if it doesn't match new main binary name
  ReadRegStr $OldMainBinaryName SHCTX "${UNINSTKEY}" "MainBinaryName"
  ${If} $OldMainBinaryName != ""
  ${AndIf} $OldMainBinaryName != "${MAINBINARYNAME}.exe"
    Delete "$INSTDIR\$OldMainBinaryName"
  ${EndIf}

  ; Save current MAINBINARYNAME for future updates
  WriteRegStr SHCTX "${UNINSTKEY}" "MainBinaryName" "${MAINBINARYNAME}.exe"

  ; Registry information for add/remove programs
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayIcon" "$\"$INSTDIR\${MAINBINARYNAME}.exe$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr SHCTX "${UNINSTKEY}" "Publisher" "${MANUFACTURER}"
  WriteRegStr SHCTX "${UNINSTKEY}" "InstallLocation" "$\"$INSTDIR$\""
  WriteRegStr SHCTX "${UNINSTKEY}" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoModify" "1"
  WriteRegDWORD SHCTX "${UNINSTKEY}" "NoRepair" "1"

  ${GetSize} "$INSTDIR" "/M=uninstall.exe /S=0K /G=0" $0 $1 $2
  IntOp $0 $0 + ${ESTIMATEDSIZE}
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD SHCTX "${UNINSTKEY}" "EstimatedSize" "$0"

  !if "${HOMEPAGE}" != ""
    WriteRegStr SHCTX "${UNINSTKEY}" "URLInfoAbout" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "URLUpdateInfo" "${HOMEPAGE}"
    WriteRegStr SHCTX "${UNINSTKEY}" "HelpLink" "${HOMEPAGE}"
  !endif

  ; Create start menu shortcut
  !insertmacro MUI_STARTMENU_WRITE_BEGIN Application
    Call CreateOrUpdateStartMenuShortcut
  !insertmacro MUI_STARTMENU_WRITE_END

  ; Create desktop shortcut for silent and passive installers
  ; because finish page will be skipped
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    Call CreateOrUpdateDesktopShortcut
  ${EndIf}

  !ifmacrodef NSIS_HOOK_POSTINSTALL
    !insertmacro NSIS_HOOK_POSTINSTALL
  !endif

  ; Auto close this page for passive mode
  ${If} $PassiveMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function .onInstSuccess
  ; Check for `/R` flag only in silent and passive installers because
  ; GUI installer has a toggle for the user to (re)start the app
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $R0
    ${IfNot} ${Errors}
      ${GetOptions} $CMDLINE "/ARGS" $R0
      nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "$R0"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro SetContext

  !if "${INSTALLMODE}" == "both"
    !insertmacro MULTIUSER_UNINIT
  !endif

  !insertmacro MUI_UNGETLANGUAGE

  ${GetOptions} $CMDLINE "/P" $PassiveMode
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}

  ${GetOptions} $CMDLINE "/UPDATE" $UpdateMode
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
FunctionEnd

Section Uninstall

  !ifmacrodef NSIS_HOOK_PREUNINSTALL
    !insertmacro NSIS_HOOK_PREUNINSTALL
  !endif

  !insertmacro CheckIfAppIsRunning "${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; Delete the app directory and its content from disk
  ; Copy main executable
  Delete "$INSTDIR\${MAINBINARYNAME}.exe"

  ; Delete resources
  {{#each resources}}
    Delete "$INSTDIR\\{{this.[1]}}"
  {{/each}}

  ; Delete external binaries
  {{#each binaries}}
    Delete "$INSTDIR\\{{this}}"
  {{/each}}

  ; Delete app associations
  {{#each file_associations as |association| ~}}
    {{#each association.ext as |ext| ~}}
      !insertmacro APP_UNASSOCIATE "{{ext}}" "{{or association.name ext}}"
    {{/each}}
  {{/each}}

  ; Delete deep links
  {{#each deep_link_protocols as |protocol| ~}}
    ReadRegStr $R7 SHCTX "Software\Classes\\{{protocol}}\shell\open\command" ""
    ${If} $R7 == "$\"$INSTDIR\${MAINBINARYNAME}.exe$\" $\"%1$\""
      DeleteRegKey SHCTX "Software\Classes\\{{protocol}}"
    ${EndIf}
  {{/each}}


  ; Delete uninstaller
  Delete "$INSTDIR\uninstall.exe"

  {{#each resources_ancestors}}
  RMDir /REBOOTOK "$INSTDIR\\{{this}}"
  {{/each}}
  RMDir "$INSTDIR"

  ; Remove shortcuts if not updating
  ${If} $UpdateMode <> 1
    !insertmacro DeleteAppUserModelId

    ; Remove start menu shortcut
    !insertmacro MUI_STARTMENU_GETFOLDER Application $AppStartMenuFolder
    !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
      RMDir "$SMPROGRAMS\$AppStartMenuFolder"
    ${EndIf}
    !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      Delete "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndIf}

    ; Remove desktop shortcuts
    !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Pop $0
    ${If} $0 = 1
      !insertmacro UnpinShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
      Delete "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; Remove registry information for add/remove programs
  !if "${INSTALLMODE}" == "both"
    DeleteRegKey SHCTX "${UNINSTKEY}"
  !else if "${INSTALLMODE}" == "perMachine"
    DeleteRegKey HKLM "${UNINSTKEY}"
  !else
    DeleteRegKey HKCU "${UNINSTKEY}"
  !endif

  ; Removes the Autostart entry for ${PRODUCTNAME} from the HKCU Run key if it exists.
  ; This ensures the program does not launch automatically after uninstallation if it exists.
  ; If it doesn't exist, it does nothing.
  ; We do this when not updating (to preserve the registry value on updates)
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    ; 安装期 FinishPageLeave 同步写过 StartupApproved 的启用位——一并删掉，
    ; 否则任务管理器「启动」页留一条没有 Run 值对应的过期记录（审查 工-8）
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "driftlet"
  ${EndIf}

  ; App data deletion moved to NSIS_HOOK_POSTUNINSTALL (unconditional on
  ; plain uninstall, skipped on updates) — see installer-hooks.nsh. The
  ; stock template gated it on the removed `Delete app data` checkbox.

  !ifmacrodef NSIS_HOOK_POSTUNINSTALL
    !insertmacro NSIS_HOOK_POSTUNINSTALL
  !endif

  ; Auto close if passive mode or updating
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd

Function RestorePreviousInstallLocation
  ReadRegStr $4 SHCTX "${MANUPRODUCTKEY}" ""
  StrCmp $4 "" +2 0
    StrCpy $INSTDIR $4
FunctionEnd

Function Skip
  Abort
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd
Function un.SkipIfPassive
  ${IfThen} $PassiveMode = 1  ${|} Abort ${|}
FunctionEnd

Function CreateOrUpdateStartMenuShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  StrCpy $R0 0

  !insertmacro IsShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  !insertmacro IsShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $R0 1
  ${EndIf}

  ${If} $R0 = 1
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  !if "${STARTMENUFOLDER}" != ""
    CreateDirectory "$SMPROGRAMS\$AppStartMenuFolder"
    CreateShortcut "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\$AppStartMenuFolder\${PRODUCTNAME}.lnk"
  !else
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
  !endif
FunctionEnd

Function CreateOrUpdateDesktopShortcut
  ; We used to use product name as MAINBINARYNAME
  ; migrate old shortcuts to target the new MAINBINARYNAME
  !insertmacro IsShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\$OldMainBinaryName"
  Pop $0
  ${If} $0 = 1
    !insertmacro SetShortcutTarget "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    Return
  ${EndIf}

  ; Skip creating shortcut if in update mode or no shortcut mode
  ; but always create if migrating from wix
  ${If} $WixMode = 0
    ${If} $UpdateMode = 1
    ${OrIf} $NoShortcutMode = 1
      Return
    ${EndIf}
  ${EndIf}

  CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
  !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
FunctionEnd
