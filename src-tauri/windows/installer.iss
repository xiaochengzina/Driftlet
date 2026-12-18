; Driftlet — Inno Setup 6 安装脚本
;
; 状态：**第 1 笔，只有骨架**。尚未接进任何工作流——CI 与 Release 仍走 NSIS
; （tauri-cli 2.11.4 的 Windows 目标只有 msi|nsis，Inno 必须自己调 ISCC）。
; 后续笔次补：WebView2 版本地板检测与离线运行时、更新链路的静默参数与退出码、
; 卸载时清数据钩子（对应现在 installer.nsi 的 8 处自定义）。
;
; 路径都相对本文件（src-tauri\windows\）。
;
; 简体中文语言文件不随 Inno 分发（官方包只带 29 个语言，无中文），故 vendored 在
; inno\ChineseSimplified.isl —— 第三方贡献版（头部标注 Inno Setup 6.5.0+，
; 维护者 Zhenghan Yang，来源 jrsoftware/issrc 仓库 main 分支 Files/Languages/）。
; 本机 6.7.3 实测可编译；升级 Inno 时要重新验证兼容性。
;
; 编码口径（本机 ISCC 6.7.3 实测，别"好心"改）：这份 .isl 与上游逐字节相同
; （归一行尾后 sha256 前缀 bf0751fa，21516 字节），而上游自己就**不带 BOM**——
; Inno 6.3+ 对 .isl 一律按 UTF-8 读，随包 29 份官方语言文件（含日/韩/泰/阿拉伯）
; 全是无 BOM UTF-8，补 BOM 只会破坏与上游的哈希对拍。.gitattributes 的 eol=lf
; 会把它归一成 LF，实测无 BOM + LF 照样编得过，也不必为它加行尾例外。
; 本脚本自身同样是无 BOM UTF-8（中文只在注释里），实测可编。

#define MyAppName "Driftlet"
#define MyAppVersion "1.2.9"
#define MyAppPublisher "Driftlet"
#define MyAppId "com.driftlet.app"
#define RepoUrl "https://github.com/xiaochengzina/Driftlet"
; tauri build --no-bundle 的产物（无 dll 需一起装，单文件 exe）
#define ReleaseExe "..\target\release\driftlet.exe"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#RepoUrl}
AppSupportURL={#RepoUrl}/issues
AppUpdatesURL={#RepoUrl}/releases
DefaultDirName={autopf}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; 现代向导（这正是换 Inno 要拿掉的旧观感：NSIS 的许可正文框是 RichEdit20W，
; 实测不走抗锯齿，本地图文全是二值像素）
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; 只出 x64：与现有 NSIS 产物同口径（tauri.conf 的 bundle 也只打 x64）
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 安装模式口径（维护者定案）：保持"装到哪、数据就跟到哪"，**不引入 per-user
; 双模式**——那会改变一部分人的数据落点，等于开一条迁移路径。
; 受保护目录（Program Files 等）由应用自身的 resolve_portable_dir 回退 %APPDATA%。
PrivilegesRequired=admin
UninstallDisplayIcon={app}\driftlet.exe
UninstallDisplayName={#MyAppName}
SetupIconFile=..\icons\icon.ico
OutputDir=..\target\inno
OutputBaseFilename={#MyAppName}_{#MyAppVersion}_x64-setup
; 语言：跟随系统界面语言，允许用户手选
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=auto
LicenseFile=installer-license-en.txt

[Languages]
; 许可页按语言分文件（[Languages] 的 LicenseFile 覆盖 [Setup] 的全局值，
; 官方文档 + 本机 ISCC 实编均已确认支持）
Name: "en"; MessagesFile: "compiler:Default.isl"; LicenseFile: "installer-license-en.txt"
Name: "zh"; MessagesFile: "inno\ChineseSimplified.isl"; LicenseFile: "installer-license-zh.txt"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#ReleaseExe}"; DestDir: "{app}"; Flags: ignoreversion
; .dskin 的文件类型图标（与 tauri.conf 的 resources 同源）
Source: "..\icons\dskin.ico"; DestDir: "{app}"; Flags: ignoreversion
; 内置族皮肤：目标路径必须与 tauri bundle resources 一致（{app}\bundled-skins\<id>），
; 应用侧靠 app.path().resource_dir() 找它们（lib.rs 的 seed_bundled_skins）
Source: "..\..\examples\isles-countdown\*"; DestDir: "{app}\bundled-skins\isles-countdown"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\examples\isles-calendar\*";  DestDir: "{app}\bundled-skins\isles-calendar";  Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\examples\isles-clock\*";     DestDir: "{app}\bundled-skins\isles-clock";     Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\examples\isles-monitor\*";   DestDir: "{app}\bundled-skins\isles-monitor";   Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\examples\isles-weather\*";   DestDir: "{app}\bundled-skins\isles-weather";   Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\..\examples\isles-timer\*";     DestDir: "{app}\bundled-skins\isles-timer";     Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\driftlet.exe"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\driftlet.exe"; Tasks: desktopicon

[Registry]
; ProgID 沿用 tauri 现有产物写下的 "Driftlet Skin Package"（含空格），
; 否则升级机上会同时存在两套关联，双击 .dskin 的归属不确定
Root: HKA; Subkey: "Software\Classes\.dskin"; ValueType: string; ValueName: ""; ValueData: "Driftlet Skin Package"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package"; ValueType: string; ValueName: ""; ValueData: "Driftlet Skin Package"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\dskin.ico"
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\driftlet.exe"" ""%1"""

[Run]
Filename: "{app}\driftlet.exe"; Description: "{cm:LaunchProgram,{#MyAppName}}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; 卸载时清数据（对应 NSIS 的 POSTUNINSTALL 全删）在下一笔与更新链路一起处理，
; 这里先只保证 Inno 自身产物不留存
Type: filesandordirs; Name: "{app}\update"
