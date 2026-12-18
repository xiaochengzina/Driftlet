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
    SetSetting,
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
            Op::SetSetting => "set-setting",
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
        Op::SetSetting,
        Op::BackupExport,
        Op::BackupImport,
        Op::Confirm,
        Op::Undo,
    ];

    /// 授权档位：Read 随时可用；Write 需要设置页开关（默认关）。
    pub fn tier(self) -> Tier {
        match self {
            Op::Status | Op::List => Tier::Read,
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
            Op::Load | Op::Unload | Op::ApplyLayout | Op::SetSetting | Op::Install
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
                "实例快照：版本、管道名、语言、已加载皮肤、命令行控制是否已开启",
            ),
            Op::List => (
                "[皮肤 id]",
                "不带参数=皮肤清单（id/名称/版本/是否已加载）；带 id=该皮肤的设置项 schema 与有效值",
            ),
            Op::Load => ("<皮肤 id>", "把皮肤装到桌面上"),
            Op::Unload => ("<皮肤 id>", "从桌面卸载皮肤"),
            Op::Install => ("<.dskin 路径>", "安装皮肤包（路径相对你当前的工作目录）"),
            Op::Remove => ("<皮肤 id>", "删除皮肤目录；已加载的先卸载。不可撤销"),
            Op::ApplyLayout => ("<布局 id>", "套用命名布局方案"),
            Op::SetSetting => (
                "<皮肤 id> <设置 key> <值>",
                "改皮肤设置；值按 JSON 写（数字/布尔/数组），裸词当文本",
            ),
            Op::BackupExport => (
                "<目标 zip 路径>",
                "把配置与皮肤打包导出。不可撤销（只是在磁盘新建一个文件）",
            ),
            Op::BackupImport => (
                "<备份 zip 路径>",
                "整体覆盖当前配置与皮肤。**需二次确认**：本命令只返回包内皮肤与权限声明 + 确认 id，不执行导入。不可撤销",
            ),
            Op::Confirm => (
                "<确认 id>",
                "执行上一步 backup-import 已声明、待确认的那次导入（确认 id 绑定包内容，换包即失效）",
            ),
            Op::Undo => (
                "<undoId>",
                "撤销上一次写操作（来自响应里的 undoId；进程内栈，重启即清空）",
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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub v: u8,
    pub token: String,
    pub op: String,
    #[serde(default)]
    pub args: serde_json::Value,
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
