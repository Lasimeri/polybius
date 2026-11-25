//! Port of `apps/zcode-cli/packages/i18n/src/locales/fa.ts`: the Persian catalog.
//!
//! The catalog is the static `FA_IR` (the TypeScript constant `faIR`). Every text is
//! byte-identical to the TypeScript; the catalog functions are non-capturing closures that
//! the compiler turns into `fn` pointers. The zero width non-joiner (U+200C) is written as
//! `\u{200c}` in the strings and as the `{zwnj}` argument in the raw `--help` text.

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

/// The Persian catalog.
pub static FA_IR: ZCodeCopy = ZCodeCopy {
    locale: SupportedLocale::FaIr,
    cli: CliCopy {
        errors: CliErrorsCopy {
            locale_unsupported: |value| {
                format!(
                    "مقدار --locale پشتیبانی نمی\u{200c}شود: {value}. زبان\u{200c}های پشتیبانی\u{200c}شده: en-US، zh-CN، fa-IR، auto."
                )
            },
        },
        help: |version| {
            let zwnj = '\u{200c}';
            format!(
                r#"zcode {version}

طرز استفاده:
  zcode [command] [options]

بدون هیچ دستوری، zcode رابط ترمینالی تمام{zwnj}صفحه (TUI) را باز می{zwnj}کند.

دستورها:
  app-server اجرای سرور app استاندارد io مبتنی بر ZCode Protocol
  commands   فهرست دستورهای اسلش سفارشی (`commands list`)
  doctor     بررسی فرضیات runtime و بسته{zwnj}بندی
  login [zai|bigmodel]  ورود از طریق مجوزدهی مرورگر
  logout     حذف اطلاعات ورود مشترک Z.AI
  plugins    مدیریت افزونه{zwnj}ها و بازار افزونه{zwnj}ها (`plugins list|install|uninstall|enable|disable|update|validate|marketplace ...`؛ نام مستعار: plugin)
  skills     فهرست مهارت{zwnj}های محلی (`skills list`)
  tui        باز کردن رابط ترمینالی
  version    نمایش نسخه CLI

گزینه{zwnj}ها:
  -h, --help       نمایش راهنما
  -v, --version    نمایش نسخه
  -p, --prompt <text>  اجرای یک پرامپت بدون باز کردن TUI
  --enable-workflow  فعال{zwnj}سازی گردش{zwnj}کارهای پویا برای --prompt یا --target (پیش{zwnj}فرض: غیرفعال)
  --memory-bench   همراه --prompt، استخراج خودکار حافظه را فعال می{zwnj}کند و پیش از خروج منتظر می{zwnj}ماند (نیازمند فعال بودن حافظه)
  --browser-use <mode> فعال{zwnj}سازی بک{zwnj}اند Browser Use (پشتیبانی{zwnj}شده: headless)
  --surface <surface>  سطح نمایش برای پرامپت{zwnj}های headless و app-server: terminal یا desktop
  --browser-executable <path> مسیر اجرایی Chrome/Chromium برای Browser Use در حالت headless
  --attach <path>  پیوست یک فایل محلی به --prompt؛ برای چند فایل تکرار شود
  --cwd <path>     اجرای این دستور از پوشه داده{zwnj}شده
  --disallowed-tools, --disallowedTools <tools...>
    حذف کامل ابزارها فقط برای اجرای فعلی پرامپت/TUI؛ تنظیمات ذخیره{zwnj}شده تغییر نمی{zwnj}کند.
    نام ابزارها با کاما یا فاصله جدا شود، مثلاً "Bash Edit".
    الگوی "Bash(git *)" کل Bash را حذف می{zwnj}کند؛ تطبیق بر اساس محتوای دستور انجام نمی{zwnj}شود.
  --force-mcs      اجبار پیش{zwnj}نمایش سیستمی میانه{zwnj}گفتگو برای فراهم{zwnj}کننده{zwnj}های Anthropic
  --locale <locale>  زبان رابط کاربری: en-US، zh-CN، fa-IR یا auto
  --mode <mode>    حالت مجوز برای پرامپت{zwnj}ها: build، edit، plan یا yolo (پیش{zwnj}فرض yolo برای --prompt)
  --resume <sessionId>  ازسرگیری نشست ذخیره{zwnj}شده با شناسه sessionId (sess_...)
  --target <text>  اجرای هدف یا تنظیم هدف نشست در حالت headless
  --target-replace جایگزینی هدف نشستی که پیش{zwnj}تر با --target تنظیم شده است
  -c, --continue        ازسرگیری آخرین نشست پوشه جاری
  --json           چاپ JSON قابل{zwnj}پردازش ماشین در دستورهای پشتیبانی{zwnj}شده
  --no-browser     چاپ نشانی OAuth بدون باز کردن مرورگر
  --no-color       غیرفعال کردن رنگ{zwnj}های ANSI
  --verbose        چاپ جزئیات تشخیصی بیشتر

دستورهای اسلش:
  /help [command]       نمایش راهنمای دستورهای اسلش
  /login                انتخاب ورود Z.AI یا BigModel از طریق مرورگر
  /logout               حذف اطلاعات ورود مشترک Z.AI
  /compact [instructions]  فشرده{zwnj}سازی گفت{zwnj}وگوی فعلی
  /expert [status|resume|stop|<task>]  اجرا یا مدیریت گردش{zwnj}کار متخصص
  /dwf [list|cancel|resume]  فهرست، لغو یا ازسرگیری اجراهای گردش{zwnj}کار پویا
  /fork [latest|checkpointId]  ایجاد نشست جدید از یک نقطه بازیابی فضای کاری
  /mcp [list|status|connect|disconnect]  نمایش یا مدیریت سرورهای MCP
  /mode [mode]          نمایش یا تغییر حالت مجوز: build، edit، plan یا yolo
  /model [id]           نمایش یا تغییر مدل نشست جاری
  /new                  شروع نشست تازه در TUI
  /resume [sessionId]   ازسرگیری نشست با شناسه sessionId؛ بدون شناسه، آخرین نشست پوشه جاری
  /rewind [latest|checkpointId]  نمایش آخرین نقطه بازیابی یا بازگردانی فایل{zwnj}های فضای کاری
  /skill [name] [task]  فهرست مهارت{zwnj}ها، یا اجبار پرامپت بعدی به بارگذاری یکی از آن{zwnj}ها
  /goal [action]        نمایش یا تنظیم هدف نشست جاری
"#
            )
        },
    },
    tui: TuiCopy {
        copy: TuiCopyCopy {
            copied: "متن انتخاب\u{200c}شده در کلیپ\u{200c}بورد کپی شد.",
            failed: "کپی متن انتخاب\u{200c}شده ممکن نشد.",
            unavailable: "کپی با کلیپ\u{200c}بورد متنی در این ترمینال در دسترس نیست.",
        },
        effort: TuiEffortCopy {
            disabled: "غیرفعال",
            enabled: "فعال",
        },
        input: TuiInputCopy {
            active_status_hint: "esc برای قطع",
            busy_placeholder: "برای صف\u{200c}شدن ورودی، تایپ کنید",
            placeholder: "پرامپت را تایپ کنید",
            queued_more: |count| format!("+ {count} مورد دیگر در صف"),
            queued_submit_hint: "پس از فراخوانی بعدی ابزار ارسال می\u{200c}شود.",
            queued_title: |count| format!(" صف ({count}) "),
            title: "ورودی",
            no_history_source: "منبع تاریخچه ورودی پیکربندی نشده است.",
            no_previous_input: "برای این پروژه ورودی قبلی وجود ندارد.",
            restored_previous_input: "ورودی قبلی بازیابی شد.",
            restored_previous_input_with_attachments: |count| {
                format!("ورودی قبلی همراه با {count} پیوست بازیابی شد.")
            },
            restore_previous_input_failed: "بازیابی ورودی قبلی ممکن نشد.",
            type_prompt: "پرسش را تایپ کنید و Enter بزنید.",
        },
        login_required: TuiLoginRequiredCopy {
            help: "با /model مدل\u{200c}ها را ببینید، یا با /login به حساب Coding Plan وصل شوید.",
            message: "هیچ مدلی در دسترس نیست. یک فراهم\u{200c}کننده پیکربندی کنید یا با /login وارد شوید.",
            status: "هیچ مدلی در دسترس نیست. یک فراهم\u{200c}کننده پیکربندی کنید یا با /login وارد شوید.",
            title: "پیکربندی مدل لازم است",
        },
        login_setup: TuiLoginSetupCopy {
            empty_message: "هیچ گزینه ورودی در دسترس نیست.",
            help: "با Up/Down انتخاب کنید و با Enter تأیید کنید.",
            options: TuiLoginSetupOptionsCopy {
                bigmodel_api_key: TuiLoginSetupOptionsBigmodelApiKeyCopy {
                    input_primary: "کلید API مربوط به BigModel Coding Plan را وارد کنید",
                    input_secondary: "کلید را اینجا بچسبانید؛ هنگام تایپ پنهان می\u{200c}ماند.",
                    primary: "کلید API مربوط به BigModel Coding Plan",
                    secondary: "چسباندن دستی کلید API مربوط به Coding Plan.",
                },
                bigmodel_oauth: TuiLoginSetupOptionsBigmodelOauthCopy {
                    pending_primary: "در انتظار تأیید BigModel",
                    pending_secondary: "ورود را در مرورگر کامل کنید. تأیید به\u{200c}صورت خودکار شناسایی می\u{200c}شود.",
                    primary: "BigModel Coding Plan",
                    secondary: "باز کردن ورود مرورگری؛ تأیید به\u{200c}صورت خودکار شناسایی می\u{200c}شود.",
                },
                zai_api_key: TuiLoginSetupOptionsZaiApiKeyCopy {
                    input_primary: "کلید API مربوط به Z.AI Coding Plan را وارد کنید",
                    input_secondary: "کلید را اینجا بچسبانید؛ هنگام تایپ پنهان می\u{200c}ماند.",
                    primary: "کلید API مربوط به Z.AI Coding Plan",
                    secondary: "چسباندن دستی کلید API مربوط به Coding Plan.",
                },
                zai_oauth: TuiLoginSetupOptionsZaiOauthCopy {
                    pending_primary: "در انتظار تأیید Z.AI",
                    pending_secondary: "ورود را در مرورگر کامل کنید. پس از پایان تأیید ادامه می\u{200c}دهم.",
                    primary: "Z.AI Coding Plan",
                    secondary: "باز کردن ورود مرورگری و ساخت کلید API مربوط به Coding Plan.",
                },
            },
            pending: TuiLoginSetupPendingCopy {
                cancel_status: "ورود لغو شد. یک روش پیکربندی انتخاب کنید.",
                help: "Esc لغو می\u{200c}کند و به انتخاب روش پیکربندی برمی\u{200c}گردد.",
                status: "در انتظار تأیید مرورگر...",
            },
            input: TuiLoginSetupInputCopy {
                cancel_status: "ورود کلید API لغو شد. یک روش پیکربندی انتخاب کنید.",
                clear_status: "ورودی کلید API پاک شد.",
                empty_status: "کلید API الزامی است.",
                help: "Enter کلید را ذخیره می\u{200c}کند. Esc به انتخاب روش پیکربندی برمی\u{200c}گردد.",
                placeholder: "کلید API را بچسبانید",
                status: "کلید API را وارد کنید و Enter بزنید.",
                submit_status: "در حال ذخیره کلید API...",
            },
            prompt: "یک روش ورود یا پیکربندی کلید API را انتخاب کنید.",
            response: "روش پیکربندی فراهم\u{200c}کننده Coding Plan را انتخاب کنید.",
            title: "پیکربندی Coding Plan",
        },
        model: TuiModelCopy {
            request_failed: |message| format!("درخواست مدل ناموفق بود: {message}"),
            response_received: "پاسخ مدل دریافت شد.",
            response_received_with_tokens: |tokens| format!("پاسخ مدل دریافت شد. {tokens} توکن."),
            retry_scheduled: |&TuiModelRetryScheduledInput {
                                  attempt,
                                  delay,
                                  max_attempts,
                                  reason,
                              }| {
                format!(
                    "تلاش مجدد درخواست مدل {attempt}/{} پس از {delay}: {reason}",
                    max_attempts.saturating_sub(1).max(1)
                )
            },
            stream_stalled: "جریان خروجی مدل متوقف شد.",
        },
        sidebar: TuiSidebarCopy {
            subagents: TuiSidebarSubagentsCopy {
                title: "ایجنت\u{200c}های فرعی",
                empty: "هنوز ایجنت فرعی\u{200c}ای نیست.",
                empty_output: "هنوز خروجی\u{200c}ای نیست.",
                back: "← گفت\u{200c}وگوی اصلی",
                readonly: "فقط\u{200c}خواندنی · Esc برای بازگشت",
                loading: "در حال بارگذاری خروجی ایجنت فرعی...",
                unavailable: "خروجی ایجنت فرعی در دسترس نیست.",
                retry: "تلاش دوباره",
                more: "بارگذاری بیشتر",
                pending_main: "گفت\u{200c}وگوی اصلی به ورودی شما نیاز دارد \u{2014} برای پاسخ برگردید",
                ended: |count| format!("پایان\u{200c}یافته ({count})"),
                status: TuiSidebarSubagentsStatusCopy {
                    running: "در حال اجرا",
                    waiting: "در انتظار ورودی",
                    blocked: "مسدود",
                    success: "کامل شد",
                    failed: "ناموفق",
                    cancelled: "لغو شد",
                    lost: "گم\u{200c}شده",
                },
            },
            api: TuiSidebarApiCopy {
                empty: "هنوز فراخوانی API\u{200c}ای نیست.",
                model: "مدل",
                more: |count| format!("+{count} مورد بیشتر"),
                requests: "درخواست\u{200c}ها",
                server: "سرور",
            },
            cache: TuiSidebarCacheCopy {
                hit: "hit",
                last_hit: "آخرین hit",
                last_miss: "آخرین miss",
                read_write: |&TuiSidebarCacheReadWriteInput { read, write }| {
                    format!("{read} خواندن / {write} نوشتن")
                },
                total: "مجموع",
            },
            context: TuiSidebarContextCopy {
                cache: "کش",
                cache_read_write: "خواندن/نوشتن کش",
                input_output: "ورودی/خروجی",
                reason: "استدلال",
                tokens: "توکن\u{200c}ها",
                used: "مصرف\u{200c}شده",
                window: "پنجره",
            },
            modified_files: TuiSidebarModifiedFilesCopy {
                empty: "هنوز تغییری در فایل\u{200c}ها نیست.",
                more: |count| format!("+{count} فایل بیشتر"),
            },
            mcp: TuiSidebarMcpCopy {
                empty: "هیچ سرور MCP\u{200c}ای پیکربندی نشده است.",
                load_failed: "وضعیت MCP در دسترس نیست.",
                loading: "در حال بارگذاری وضعیت MCP...",
                more: |count| format!("+{count} مورد بیشتر"),
                servers: "سرورها",
                status: TuiSidebarMcpStatusCopy {
                    connected: "متصل",
                    connecting: "در حال اتصال",
                    disabled: "غیرفعال",
                    disconnected: "قطع\u{200c}شده",
                    failed: "ناموفق",
                    untrusted: "غیرمطمئن",
                },
                summary: |&TuiSidebarMcpSummaryInput { connected, total }| {
                    format!("{connected}/{total} متصل")
                },
                tools: |count| format!("{count} ابزار"),
            },
            request: TuiSidebarRequestCopy {
                complete: "کامل",
                error: "خطا",
                error_with_status: |status_code| format!("خطا {status_code}"),
                pending: "در انتظار",
            },
            status: TuiSidebarStatusCopy { last: "آخرین" },
            run: TuiSidebarRunCopy {
                draft: "پیش\u{200c}نویس",
                draft_chars: |count| format!("{count} نویسه"),
                draft_empty: "خالی",
                messages: "پیام\u{200c}ها",
                mode: "حالت",
                model: "مدل",
                provider: "فراهم\u{200c}کننده",
                thought: "تفکر",
                trace: "Trace",
                turn: "نوبت",
                workspace: "فضای کاری",
            },
            sections: TuiSidebarSectionsCopy {
                apis: "APIها",
                context: "زمینه",
                mcp: "MCP",
                modified_files: "فایل\u{200c}های تغییریافته",
                run: "اجرا",
                status: "وضعیت",
                todos: "کارها",
            },
            shell_subtitle: "پوسته OpenTUI",
            title: "نوار کناری",
            todos: TuiSidebarTodosCopy {
                empty: "هنوز کاری نیست.",
                more: |count| format!("+{count} مورد بیشتر"),
                progress: "پیشرفت",
            },
        },
        status: TuiStatusCopy {
            compact_failed: "فشردن زمینه ناموفق بود.",
            compacted: "گفت\u{200c}وگو فشرده شد.",
            compacting: "در حال فشردن زمینه...",
            interrupted_stream_discarded: "جریان قطع\u{200c}شده مدل دور انداخته شد.",
            model_calling: "در حال فراخوانی مدل...",
            permission_requested: |tool_name| format!("درخواست مجوز برای {tool_name}."),
            permission_resolved: |tool_name| format!("مجوز {tool_name} بررسی شد."),
            ready: "آماده.",
            recovering_stream: "در حال بازیابی جریان قطع\u{200c}شده مدل...",
            retrying_stream: "در حال تلاش مجدد جریان مدل...",
            session_resumed: "نشست ازسرگرفته شد.",
            target_changed: |action| format!("هدف {action}."),
            thinking: "در حال تفکر...",
            tool_completed: |tool_name| format!("ابزار {tool_name} کامل شد."),
            tool_failed: |tool_name| format!("ابزار {tool_name} ناموفق بود."),
            tool_pending: |tool_name| format!("ابزار {tool_name} در انتظار است."),
            tool_running: |tool_name| format!("ابزار {tool_name} در حال اجراست."),
            turn_failed: "این نوبت ناموفق بود.",
        },
        terminal: TuiTerminalCopy {
            requires_interactive: "TUI به یک ترمینال تعاملی نیاز دارد.",
            starting: "در حال راه\u{200c}اندازی ZCode... برای خروج Ctrl+C",
        },
        transcript: TuiTranscriptCopy {
            compact: TuiTranscriptCompactCopy {
                completed: "زمینه فشرده شد",
                failed: "فشردن زمینه ناموفق بود",
                interrupted: "فشردن زمینه قطع شد",
                retry: |command| format!("برای تلاش مجدد {command} کلید Ctrl-R"),
                retrying: |&TuiTranscriptCompactRetryingInput {
                               attempt,
                               max_attempts,
                           }| {
                    if max_attempts > 0 {
                        format!("تلاش مجدد فشردن زمینه ({attempt}/{max_attempts})")
                    } else {
                        "تلاش مجدد فشردن زمینه".to_owned()
                    }
                },
                skipped: "زمینه به\u{200c}روز است؛ فشردنی لازم نیست",
                started: "در حال فشردن زمینه",
            },
            roles: TuiTranscriptRolesCopy {
                agent: "ایجنت",
                system: "سیستم",
                user: "کاربر",
            },
            thought: TuiTranscriptThoughtCopy {
                complete: "تفکر",
                thinking: "در حال تفکر...",
            },
            title: "گفت\u{200c}وگو",
            workflow: TuiTranscriptWorkflowCopy {
                actors: "عوامل:",
                actor_row: |&TuiTranscriptWorkflowActorRowInput { name, status }| {
                    format!("{name} - {status}")
                },
                usage: |&TuiTranscriptWorkflowUsageInput { spent_tokens }| {
                    format!("مصرف: {spent_tokens} توکن")
                },
                collapsed: |&TuiTranscriptWorkflowCollapsedInput {
                                label,
                                status,
                                nodes_settled,
                                nodes_total,
                            }| {
                    format!("گردش کار {label} - {status} ({nodes_settled}/{nodes_total} گام)")
                },
                error: |message| format!("خطا: {message}"),
                expand_hint: "+ برای باز کردن",
                collapse_hint: "- برای بستن",
                log: "گزارش:",
                nodes: |&TuiTranscriptWorkflowNodesInput {
                            nodes_settled,
                            nodes_total,
                        }| {
                    format!("{nodes_settled}/{nodes_total} گام نهایی شد")
                },
                result: |preview| format!("نتیجه: {preview}"),
                status: TuiTranscriptWorkflowStatusCopy {
                    completed: "کامل شد",
                    errored: "خطا داد",
                    pending: "در انتظار",
                    running: "در حال اجرا",
                    stopped: "متوقف شد",
                },
                stop_reason: TuiTranscriptWorkflowStopReasonCopy {
                    user: "توسط شما",
                    model: "توسط ایجنت",
                    provider: "خطای مدل",
                    interrupted: "فرایند خارج شد",
                    superseded: "با اجرای اصلاح\u{200c}شده جایگزین شد",
                },
                truncated: "(بریده شد \u{2014} تاریخچه کامل در دفتر رویداد اجرا)",
                interrupted_notice: |&TuiTranscriptWorkflowInterruptedNoticeInput {
                                         label,
                                         run_id,
                                     }| {
                    format!("گردش کار {label} قطع شد و قابل ازسرگیری است: /dwf resume {run_id}")
                },
            },
        },
        selection: TuiSelectionCopy {
            default_help: "Enter انتخاب، Esc لغو",
            disabled: |reason| format!(" [غیرفعال: {reason}]"),
            filter_line: |&TuiSelectionFilterLineInput { filter, help }| {
                format!(
                    "پالایه: {} | {}",
                    if filter.is_empty() { "-" } else { filter },
                    help.unwrap_or("Enter انتخاب، Esc لغو")
                )
            },
            no_filter: "-",
        },
        file_mention: TuiFileMentionCopy {
            empty: "مسیری در فضای کاری مطابقت ندارد.",
            loading: "در حال بارگذاری مسیرهای فضای کاری...",
            row: |&TuiFileMentionRowInput { path, selected }| {
                format!("{} {path}", if selected { ">" } else { " " })
            },
            title: "فایل\u{200c}ها",
        },
        slash: TuiSlashCopy {
            title: "دستورها",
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
