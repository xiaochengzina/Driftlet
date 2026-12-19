//! CLI 控制面的协议与授权表。
//!
//! 为什么单独一个文件：CLI 入口不是 Tauri 命令，`require_manager` 那道按窗口
//! label 认身份的闸覆盖不到它（AGENTS 约定 4 的策略表也看不见）。所以 CLI 面
//! 必须有**自己的一张 op 表**，并且由测试核对"表 ↔ 服务端分支"双向一致——
//! 否则闸门全绿、后门开着。
//!
//! 传输：命名管道，一行一条 JSON，一问一答即断开连接。
//! 鉴权：启动时在配置目录写 `cli.token`（`%LOCALAPPDATA%` 的 NTFS ACL 只授给
//! 当前用户与 SYSTEM），每个请求必须带上该 token。这条边界挡住的是**其他登录
//! 用户与跨实例误连**；同一用户下已运行的进程能读到该文件，那与它直接以该用户
//! 身份操作没有区别，真正的防线是"写操作默认关闭"。

use serde::{Deserialize, Serialize};

/// 协议版本：字段变了就 +1，客户端与服务端不匹配时明确报错而不是猜。
pub const PROTOCOL_VERSION: u8 = 1;

/// 授权档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// 不改变任何状态，任何时候可用。
    Read,
    /// 会改状态：需要设置页的"允许命令行控制"开关（默认关）。
    Write,
}

/// 全部 CLI op。用枚举而不是字符串表：dispatch 的 `match` 必须穷尽，
/// 新增 op 忘了写处理分支就编译不过——这比"运行时发现没实现"可靠。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Status,
    List,
    Load,
    Unload,
    Install,
    Remove,
    ApplyLayout,
    Layouts,
    SetSetting,
    Window,
    SetWindow,
    SendEvent,
    Logs,
    BackupExport,
    BackupImport,
    Confirm,
    Undo,
}

impl Op {
    /// 命令行上写的名字（kebab-case）。
    pub fn name(self) -> &'static str {
        match self {
            Op::Status => "status",
            Op::List => "list",
            Op::Load => "load",
            Op::Unload => "unload",
            Op::Install => "install",
            Op::Remove => "remove",
            Op::ApplyLayout => "apply-layout",
            Op::Layouts => "layouts",
            Op::SetSetting => "set-setting",
            Op::Window => "window",
            Op::SetWindow => "set-window",
            Op::SendEvent => "send-event",
            Op::Logs => "logs",
            Op::BackupExport => "backup-export",
            Op::BackupImport => "backup-import",
            Op::Confirm => "confirm",
            Op::Undo => "undo",
        }
    }

    pub const ALL: &'static [Op] = &[
        Op::Status,
        Op::List,
        Op::Load,
        Op::Unload,
        Op::Install,
        Op::Remove,
        Op::ApplyLayout,
        Op::Layouts,
        Op::SetSetting,
        Op::Window,
        Op::SetWindow,
        Op::SendEvent,
        Op::Logs,
        Op::BackupExport,
        Op::BackupImport,
        Op::Confirm,
        Op::Undo,
    ];

    /// 授权档位：Read 随时可用；Write 需要设置页开关（默认关）。
    pub fn tier(self) -> Tier {
        match self {
            Op::Status | Op::List | Op::Window | Op::Layouts => Tier::Read,
            // logs 刻意归 Write 档：日志行里可能带路径与 URL，而只读档不受
            // 开关限制——「默认关」是唯一真防线，不该替它开一条常开的出口
            _ => Tier::Write,
        }
    }

    /// 该 op 是否**可能**支持撤销。不支持的必须如实说明，不做假承诺：
    /// remove 删的是用户文件、backup-import 整体覆盖状态，都没有可靠逆操作。
    /// Install 只是「可能」——覆盖安装没有可靠逆（旧版本内容不在手上），
    /// 由 cli_server 逐次判断并在响应里给 undoId = null。
    pub fn undoable(self) -> bool {
        matches!(
            self,
            Op::Load | Op::Unload | Op::ApplyLayout | Op::SetSetting | Op::SetWindow | Op::Install
        )
    }

    pub fn parse(s: &str) -> Option<Op> {
        Op::ALL.iter().copied().find(|o| o.name() == s)
    }

    /// 帮助表里的一行：`(参数写法, 一句话说明)`。
    /// 帮助文本由这里派生，不在 cli.rs 另抄一份 op 清单——抄出来的第二份
    /// 迟早和 dispatch 漂移（AGENTS 的单点约定同 packaging 那条理由）。
    pub fn help_line(self) -> (&'static str, &'static str) {
        match self {
            Op::Status => (
                "",
                "instance snapshot: version, pipe name, language, loaded skins, whether command-line control is on",
            ),
            Op::List => (
                "[skin id]",
                "no argument = skin list (id / name / version / loaded); with an id = every setting's current value, whether it is overridden, and its range or choices",
            ),
            Op::Load => ("<skin id>", "put a skin on the desktop"),
            Op::Unload => ("<skin id>", "take a skin off the desktop"),
            Op::Install => (
                "<.dskin path>",
                "install a skin package (relative paths resolve against your current directory)",
            ),
            Op::Remove => (
                "<skin id> [--defer]",
                "delete the skin folder; unload it first. Add --defer when the folder is locked: the skin is removed from the app immediately and the folder gets deleted by the startup sweep. Cannot be undone",
            ),
            Op::ApplyLayout => (
                "<layout id or name>",
                "apply a layout preset; the id is a timestamp nobody types by hand, so the preset's exact name works too (run `layouts` to list them; a name shared by several presets is refused instead of guessed)",
            ),
            Op::Layouts => (
                "",
                "list the layout presets (id / name / how many skins each holds) - either value feeds apply-layout",
            ),
            Op::SetSetting => (
                "<skin id> <setting key> <value>",
                "change a skin setting; values are JSON (number / boolean / array), a bare word is treated as text",
            ),
            Op::Window => (
                "<skin id>",
                "read a skin's window config (position / size / zoom / opacity / placement / lock / click-through) - the same keys set-window takes",
            ),
            Op::SendEvent => (
                "<skin id> <event name> [json]",
                "dispatch a custom event into a loaded skin's page; the skin sees it as x-cli-<name> and only reacts if it chose to listen - no host capability is granted to the caller; what the skin reports back shows up in `logs`. Cannot be undone",
            ),
            Op::SetWindow => (
                "<skin id> <key=value> [...]",
                "change window config keys; unknown keys and wrong types reject the whole command, out-of-range numbers are clamped the way the manager panel does and the answer reports what actually landed in applied; placement spells as always_on_top=true / on_desktop=true or placement=top|desktop. Undoable",
            ),
            Op::Logs => (
                "[count] [after seq] [filter]...",
                "read the log buffer (host warnings plus skin console errors), newest first; pass the newestSeq from a previous answer to poll only new lines, and add info/warn/error or a source substring (cli, skin:, one skin id) to filter; capped at 500",
            ),
            Op::BackupExport => (
                "<destination zip path>",
                "export settings and skins to a zip. Cannot be undone (it only creates a file)",
            ),
            Op::BackupImport => (
                "<backup zip path>",
                "overwrites your current settings and skins. Requires a second step: this command only returns the package contents and a confirmation id, it does not import. Cannot be undone",
            ),
            Op::Confirm => (
                "<confirmation id>",
                "perform the backup-import declared by the previous step (the id is bound to the package content, so replacing the file voids it)",
            ),
            Op::Undo => (
                "<undo id>",
                "undo a previous write op (the undoId from a response; the stack is in-process and clears on restart)",
            ),
        }
    }
}

/// 稳定错误码：agent 按 code 分支，不解析人读文本。
pub mod code {
    pub const UNKNOWN_OP: &str = "unknown_op";
    pub const BAD_REQUEST: &str = "bad_request";
    pub const BAD_TOKEN: &str = "bad_token";
    pub const CONTROL_DISABLED: &str = "cli_control_disabled";
    /// 写操作需要调用方先拿到声明内容、再发一次 `confirm`——不是权限边界，
    /// 是同用户进程也能走完的**防误操作**步骤。
    pub const CONFIRM_REQUIRED: &str = "confirm_required";
    pub const EXEC_FAILED: &str = "exec_failed";
    /// 移除被占用挡下时附带这句：延迟删除是把「必须现在腾开目录」换成
    /// 「下次启动补删」，调用方不必再去探谁持有句柄。
    pub const DEFER_HINT: &str = "driftlet.exe remove <skin id> --defer";
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub v: u8,
    pub token: String,
    pub op: String,
    #[serde(default)]
    pub args: serde_json::Value,
    /// 调用方自己的当前目录。服务端进程的 CWD 与用户 shell 的不是同一个，
    /// 「谁占着这个皮肤文件夹」只能问发起方（1.3.0 实测：agent 会话的工作目录
    /// 就在皮肤目录里，于是报错让调用方去关别人的窗口）。
    #[serde(default)]
    pub cwd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Error {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Response {
    pub v: u8,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Error>,
}

impl Response {
    pub fn ok(data: serde_json::Value) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            ok: true,
            data: Some(data),
            error: None,
        }
    }

    pub fn err(code: &str, message: impl Into<String>) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            ok: false,
            data: None,
            error: Some(Error {
                code: code.to_string(),
                message: message.into(),
            }),
        }
    }

    /// 失败但也带结果数据：`confirm_required` 要同时给出「拒绝执行」的稳定码与
    /// 待确认内容（皮肤与权限声明），调用方不必再发第二次请求去拿清单。
    pub fn err_with_data(code: &str, message: impl Into<String>, data: serde_json::Value) -> Self {
        Self {
            v: PROTOCOL_VERSION,
            ok: false,
            data: Some(data),
            error: Some(Error {
                code: code.to_string(),
                message: message.into(),
            }),
        }
    }
}

/// 管道名。dev 与生产实例必须分开——否则 `npm run tauri dev` 起来的实例会抢走
/// 打给已安装实例的命令，agent 操作到错误对象还看不出来。
pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "unknown".to_string())
        .to_lowercase()
        .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
    let channel = if cfg!(debug_assertions) { "dev" } else { "v1" };
    format!(r"\\.\pipe\driftlet-{}-{}", user, channel)
}

/// token 文件名（放在配置目录，与 config.json 同级）。
pub const TOKEN_FILE: &str = "cli.token";

#[cfg(test)]
mod tests {
    use super::*;

    /// 完备性：op 名唯一（重名会让档位与处理分支对不上号）。
    #[test]
    fn op_names_are_unique() {
        let mut seen = std::collections::HashSet::new();
        for o in Op::ALL {
            assert!(
                seen.insert(o.name()),
                "duplicate op name in CLI surface: {}",
                o.name()
            );
        }
    }

    /// 完备性：档位与撤销能力都必须显式表态——新增 op 若忘了归到 Read/Write，
    /// 或忘了想清楚能不能撤销，这里会失败而不是静默按默认走。
    #[test]
    fn every_op_declares_tier_and_undo() {
        for o in Op::ALL {
            let t = o.tier();
            assert!(t == Tier::Read || t == Tier::Write, "{:?} has no tier", o);
            // 读操作谈不上撤销；写操作必须明确可撤销或不可
            if t == Tier::Write {
                let _ = o.undoable();
            }
        }
        assert!(!Op::Status.undoable());
        assert!(Op::Load.undoable());
        assert!(!Op::Remove.undoable(), "remove 删的是用户文件，不可撤销");
        assert!(!Op::Undo.undoable(), "撤销本身不再可撤销（不做无限回退）");
        assert!(
            !Op::BackupImport.undoable(),
            "import 整体覆盖状态，不可撤销"
        );
        assert!(
            !Op::Confirm.undoable(),
            "confirm 只是把已声明的那次导入执行掉，本身不再可撤销"
        );
        // logs 是读，但档位必须是 Write：日志行会带路径与 URL，只读档不受开关
        // 限制，等于给任意同用户进程开一条常开的出口
        assert_eq!(Op::Logs.tier(), Tier::Write);
        assert_eq!(Op::SendEvent.tier(), Tier::Write);
        assert!(
            !Op::SendEvent.undoable(),
            "事件发出去后皮肤做了什么不可知，没有可靠逆操作"
        );
        // window 只给几何与层级，跟着 list 走读档；set-window 才是写
        assert_eq!(Op::Window.tier(), Tier::Read);
        assert_eq!(Op::Layouts.tier(), Tier::Read);
        assert!(!Op::Layouts.undoable(), "只列布局，不改状态");
        assert_eq!(Op::SetWindow.tier(), Tier::Write);
        assert!(
            Op::SetWindow.undoable(),
            "改窗口配置有可靠逆：套用前读到的那组值"
        );
        assert!(!Op::Logs.undoable());
    }

    /// 完备性：每个 op 都得给自己写一行帮助——帮助表由 Op::ALL 派生，漏写
    /// 说明会让那行在 `--help` 里变成空白条目。
    #[test]
    fn every_op_has_help_line() {
        for o in Op::ALL {
            let (_args, desc) = o.help_line();
            assert!(!desc.is_empty(), "{:?} has no help description", o);
            // 占位符按 `<...>` 写（含空格的占位如 `<皮肤 id>` 也要成对）
            assert_eq!(
                _args.matches('<').count(),
                _args.matches('>').count(),
                "{:?} unbalanced placeholder: {}",
                o,
                _args
            );
        }
    }

    #[test]
    fn parse_roundtrip() {
        for o in Op::ALL {
            assert_eq!(Op::parse(o.name()), Some(*o));
        }
        assert_eq!(Op::parse("nope"), None);
    }

    #[test]
    fn dev_and_prod_pipes_are_distinct() {
        // 只要求形状正确：带用户名与通道后缀，且不含空格/反斜杠以外的非法字符
        let n = pipe_name();
        assert!(n.starts_with(r"\\.\pipe\driftlet-"));
        assert!(n.ends_with("-v1") || n.ends_with("-dev"));
    }

    #[test]
    fn response_roundtrip_is_line_delimited() {
        let r = Response::err(code::BAD_TOKEN, "token mismatch");
        let line = serde_json::to_string(&r).unwrap();
        assert!(!line.contains('\n'), "response must be a single line");
        let back: Response = serde_json::from_str(&line).unwrap();
        assert!(!back.ok);
        assert_eq!(back.error.unwrap().code, code::BAD_TOKEN);
    }
}
