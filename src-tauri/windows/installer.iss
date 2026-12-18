; Driftlet — Inno Setup 6 安装脚本
;
; 状态：**第 4 笔**——骨架 + WebView2 闸门（标准/离线两档）+ 安装档位对齐 NSIS 的
; per-user 现状 + 卸载清数据与关联刷新。尚未接进任何工作流——CI 与 Release 仍走
; NSIS（tauri-cli 2.11.4 的 Windows 目标只有 msi|nsis，Inno 必须自己调 ISCC）。
; 离线档只做了"能编 + 非法档位被闸住"，真机链路待微软离线运行时到手后验
; （本机 go.microsoft.com 当时整站不通）：runas 提权臂、~205MB 载荷的实际压缩
; 开销（现在写死 lzma2/max，对已压缩的运行时包大概率是白烧 CI 分钟）都要现测。
; 后续笔次补：接进构建脚本与 CI；NSIS→Inno 的存量迁移——两者卸载键不同
; （NSIS 写 Uninstall\Driftlet，Inno 写 Uninstall\com.driftlet.app_is1），直接装上
; 去的机器会并存两条卸载入口并留着旧的 unins000.exe，要定处理方式。
; 更新链路的静默调用（若将来改成无人值守）必须带 /SUPPRESSMSGBOXES，理由见
; [Code] 段头：实测不带时 /VERYSILENT 下 [Code] 的对话框会真弹并阻塞到有人点。
;
; 路径都相对本文件（src-tauri\windows\）。
;
; 简体中文语言文件不随 Inno 分发（官方包只带 29 个语言，无中文），故 vendored 在
; inno\ChineseSimplified.isl —— 第三方贡献版（头部标注 Inno Setup 6.5.0+，
; 维护者 Zhenghan Yang，来源 jrsoftware/issrc 仓库 main 分支 Files/Languages/）。
; 本机 6.7.3 实测可编译；升级 Inno 时要重新验证兼容性。
; 已对过的另一档：GitHub windows-latest runner 是 **6.7.1**（job 日志里的
; "Compiler engine version"），同一份脚本 + 同一份 .isl 在 2026-12-18 首跑即编过
; （ci.yml 的 Inno script compiles 闸），runner 上 ISCC 落在
; C:\Program Files (x86)\Inno Setup 6\ISCC.exe。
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
; tauri build --no-bundle 的产物（无 dll 需一起装，单文件 exe）。
; #ifndef 是给 CI 的纯语法闸留的口子：ci.yml 不编 release 二进制（那要十几分钟），
; 用 /DReleaseExe=<一个占位文件> 只验 ISPP + [Code] 能否编过，不产出可安装包。
#ifndef ReleaseExe
  #define ReleaseExe "..\target\release\driftlet.exe"
#endif

; --- WebView2 闸门参数（#ifndef 便于用 ISCC /D 覆盖做分支测试）---
; 地板版本 = tauri 渲染进 installer.nsi 的 MINIMUMWEBVIEW2VERSION 实测值
; （target/release/nsis/x64/installer.nsi:60），两条产品线必须同口径。
#ifndef WV2Floor
  #define WV2Floor "111.0.0.0"
#endif
; 载荷档位二选一，对齐 tauri 的 install_webview2_mode：
;   bootstrapper = 标准包，内嵌微软在线引导程序。**已 vendored 在
;                  inno\MicrosoftEdgeWebview2Setup.exe**（1,993,952 字节，
;                  sha256 前缀 aa0d34bc，Authenticode 验签 Valid /
;                  CN=Microsoft Corporation，product 1.3.327.25；来源
;                  https://go.microsoft.com/fwlink/p/?LinkId=2124703，2026-12-18 取）。
;                  入库而不是打包时现拉，是因为这台机器当天实测 go.microsoft.com
;                  整段不通（443 与 80 都不通，只有文件主机 msedge.sf.dl.delivery
;                  .mp.microsoft.com 活着）——跳转器一挂，标准包就打不出来了。
;                  运行时仍由引导程序联网拉，档位语义不变。
;   offline      = 离线包，内嵌完整 EverGreen 运行时安装器（实测 212,745,424
;                  字节 = 202.9MB，同样微软验签），不入库，构建时取到
;                  ..\target\wv2\（CI 与本机 tauri 缓存里都有现成的）。
; 标准包选内嵌引导而不是安装时下载：Inno 的下载要另接 TDownloadWizardPage，
; 且微软 fwlink 指向的版本会变、钉不住哈希。实测代价：同一份脚本，不内嵌
; 6,543,412 字节 → 内嵌 8,415,966 字节（+1,872,554）。
#ifndef WV2Mode
  #define WV2Mode "bootstrapper"
#endif
#if WV2Mode == "offline"
  #define WV2PayloadName "MicrosoftEdgeWebView2RuntimeInstallerX64.exe"
  #define WV2Payload "..\target\wv2\" + WV2PayloadName
  #define WV2Offline "True"
#elif WV2Mode == "bootstrapper"
  #define WV2PayloadName "MicrosoftEdgeWebview2Setup.exe"
  #define WV2Payload "inno\" + WV2PayloadName
  #define WV2Offline "False"
#else
  #error WV2Mode 只能是 bootstrapper 或 offline
#endif
#define WV2PayloadAbs AddBackslash(SourcePath) + WV2Payload
#if FileExists(WV2PayloadAbs) == False
  #error WebView2 载荷不存在；标准档应随仓库带 inno\MicrosoftEdgeWebview2Setup.exe，离线档先跑 tools\fetch-wv2.ps1 -Offline
#endif

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#RepoUrl}
AppSupportURL={#RepoUrl}/issues
AppUpdatesURL={#RepoUrl}/releases
DefaultDirName={localappdata}\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; 现代向导（这正是换 Inno 要拿掉的旧观感：NSIS 的许可正文框是 RichEdit20W，
; 实测不走抗锯齿，本地图文全是二值像素）
WizardStyle=modern
; 压缩档可按 /DWV2Compression= 覆盖（Inno 的压缩只能全局设，[Files] 没有
; Compression 参数，实测报 "Unrecognized parameter name"）。
; 离线档 203MB 载荷本机实测四档：lzma2/max 219,180,686 / 15s，lzma2 同值同速，
; lzma2/fast 220,248,215 / 11s（反而更大），none 233,492,547 / 2s。
; 也就是说"已压缩的载荷再压纯属白烧"这个直觉是错的：载荷本身确实涨 3.0%
; （212,745,424 → 219,180,686），但应用本体与内置皮肤省下的更多，
; lzma2/max 既是最小的、代价也只有 15 秒，两档都保持默认。
#ifndef WV2Compression
  #define WV2Compression "lzma2/max"
#endif
Compression={#WV2Compression}
SolidCompression=yes
; 只出 x64：与现有 NSIS 产物同口径（tauri.conf 的 bundle 也只打 x64）
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; 安装模式口径（维护者定案 A）：保持"装到哪、数据就跟到哪"，**不引入
; per-machine/per-user 双模式**——那会改变一部分人的数据落点，等于开一条迁移路径。
; 档位不是随手选的，对齐现有 NSIS 产物：tauri.conf 没写 installMode，渲染出的
; installer.nsi 里 INSTALLMODE="currentUser"（:40）→ RequestExecutionLevel user
; （:111）→ 默认落点 $LOCALAPPDATA\Driftlet（:678）。
; 若这里写 admin + {autopf}，exe 落在 Program Files，而 lib.rs:855 对受保护根
; **不探针直接回退 %APPDATA%**（提权态探针会误判可写，2026-09 审查 F1），老用户
; 升级后皮肤与设置集体"消失"——数据还在盘上，只是换了根。
; 非提权安装也让 WebView2 离线运行时的 runas 提权分支成为必需（见 [Code] 的离线臂）。
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\driftlet.exe
UninstallDisplayName={#MyAppName}
; 应用占用：Rust 侧 install_update 是无参拉起安装包再 graceful_exit（commands.rs:3259），
; 靠 NSIS 的 CheckIfAppIsRunning 等进程退掉才能覆盖 exe。Inno 走重启管理器；
; 应用没有注册 Win32 互斥体（全仓只有 std::sync::Mutex，grep 实证），所以不设
; AppMutex，交给 CloseApplications 按被占文件识别并请求关闭。
; RestartApplications=no：今天也没有"装完自动拉回应用"的行为，完成页勾选框才启动。
CloseApplications=yes
RestartApplications=no
SetupIconFile=..\icons\icon.ico
OutputDir=..\target\inno
; 两档产物名必须分开：CI 会连着编两次，同名会把先编的那份盖掉（本机实测就盖了）。
; 离线档后缀对齐 tools/rename-offline-installer.mjs 既有约定 -setup-offline.exe。
; InnoOutName 是给 ci.yml 的纯语法闸留的覆盖口子（不覆盖真包）。
; **不要把 {#MyAppName} 套进另一个 #define 再代入**：实测那样不会递归展开，
; ISCC 会编出一个字面名叫 {#MyAppName}_{#MyAppVersion}_x64-setup.exe 的文件。
#ifdef InnoOutName
OutputBaseFilename={#InnoOutName}
#else
  #if WV2Mode == "offline"
OutputBaseFilename={#MyAppName}_{#MyAppVersion}_x64-setup-offline
  #else
OutputBaseFilename={#MyAppName}_{#MyAppVersion}_x64-setup
  #endif
#endif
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
; 桌面快捷方式不用 {cm:CreateDesktopIcon}：中文语言包里那条是
; "创建桌面快捷方式(&D)"，助记键在「准备安装」页会渲染成尾部的 (D)。
; 这里换成自写的无助记键文案，措辞其余部分与语言包一致。
Name: "desktopicon"; Description: "{cm:TaskDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
; 开机启动 = NSIS 自定义②（完成页那个默认勾选的复选框）。Inno 的完成页只渲染
; [Run] 的 postinstall 复选框，没有原生自定义项，所以这条落在「选择附加任务」页，
; 语义与默认态一致、位置不同（维护者定案：就不折腾完成页）。
; 默认勾选是 Inno 的缺省（不写 unchecked 即勾选）。
; GroupDescription 不能省：没有分组的任务在「准备安装」页会顶格显示，和
; 缩进在组下的桌面快捷方式排不齐，看着像个没有子项的组标题。
Name: "autostart"; Description: "{cm:TaskAutostart}"; GroupDescription: "{cm:TaskGroupStartup}"

[CustomMessages]
; [Code] 里给用户的文案（Inno 没有 NSIS 的 DetailPrint，进度只进 /LOG；
; 这些串只在真出问题时以对话框出现，所以只写必要的四条）
en.Wv2Busy=Checking Microsoft Edge WebView2
zh.Wv2Busy=正在检查 Microsoft Edge WebView2
en.Wv2Installing=Installing Microsoft Edge WebView2
zh.Wv2Installing=正在安装 Microsoft Edge WebView2
en.Wv2FailNew=Microsoft Edge WebView2 could not be installed. Driftlet needs it to run, so setup has stopped. Install the runtime and run this setup again.
zh.Wv2FailNew=无法安装 Microsoft Edge WebView2。Driftlet 需要它才能运行，安装已停止。请先自行安装运行时，再重新运行本安装程序。
en.Wv2FailOld=Microsoft Edge WebView2 is still older than the required version
zh.Wv2FailOld=Microsoft Edge WebView2 仍低于要求的版本
; 措辞直接沿用 NSIS 的 LangString autostart，两种语言一字未改，
; 老用户升级后看到的是同一条勾选
en.TaskAutostart=Launch at login
zh.TaskAutostart=开机自启动
; 桌面快捷方式的自写版：去掉语言包 CreateDesktopIcon 里的 (&D) 助记键
; （它在「准备安装」页会渲染成尾部的 (D)），其余措辞照抄语言包
en.TaskDesktopIcon=Create a desktop shortcut
zh.TaskDesktopIcon=创建桌面快捷方式
; 分组头：措辞与标点都跟语言包的 AdditionalIcons 同形（zh 带全角冒号）
en.TaskGroupStartup=Startup options:
zh.TaskGroupStartup=启动选项：
; 卸载时在删除开始前问一次（默认按钮 = 是 = 连数据一起删）
en.UninstDeleteDataQ=Also delete all data (settings, skins and layout presets)?%n%nChoosing No keeps these files in the install folder and in AppData.
zh.UninstDeleteDataQ=是否同时删除所有数据（配置、皮肤、布局方案）？%n%n选择「否」将保留安装目录与 AppData 下的这些文件。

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
; WebView2 载荷：dontcopy = 不落到 {app}，只在 [Code] 里按需解到 {tmp}，
; 安装结束由 Inno 连 {tmp} 一起删（对齐 NSIS 自定义⑥「载荷用完即删」）
Source: "{#WV2Payload}"; Flags: dontcopy

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\driftlet.exe"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\driftlet.exe"; Tasks: desktopicon

[Registry]
; ProgID 沿用 tauri 现有产物写下的 "Driftlet Skin Package"（含空格），
; 否则升级机上会同时存在两套关联，双击 .dskin 的归属不确定
;
; 非提权安装下 HKA 的实际落点已实测（测试副本用 .dskintest + 独立 ProgID 跑完整
; 装/卸一轮）：Administrative install mode: No → 键全落在 HKCU\Software\Classes，
; HKLM 侧不产生任何东西，与 NSIS 的 per-user 产物同根。
; 卸载用 uninsdeletevalue 而不是 uninsdeletekey：实测卸完会留下一个默认值为空的
; .dskin 子键——这是可接受的，因为 deletekey 会连用户或其他程序在该扩展下写的
; OpenWith* 一起删掉，我们并不独占这个扩展。
Root: HKA; Subkey: "Software\Classes\.dskin"; ValueType: string; ValueName: ""; ValueData: "Driftlet Skin Package"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package"; ValueType: string; ValueName: ""; ValueData: "Driftlet Skin Package"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\dskin.ico"
Root: HKA; Subkey: "Software\Classes\Driftlet Skin Package\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\driftlet.exe"" ""%1"""

; 开机启动（tasks: autostart）。逐条对齐 installer.nsi 的 FinishPageLeave：
;   · 值名 "driftlet" = tauri-plugin-autostart 的默认 app name（crate 名），
;     注册表值名不区分大小写，所以应用内开关与本处写删是同一个值。
;   · 数据带引号的 exe 路径，与 auto-launch::enable() 写出来的形状一致。
;   · 同时写 StartupApproved\Run 的"已启用"二进制：任务管理器「启动」页和应用内
;     is_enabled() 都读它，缺了会显示成"未启动"、设置页也会显示成关。
;   · uninsdeletevalue 对应 NSIS 卸载段（非更新时）删 Run + StartupApproved 两条，
;     免得留一条没有 Run 值对应的过期记录（审查 工-8）。
; 注意 binary 的 ValueData 写法：Inno 要**空格分隔的字节串**，裸十六进制串
; （"02000000…"）报 "Parameter ValueData is not a valid value"（本机逐档实测）。
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "driftlet"; ValueData: """{app}\driftlet.exe"""; Flags: uninsdeletevalue; Tasks: autostart
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"; ValueType: binary; ValueName: "driftlet"; ValueData: "02 00 00 00 00 00 00 00 00 00 00 00"; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\driftlet.exe"; Description: "{cm:LaunchProgram,{#MyAppName}}"; WorkingDir: "{app}"; Flags: nowait postinstall skipifsilent

[UninstallDelete]
; 数据删除**不在这里做**，改由 [Code] 的 usPostUninstall 按"删除所有数据"复选框决定
; （见段尾说明）：数据文件是应用运行时写出来的，本来就不在 Inno 的卸载日志里，
; Inno 自己只删它装进去的文件，所以把整根删除挂在这里等于无条件删数据。
Type: filesandordirs; Name: "{app}\update"

[Code]
// WebView2 闸门：语义逐条对齐 installer.nsi 的 Section WebView2（模板里唯一有
// 真实产品行为的一段）。移植时实测到的 Inno 6.7.3 差异，别照 NSIS 想当然：
//   · 没有 NSIS 的 DetailPrint，[Code] 里的进度只能进 Log（/LOG 或 SetupLogging）。
//   · 没有 CompareVersion，版本四段自己比；Pascal 也不支持带值 Exit。
//   · [Code] 段内注释只能用 //，; 只在段外有效。
//   · {param|NAME} 编得过但运行期报 "Unknown constant"，且 /VERYSILENT 下会弹
//     一个阻塞错误框——更新标记一律读 GetCmdTail（实测它含全部自定义参数）。
//   · **静默模式不抑制对话框**：MsgBox、SuppressibleMsgBox、以及 PrepareToInstall
//     返回错误，在 /SILENT 与 /VERYSILENT 下都会真弹出来并阻塞到有人点（已截图
//     实证）。唯一出口是再加 /SUPPRESSMSGBOXES：实测框不再出现、按指定默认值
//     返回、PrepareToInstall 失败时退出码 7、0.4 秒返回。
//     → 更新链路与任何静默调用（下一笔的 install_update）必须带这个参数，
//       否则一次静默部署会永久挂在一个看不见的框上。

const
  WV2_APPGUID = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WV2_CLIENTS = 'SOFTWARE\Microsoft\EdgeUpdate\Clients\';
  WV2_UPDATER = 'SOFTWARE\Microsoft\EdgeUpdate';
  WV2_FLOOR   = '{#WV2Floor}';
  WV2_PAYLOAD = '{#WV2PayloadName}';
  WV2_OFFLINE = {#WV2Offline};
  SHCNE_ASSOCCHANGED = $08000000;
  SHCNF_IDLIST = 0;

// 让 Explorer 立刻重读 .dskin 关联与图标，不等图标缓存自然刷新——对应 NSIS
// hooks 里那两处 UPDATEFILEASSOC（tauri 模板自己从不调用它）。
// Inno 没有 RefreshShellIcons（实测标识符不存在），只能 external 调 shell32。
// 卸载器里共用同一声明：external 不带 setup/uninstall 限定（带任何限定都报
// "Invalid External"），实测 usPostUninstall 里调用不抛异常（卸载日志无 Runtime
// error，且全删数据段照常执行完）。
procedure AssocChanged(EventID: Integer; Flags: LongWord; Item1: LongWord; Item2: LongWord);
  external 'SHChangeNotify@shell32.dll stdcall';

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    AssocChanged(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, 0, 0);
end;

var
  UninstDeleteData: Boolean;

procedure UninstKillApp;
var
  R: Integer;
begin
  // 应用没关掉时 Inno 删不掉被占用的 driftlet.exe，却仍然返回"卸载成功"
  // （实测：装 60 个文件 + 播种 4 个，运行中静默卸载 rc=0，最后只剩
  // driftlet.exe 和空壳目录）。先 WM_CLOSE 走正常退出，等不到再强杀——
  // 直接 /F 会跳过应用的落盘收尾，所以不是一上来就强杀。
  // /T 是必须的：driftlet.exe 会派生 msedgewebview2.exe 子进程，父进程死了
  // 子进程还能多活几百毫秒并握着 EBWebView 下的文件锁（实测同样一次
  // DelTree 有概率整片留下），只杀父进程不够。
  // 已知边界：按映像名匹配，用户把 exe 改名运行就兜不住，此时仍会留下被占用的
  // 文件而 Inno 照样返回成功——这条与 NSIS 侧 CheckIfAppIsRunning 同级。
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM "driftlet.exe" /T', '',
       SW_HIDE, ewWaitUntilTerminated, R);
  Sleep(1500);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/IM "driftlet.exe" /T /F', '',
       SW_HIDE, ewWaitUntilTerminated, R);
  Sleep(800);
end;

function UninstDelTree(const Path: String): Boolean;
var
  I: Integer;
begin
  // 删除是尽力而为：WebView2 子进程释放文件锁有先后，一次失败就重试，
  // 最多 6 次共约 3 秒；仍删不掉就记日志（Inno 自己不会因此报错）
  Result := False;
  for I := 1 to 6 do
  begin
    if DelTree(Path, True, True, True) and (not DirExists(Path)) then
    begin
      Result := True;
      Exit;
    end;
    if not DirExists(Path) then
    begin
      Result := True;
      Exit;
    end;
    Sleep(500);
  end;
  Log('UNINST 删除未完全成功: ' + Path);
end;

procedure UninstAskData;
begin
  // 问在删除开始之前，而不是挂在进度页上：进度页不暂停，手慢的用户根本点不到
  // （维护者实机反馈）。Inno 的卸载器没有原生选项位，也造不出自定义页
  // （实测 CreateUninstallDialogPage / TUninstallPage 都不存在，isl 里也没有对应
  // 消息），所以只能是对话框——默认按钮 = 是 = 删除数据，与"默认勾选"同义。
  // 静默档配 /SUPPRESSMSGBOXES 时按默认值返回（实测），即无人值守也删数据。
  UninstDeleteData := SuppressibleMsgBox(CustomMessage('UninstDeleteDataQ'), mbConfirmation,
                                         MB_YESNO, IDYES) = IDYES;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  AppDir: String;
begin
  // 事件函数只能有一个同名实现（写成 CurUninstallStepChanged2 之类的不会被调）
  if CurUninstallStep = usUninstall then
  begin
    UninstKillApp;
    UninstAskData;
  end;
  if CurUninstallStep <> usPostUninstall then
    Exit;
  AssocChanged(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, 0, 0);
  AppDir := ExpandConstant('{app}');
  if UninstDeleteData then
  begin
    // 三个根：安装目录（配置与皮肤按 lib.rs 的 resolve_portable_dir 就在 exe 旁）
    // + 受保护安装回退出来的 %APPDATA%/%LOCALAPPDATA% 下的 BUNDLEID 目录。
    // 常量取值实测：{userappdata}=%APPDATA%（Roaming）、{localappdata}=%LOCALAPPDATA%；
    // {userlocalappdata}/{commonlocalappdata} 编得过但运行期报 Unknown constant。
    // DelTree 的四个参数也实测过：(True,True,True) 才递归删净，
    // (False,False,False) 与 (True,False,False) 都留原样。
    UninstDelTree(ExpandConstant('{userappdata}\{#MyAppId}'));
    UninstDelTree(ExpandConstant('{localappdata}\{#MyAppId}'));
    UninstDelTree(AppDir);
    Log('UNINST 删除数据: 已处理 ' + AppDir + ' 与两个 BUNDLEID 数据根');
  end
  else
    Log('UNINST 保留数据: ' + AppDir + ' 下的 config/skins 未删');
end;

function Wv2Part(const V: String; Idx: Integer): Integer;
var
  S: String;
  P: Integer;
begin
  // 取版本串第 Idx 段（1 起）；缺段或非数字都按 0，与 NSIS 的 VersionCompare 宽容度一致。
  // 注意 Inno 的 Pascal 不支持带值 Exit（实测报 "Semicolon expected"），一律先赋 Result
  S := V;
  while Idx > 1 do
  begin
    P := Pos('.', S);
    if P = 0 then
    begin
      Result := 0;
      Exit;
    end;
    Delete(S, 1, P);
    Dec(Idx);
  end;
  P := Pos('.', S);
  if P > 0 then S := Copy(S, 1, P - 1);
  Result := StrToIntDef(S, 0);
end;

function Wv2VerGe(const A: String; const B: String): Boolean;
var
  I: Integer;
begin
  // Inno 的 [Code] 没有 CompareVersion，四段自己比（实测标识符不存在）
  Result := True;
  for I := 1 to 4 do
  begin
    if Wv2Part(A, I) > Wv2Part(B, I) then
      Break;
    if Wv2Part(A, I) < Wv2Part(B, I) then
    begin
      Result := False;
      Break;
    end;
  end;
end;

function Wv2Pv: String;
var
  S: String;
begin
  Result := '';
  // NSIS 读的是 SOFTWARE\WOW6432Node\…（32 位视图）；本脚本跑在 64 位安装模式，
  // 等价写法是 HKLM32 而不是 HKLM64
  if RegQueryStringValue(HKLM32, WV2_CLIENTS + WV2_APPGUID, 'pv', S) then
    Result := S
  else if RegQueryStringValue(HKCU, WV2_CLIENTS + WV2_APPGUID, 'pv', S) then
    Result := S;
end;

function Wv2Ok(const Pv: String; const Fresh: Boolean): Boolean;
begin
  Result := (Pv <> '') and (Fresh or Wv2VerGe(Pv, WV2_FLOOR));
end;

function Wv2IsUpdateRun: Boolean;
begin
  // 更新链路（应用侧 install_update 拉起新包）不动运行时——对齐 NSIS 的
  // $UpdateMode <> 1；标记由更新那笔以 /DRIFTLET-UPDATE 传入
  Result := Pos('/DRIFTLET-UPDATE', GetCmdTail) > 0;
end;

procedure Wv2ViaEdgeUpdater(var R: Integer);
var
  P: String;
begin
  R := 1;
  // 引导程序失败时的回退：EdgeUpdate 自己会经系统服务提权（needsadmin=true），
  // 这条路径与 NSIS 同序、标准包实机验证可用
  if not RegQueryStringValue(HKLM32, WV2_UPDATER, 'path', P) then
    RegQueryStringValue(HKCU, WV2_UPDATER, 'path', P);
  if P <> '' then
    Exec(P, '/install appguid=' + WV2_APPGUID + '&needsadmin=true', '',
         SW_HIDE, ewWaitUntilTerminated, R);
end;

function Wv2Silent: Boolean;
var
  T: String;
begin
  // Inno 的 [Code] 没有 IsSilent / WizardSilent（实测标识符不存在），只能读自己的命令行
  T := GetCmdTail;
  Result := (Pos('/SILENT', T) > 0) or (Pos('/VERYSILENT', T) > 0);
end;

procedure Wv2RunPayload(var R: Integer);
var
  P: String;
begin
  ExtractTemporaryFile(WV2_PAYLOAD);
  P := AddBackslash(ExpandConstant('{tmp}')) + WV2_PAYLOAD;
  // 离线运行时是 per-machine 组件，而本脚本按定案 A 跑非提权安装（见 [Setup]
  // 的安装模式口径），/silent 下它无法自提权升运行时——NSIS 自定义⑦的实机报错是
  // -2147219416 / 0x80040828。所以离线档的交互场景一律 runas 弹 UAC；已提权时
  // runas 不弹框、与 Exec 等价，故不设 IsAdminLoggedOn 判定分支（同 NSIS 的结论）。
  // 静默上下文保持 Exec：自动化部署不该半路弹 UAC，且那种上下文通常已是管理员。
  // 引导程序（bootstrapper 档）两种模式都无此问题：提权由 EdgeUpdate 服务代劳。
  if WV2_OFFLINE and (not Wv2Silent) then
    ShellExec('runas', P, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, R)
  else
    Exec(P, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, R);
  // 自定义⑥「载荷用完即删」在 Inno 里由 {tmp} 兜住：dontcopy 解出的文件在
  // Setup 退出时随 {tmp} 删除，中止安装也删，不需要显式 DeleteFile。
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Pv: String;
  R: Integer;
  Fresh: Boolean;
  Retry: Boolean;
begin
  Result := '';
  NeedsRestart := False;
  if Wv2IsUpdateRun then
  begin
    Log('WebView2: 更新链路，跳过运行时检查');
    Exit;
  end;
  Pv := Wv2Pv;
  Fresh := (Pv = '');
  if Wv2Ok(Pv, Fresh) then
  begin
    Log('WebView2: 已装 ' + Pv + '，达地板 ' + WV2_FLOOR + '，跳过');
    Exit;
  end;
  Log('WebView2: 当前 [' + Pv + '] 地板 ' + WV2_FLOOR + ' → 需要装/升级');
  Retry := True;
  while Retry do
  begin
    Retry := False;
    Wv2RunPayload(R);
    // 载荷报错 ≠ 没装上（自定义⑨：EdgeUpdate 被精简的机器上本体已装、仅注册步
    // 报错），一律先复验 pv 再判负
    Pv := Wv2Pv;
    if Wv2Ok(Pv, Fresh) then
    begin
      Log('WebView2: 载荷执行完成，pv=' + Pv + ' rc=' + IntToStr(R));
      Break;
    end;
    Wv2ViaEdgeUpdater(R);
    Pv := Wv2Pv;
    if Wv2Ok(Pv, Fresh) then
    begin
      Log('WebView2: EdgeUpdate 回退完成，pv=' + Pv);
      Break;
    end;
    Log('WebView2: 仍不达标，pv=[' + Pv + '] EdgeUpdate rc=' + IntToStr(R));
    if Fresh then
      // 全新装失败 = 应用起不来，终止（同 NSIS 的 Abort）
      Result := CustomMessage('Wv2FailNew')
    else
      // 仅低于地板 = 可降级运行（皮肤降级 + 启动提醒兜底），给忽略
      case SuppressibleMsgBox(CustomMessage('Wv2FailOld') + ' ' + WV2_FLOOR + '.',
                              mbError, MB_ABORTRETRYIGNORE, IDIGNORE) of
        IDABORT:  Result := CustomMessage('Wv2FailNew');
        IDRETRY:  Retry := True;
        IDIGNORE: Log('WebView2: 用户选择带着旧运行时继续');
      end;
  end;
end;
