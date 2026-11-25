//! Port of `apps/zcode-cli/packages/i18n/src/locales/zh-CN.ts`: the Simplified Chinese catalog.
//!
//! The catalog is the static `ZH_CN` (the TypeScript constant `zhCN`). Every text is
//! byte-identical to the TypeScript; the catalog functions are non-capturing closures that
//! the compiler turns into `fn` pointers.

use crate::types::{
    CliCopy, CliErrorsCopy, SupportedLocale, TuiCopy, TuiCopyCopy, TuiEffortCopy,
    TuiFileMentionCopy, TuiFileMentionRowInput, TuiInputCopy, TuiLoginRequiredCopy,
    TuiLoginSetupCopy, TuiLoginSetupInputCopy, TuiLoginSetupOptionsBigmodelApiKeyCopy,
    TuiLoginSetupOptionsBigmodelOauthCopy, TuiLoginSetupOptionsCopy,
    TuiLoginSetupOptionsZaiApiKeyCopy, TuiLoginSetupOptionsZaiOauthCopy, TuiLoginSetupPendingCopy,
    TuiModelCopy, TuiModelRetryScheduledInput, TuiSelectionCopy, TuiSelectionFilterLineInput,
    TuiSidebarApiCopy, TuiSidebarCacheCopy, TuiSidebarCacheReadWriteInput, TuiSidebarContextCopy,
    TuiSidebarCopy, TuiSidebarMcpCopy, TuiSidebarMcpStatusCopy, TuiSidebarMcpSummaryInput,
    TuiSidebarModifiedFilesCopy, TuiSidebarRequestCopy, TuiSidebarRunCopy, TuiSidebarSectionsCopy,
    TuiSidebarStatusCopy, TuiSidebarSubagentsCopy, TuiSidebarSubagentsStatusCopy,
    TuiSidebarTodosCopy, TuiSlashCopy, TuiSlashRowInput, TuiStatusCopy, TuiTerminalCopy,
    TuiTranscriptCompactCopy, TuiTranscriptCompactRetryingInput, TuiTranscriptCopy,
    TuiTranscriptRolesCopy, TuiTranscriptThoughtCopy, TuiTranscriptWorkflowActorRowInput,
    TuiTranscriptWorkflowCollapsedInput, TuiTranscriptWorkflowCopy,
    TuiTranscriptWorkflowInterruptedNoticeInput, TuiTranscriptWorkflowNodesInput,
    TuiTranscriptWorkflowStatusCopy, TuiTranscriptWorkflowStopReasonCopy,
    TuiTranscriptWorkflowUsageInput, ZCodeCopy,
};

/// The Simplified Chinese catalog.
pub static ZH_CN: ZCodeCopy = ZCodeCopy {
    locale: SupportedLocale::ZhCn,
    cli: CliCopy {
        errors: CliErrorsCopy {
            locale_unsupported: |value| {
                format!("不支持的 --locale 值：{value}。支持的语言：en-US、zh-CN、fa-IR、auto。")
            },
        },
        help: |version| {
            format!(
                r#"zcode {version}

用法:
  zcode [command] [options]

不传 command 时，zcode 会打开全屏 TUI。

命令:
  app-server 运行 ZCode Protocol stdio app server
  commands   列出自定义 slash commands（`commands list`）
  doctor     检查运行时和打包假设
  login [zai|bigmodel]  通过浏览器授权登录
  logout     删除共享的 Z.AI 登录凭据
  plugins    管理插件与市场（`plugins list|install|uninstall|enable|disable|update|validate|marketplace ...`；别名 plugin）
  skills     列出本地 skills（`skills list`）
  tui        打开终端 UI
  version    打印 CLI 版本

选项:
  -h, --help       显示帮助
  -v, --version    显示版本
  -p, --prompt <text>  单次运行 prompt，不打开 TUI
  --memory-bench   配合 --prompt 开启自动 Memory 提取并等待后退出（需已开启 Memory）
  --browser-use <mode> 启用 Browser Use backend（当前支持：headless）
  --surface <surface>  设置无头 prompt/app-server 的呈现面：terminal 或 desktop
  --browser-executable <path> headless Browser Use 使用的 Chrome/Chromium 路径
  --attach <path>  给 --prompt 附加本地文件；可重复传入
  --cwd <path>     从指定目录运行命令
  --disallowed-tools, --disallowedTools <tools...>
    从本次 prompt/TUI 的可用工具集中移除整个工具，不修改持久化配置。
    工具名用逗号或空格分隔，例如 "Bash Edit"。
    "Bash(git *)" 也会移除整个 Bash，不支持按命令内容匹配。
  --toolsearch-mode <auto|native|local|off> ToolSearch 模式（默认 off，仅本次启动）
  --force-mcs      对 Anthropic provider 强制启用 mid-conversation system 投影
  --locale <locale>  UI 语言：en-US、zh-CN 或 auto
  --mode <mode>    prompt 权限模式：build、edit、plan、yolo 或 guarded（--prompt 默认 yolo）
  --resume <sessionId>  按 sessionId 恢复持久化 session（sess_...）
  --target <text>  在 headless 模式运行或设置 session goal
  --target-replace 替换 --target 已存在的 goal
  --workflow-mode <mode>  prompt/TUI 的动态工作流：disabled、onDemand 或 alwaysOn（默认 disabled）
  -c, --continue        恢复当前目录最近的 session
  --json           在支持的命令中输出机器可读 JSON
  --no-browser     不打开浏览器，只打印 OAuth URL
  --no-color       禁用 ANSI 颜色
  --verbose        打印更多诊断信息

Slash Commands:
  /help [command]       显示 slash command 帮助
  /login                使用 Z.AI OAuth 登录
  /logout               删除共享的 Z.AI 登录凭据
  /compact [instructions]  压缩当前对话
  /expert [status|resume|stop|<task>]  运行或管理 expert workflow
  /dwf [list|cancel|resume]  列出、取消或恢复 dynamic workflow run
  /fork [latest|checkpointId]  从 workspace checkpoint 派生新 session
  /mcp [list|status|connect|disconnect]  查看或管理 MCP servers
  /mode [mode]          查看或切换权限模式：build、edit、plan、yolo 或 guarded
  /model [id]           查看或切换当前 session 模型
  /new                  在 TUI 中开始新 session
  /resume [sessionId]   按 sessionId 恢复 session；省略时恢复当前 cwd 最新 session
  /rewind [latest|checkpointId]  查看最新 checkpoint 或恢复 workspace 文件
  /skill [name] [task]  列出 skills，或强制下一次 prompt 加载某个 skill
  /goal [action]        查看或设置当前 session goal
"#
            )
        },
    },
    tui: TuiCopy {
        copy: TuiCopyCopy {
            copied: "已复制选中文本到剪贴板。",
            failed: "无法复制选中文本。",
            unavailable: "当前终端不可用文本剪贴板复制。",
        },
        effort: TuiEffortCopy {
            disabled: "关闭",
            enabled: "开启",
        },
        input: TuiInputCopy {
            active_status_hint: "esc to interrupt",
            busy_placeholder: "输入内容会排队",
            placeholder: "输入提示词",
            queued_more: |count| format!("还有 {count} 条排队中"),
            queued_submit_hint: "下一次工具调用后提交。",
            queued_title: |count| format!(" 队列（{count}） "),
            title: "输入",
            no_history_source: "未配置输入历史来源。",
            no_previous_input: "当前项目没有更早的输入。",
            restored_previous_input: "已恢复上一条输入。",
            restored_previous_input_with_attachments: |count| {
                format!("已恢复上一条输入，包含 {count} 个附件。")
            },
            restore_previous_input_failed: "无法恢复上一条输入。",
            type_prompt: "输入问题后按 Enter。",
        },
        login_required: TuiLoginRequiredCopy {
            help: "输入 /model 查看模型，或输入 /login 连接 Coding Plan 账号。",
            message: "没有可用模型，请配置 Provider 或输入 /login 登录。",
            status: "没有可用模型，请配置 Provider 或输入 /login 登录。",
            title: "需要配置模型",
        },
        login_setup: TuiLoginSetupCopy {
            empty_message: "没有可用的登录选项。",
            help: "使用 Up/Down 选择，Enter 确认。",
            options: TuiLoginSetupOptionsCopy {
                bigmodel_api_key: TuiLoginSetupOptionsBigmodelApiKeyCopy {
                    input_primary: "输入 BigModel Coding Plan API Key",
                    input_secondary: "在这里粘贴 key，输入时会隐藏显示。",
                    primary: "BigModel Coding Plan API Key",
                    secondary: "手动粘贴 Coding Plan API key。",
                },
                bigmodel_oauth: TuiLoginSetupOptionsBigmodelOauthCopy {
                    pending_primary: "等待 BigModel 授权",
                    pending_secondary: "请在浏览器里完成登录，授权成功后会自动继续配置。",
                    primary: "BigModel Coding Plan",
                    secondary: "打开浏览器登录，CLI 会自动查询授权结果。",
                },
                zai_api_key: TuiLoginSetupOptionsZaiApiKeyCopy {
                    input_primary: "输入 Z.AI Coding Plan API Key",
                    input_secondary: "在这里粘贴 key，输入时会隐藏显示。",
                    primary: "Z.AI Coding Plan API Key",
                    secondary: "手动粘贴 Coding Plan API key。",
                },
                zai_oauth: TuiLoginSetupOptionsZaiOauthCopy {
                    pending_primary: "等待 Z.AI 授权",
                    pending_secondary: "请在浏览器里完成登录。授权完成后会继续配置。",
                    primary: "Z.AI Coding Plan",
                    secondary: "打开浏览器登录，并创建 Coding Plan API key。",
                },
            },
            pending: TuiLoginSetupPendingCopy {
                cancel_status: "已取消登录。请选择配置方式。",
                help: "按 Esc 取消，并返回配置方式选择。",
                status: "正在等待浏览器授权...",
            },
            input: TuiLoginSetupInputCopy {
                cancel_status: "已取消 API key 输入。请选择配置方式。",
                clear_status: "已清空 API key 输入。",
                empty_status: "API key 不能为空。",
                help: "按 Enter 保存 key，按 Esc 返回配置方式选择。",
                placeholder: "粘贴 API key",
                status: "输入 API key 后按 Enter。",
                submit_status: "正在保存 API key...",
            },
            prompt: "选择登录或 API key 配置方式。",
            response: "选择 Coding Plan 提供商的配置方式。",
            title: "配置 Coding Plan",
        },
        model: TuiModelCopy {
            request_failed: |message| format!("模型请求失败：{message}"),
            response_received: "已收到模型回复。",
            response_received_with_tokens: |tokens| format!("已收到模型回复。{tokens} tokens。"),
            retry_scheduled: |&TuiModelRetryScheduledInput {
                                  attempt,
                                  delay,
                                  max_attempts,
                                  reason,
                              }| {
                format!(
                    "将在 {delay} 后重试模型请求 {attempt}/{}：{reason}",
                    max_attempts.saturating_sub(1).max(1)
                )
            },
            stream_stalled: "模型流式输出停滞。",
        },
        sidebar: TuiSidebarCopy {
            subagents: TuiSidebarSubagentsCopy {
                title: "子代理",
                empty: "暂无子代理",
                empty_output: "子代理尚未产生输出",
                back: "← 返回主会话",
                readonly: "只读 · Esc 返回",
                loading: "正在加载子代理输出…",
                unavailable: "无法读取子代理输出",
                retry: "重试",
                more: "加载更多",
                pending_main: "主会话需要你的输入，返回后处理",
                ended: |count| format!("已结束 ({count})"),
                status: TuiSidebarSubagentsStatusCopy {
                    running: "运行中",
                    waiting: "等待输入",
                    blocked: "阻塞",
                    success: "已完成",
                    failed: "失败",
                    cancelled: "已取消",
                    lost: "失联",
                },
            },
            api: TuiSidebarApiCopy {
                empty: "还没有 API 调用。",
                model: "模型",
                more: |count| format!("还有 {count} 条"),
                requests: "请求",
                server: "服务端",
            },
            cache: TuiSidebarCacheCopy {
                hit: "命中",
                last_hit: "上次命中",
                last_miss: "上次未命中",
                read_write: |&TuiSidebarCacheReadWriteInput { read, write }| {
                    format!("读 {read} / 写 {write}")
                },
                total: "总计",
            },
            context: TuiSidebarContextCopy {
                cache: "缓存",
                cache_read_write: "缓存读写",
                input_output: "输入/输出",
                reason: "推理",
                tokens: "Tokens",
                used: "已用",
                window: "窗口",
            },
            modified_files: TuiSidebarModifiedFilesCopy {
                empty: "还没有文件变更。",
                more: |count| format!("还有 {count} 个文件"),
            },
            mcp: TuiSidebarMcpCopy {
                empty: "未配置 MCP server。",
                load_failed: "无法获取 MCP 状态。",
                loading: "正在加载 MCP 状态...",
                more: |count| format!("还有 {count} 个"),
                servers: "服务",
                status: TuiSidebarMcpStatusCopy {
                    connected: "已连接",
                    connecting: "连接中",
                    disabled: "已禁用",
                    disconnected: "未连接",
                    failed: "失败",
                    untrusted: "未信任",
                },
                summary: |&TuiSidebarMcpSummaryInput { connected, total }| {
                    format!("{connected}/{total} 已连接")
                },
                tools: |count| format!("{count} 工具"),
            },
            request: TuiSidebarRequestCopy {
                complete: "完成",
                error: "错误",
                error_with_status: |status_code| format!("错误 {status_code}"),
                pending: "进行中",
            },
            status: TuiSidebarStatusCopy { last: "最近" },
            run: TuiSidebarRunCopy {
                draft: "草稿",
                draft_chars: |count| format!("{count} 字符"),
                draft_empty: "空",
                messages: "消息",
                mode: "模式",
                model: "模型",
                provider: "供应商",
                thought: "思考",
                trace: "Trace",
                turn: "回合",
                workspace: "工作区",
            },
            sections: TuiSidebarSectionsCopy {
                apis: "API",
                context: "上下文",
                mcp: "MCP",
                modified_files: "变更文件",
                run: "运行",
                status: "状态",
                todos: "Todos",
            },
            shell_subtitle: "OpenTUI 终端",
            title: "侧边栏",
            todos: TuiSidebarTodosCopy {
                empty: "还没有 todo。",
                more: |count| format!("还有 {count} 项"),
                progress: "进度",
            },
        },
        status: TuiStatusCopy {
            compact_failed: "上下文压缩失败。",
            compacted: "对话已压缩。",
            compacting: "正在压缩上下文...",
            interrupted_stream_discarded: "已丢弃中断的模型流。",
            model_calling: "正在调用模型...",
            permission_requested: |tool_name| format!("正在请求 {tool_name} 权限。"),
            permission_resolved: |tool_name| format!("{tool_name} 权限已处理。"),
            ready: "就绪。",
            recovering_stream: "正在恢复中断的模型流...",
            retrying_stream: "正在重试模型流...",
            session_resumed: "Session 已恢复。",
            target_changed: |action| format!("目标 {action}。"),
            thinking: "思考中...",
            tool_completed: |tool_name| format!("工具 {tool_name} 已完成。"),
            tool_failed: |tool_name| format!("工具 {tool_name} 失败。"),
            tool_pending: |tool_name| format!("工具 {tool_name} 等待中。"),
            tool_running: |tool_name| format!("工具 {tool_name} 运行中。"),
            turn_failed: "本轮失败。",
        },
        terminal: TuiTerminalCopy {
            requires_interactive: "TUI 需要交互式终端。",
            starting: "正在启动 ZCode… Ctrl+C 退出",
        },
        transcript: TuiTranscriptCopy {
            compact: TuiTranscriptCompactCopy {
                completed: "上下文已压缩",
                failed: "上下文压缩失败",
                interrupted: "上下文压缩已中断",
                retry: |command| format!("Ctrl-R 重试 {command}"),
                retrying: |&TuiTranscriptCompactRetryingInput {
                               attempt,
                               max_attempts,
                           }| {
                    if max_attempts > 0 {
                        format!("正在重试压缩上下文（{attempt}/{max_attempts}）")
                    } else {
                        "正在重试压缩上下文".to_owned()
                    }
                },
                skipped: "上下文已是最新，无需压缩",
                started: "正在压缩上下文",
            },
            roles: TuiTranscriptRolesCopy {
                agent: "Agent",
                system: "System",
                user: "User",
            },
            thought: TuiTranscriptThoughtCopy {
                complete: "思考",
                thinking: "思考中...",
            },
            title: "对话",
            workflow: TuiTranscriptWorkflowCopy {
                actors: "actors：",
                actor_row: |&TuiTranscriptWorkflowActorRowInput { name, status }| {
                    format!("{name} - {status}")
                },
                usage: |&TuiTranscriptWorkflowUsageInput { spent_tokens }| {
                    format!("用量：{spent_tokens} tokens")
                },
                collapsed: |&TuiTranscriptWorkflowCollapsedInput {
                                label,
                                status,
                                nodes_settled,
                                nodes_total,
                            }| {
                    format!("工作流 {label} - {status}（{nodes_settled}/{nodes_total} 步）")
                },
                error: |message| format!("错误：{message}"),
                expand_hint: "+ 展开",
                collapse_hint: "- 收起",
                log: "日志：",
                nodes: |&TuiTranscriptWorkflowNodesInput {
                            nodes_settled,
                            nodes_total,
                        }| {
                    format!("已结算 {nodes_settled}/{nodes_total} 步")
                },
                result: |preview| format!("结果：{preview}"),
                status: TuiTranscriptWorkflowStatusCopy {
                    completed: "已完成",
                    errored: "出错",
                    pending: "待启动",
                    running: "运行中",
                    stopped: "已停止",
                },
                stop_reason: TuiTranscriptWorkflowStopReasonCopy {
                    user: "你停止的",
                    model: "代理停止的",
                    provider: "模型侧错误",
                    interrupted: "进程已退出",
                    superseded: "已被调整后的 run 替代",
                },
                truncated: "（已截断\u{2014}\u{2014}完整事实在 run 的事件日志里）",
                interrupted_notice: |&TuiTranscriptWorkflowInterruptedNoticeInput {
                                         label,
                                         run_id,
                                     }| {
                    format!("工作流 {label} 被打断，可恢复：/dwf resume {run_id}")
                },
            },
        },
        selection: TuiSelectionCopy {
            default_help: "Enter 选择，Esc 取消",
            disabled: |reason| format!(" [已禁用：{reason}]"),
            filter_line: |&TuiSelectionFilterLineInput { filter, help }| {
                format!(
                    "筛选: {} | {}",
                    if filter.is_empty() { "-" } else { filter },
                    help.unwrap_or("Enter 选择，Esc 取消")
                )
            },
            no_filter: "-",
        },
        file_mention: TuiFileMentionCopy {
            empty: "没有匹配的工作区路径。",
            loading: "正在读取工作区路径...",
            row: |&TuiFileMentionRowInput { path, selected }| {
                format!("{} {path}", if selected { ">" } else { " " })
            },
            title: "文件",
        },
        slash: TuiSlashCopy {
            title: "命令",
            row: |&TuiSlashRowInput {
                      name,
                      selected,
                      summary,
                  }| {
                format!("{} /{name}  {summary}", if selected { ">" } else { " " })
            },
        },
    },
};
