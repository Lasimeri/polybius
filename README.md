# polybius

A Rust port of [ZCodium](https://github.com/ZCodium-project/ZCodium) (itself a fork of ZCode), an AI coding agent, as one program with a hand-written terminal interface.

**Status: work in progress.** What runs today is `polybius chat` and `polybius -p`, the original's headless prompt mode (see "The headless mode" below). `polybius chat` is a terminal chat screen that drives one model through the agent's turn loop, with file, shell, search, web, todo, question, plan, skill, background-task and subagent tools, agent profiles you write as files, tools of MCP servers, the original's configuration files, permission modes, context compaction, saved sessions with checkpoints, and a built-in long-term memory. All 17 tools of the original are offered and work (Read, Write, Edit, Bash, TodoWrite, TodoRead, AskUserQuestion, EnterPlanMode, ExitPlanMode, WebFetch, ReadSessionContext, Skill, TaskOutput, TaskStop, Agent, SendMessage, ReplyToChannel; ReplyToChannel only refuses, there is no channel); Glob and Grep come from its alternate tool set. Not ported yet: providers that speak another API than chat completions, a rewind of the conversation to an earlier message in the screen (the runtime's own compiles), and the remaining screens of the original. Under the screen, the original's runtime object and its agent loop are being ported one to one (the `crates/zc-core` row of the table below): the object constructs and runs whole turns in tests whose expected values come from running the original, and with the experimental switch `--runtime` the chat screen runs its prompt turns on it (off by default; see "The runtime switch" below).

Verified on 2026-12-30: `cargo clippy --workspace --all-targets` is clean and `cargo test --workspace` gives 5,860 passed, 0 failed, 3 ignored. Two tests of `zc-bootstrap` are known to fail now and then while the machine is under load: `a_waiter_that_is_cancelled_reaches_no_builder` failed in 1 of the 108 recorded verification runs that hold it, and `an_agent_gets_the_workspace_identity_of_the_moment` in none of them but once in a run beside them; their causes are not found yet. The chat screen was run against a live model on a llama.cpp server (this list dates from 2026-12-02): every tool in the table below except ReplyToChannel, the approval panel, the plan review, the yolo switch, background commands and their stop on Escape and on exit, completion notices, the input queue, subagents (foreground, background, messages both ways), agent profiles of the user and of a project, the view of a subagent's transcript while it runs and after a reopen, saving and reopening a session, generated titles, the per-project mode, the input history across a restart, a rewind that refuses a file edited by hand, a manual and an automatic compaction, the auto-compact settings and the guard at a full context, a stored grant and an Edit without a fresh Read across a restart, a start from a configuration file that declares a provider, the instruction files of the original, `/locale`, `/model` and `/effort` with their saves, and an MCP tool call and its timeout on a stand-in stdio server. Not run against a real MCP server.

## The chat screen

```
cargo run --offline --locked --release -p polybius -- chat --base-url http://127.0.0.1:8080/v1
```

`polybius chat` talks to one model over the OpenAI chat-completions wire format (a local llama.cpp server, for example). It is drawn with the hand-written terminal engine in the layout of the original's terminal interface.

### The agent loop

- A turn is a chain of steps: the model answers or calls tools, reads their results and goes on until it answers without a tool.
- Every step has its own thinking row, with the tool calls drawn between them. The rows fold and unfold (F3 for all, a click for one).
- Escape stops the request and a running tool, together with everything the tool started, background commands included. Leaving the screen stops them too.
- Live numbers: tokens and tokens per second while generating, prompt speed, context use. With a llama.cpp server the screen reads the server's own timings.
- A prompt sent while a turn is running is queued (a panel shows the queue) and starts the next turn when the running one ends; after Escape or a failure the queued text comes back into the input box. The original's terminal interface drops queued input at the end of the turn; this screen does not. A slash command typed during a turn is queued with the prompts and runs in typed order when the turn ends; only `/model` and `/effort` answer at once (the running turn keeps its model and level, the next turn has the new ones). The original queues the same commands and drops them with the rest of its queue.
- When a background command ends, the model is told: during a turn with the next request, otherwise a turn starts by itself.
- The system prompt is the ported one of the original. The text of `~/CLAUDE.md` or `~/AGENTS.md` goes with it as your default instructions; `--system` replaces the body of the prompt.

### Tools

| Tool | What it does | Asks first in build mode |
|---|---|---|
| Read | reads a text file, with line numbers, offset and limit | no |
| Glob | finds files by pattern, newest first | no |
| Grep | searches file contents; runs `rg` when it is installed, a built-in engine otherwise | no |
| Write | writes a file | yes |
| Edit | replaces text in a file; the diff is shown in the tool row | yes |
| Bash | runs a command in your own shell, in the directory the screen was started in; a `cd` inside the project carries over to the next command. With `run_in_background`, or when a command outlasts its time limit, it goes on in the background and writes its output to a file; when it ends, the model is told | yes, unless the command only reads (`ls -la`, `cat f \| grep x`) |
| TaskOutput, TaskStop | read the output of a background command, wait for it, or stop it (the whole process group) | no |
| TodoWrite, TodoRead | the task list of the conversation, shown in the sidebar | no |
| AskUserQuestion | asks you a question with up to four options and a free answer; a panel takes the place of the input box | it is the question |
| EnterPlanMode, ExitPlanMode | switch plan mode on, and hand the finished plan to you for review: the plan is shown as text, and you approve it, type feedback for a revised plan, or decline; the approved plan is written to `.zcode/plans/` in the project | the review is the question |
| WebFetch | fetches a page over HTTPS, turns it into markdown and answers a question about it with the model; local and private addresses are refused | yes, except a built-in list of documentation hosts |
| ReadSessionContext | reads an earlier saved session; the screen saves no sessions yet, so every id answers "not found" | no |
| Skill | loads a skill (`SKILL.md`) from `~/.polybius/skills`, `~/.agents/skills`, or `.polybius/skills`, `.zcode/skills` and `.agents/skills` in the project; the available skills are listed to the model at the start | no |
| Agent | starts a subagent for a task: a child conversation with its own turn loop and the same tools except Agent, SendMessage and the plan tools, plus a tool to send a message to its parent. Two built-in types, general-purpose and Explore (read-only search), and the profiles you define (below). In the foreground the call waits for the answer; with `run_in_background` the subagent runs on while the conversation goes on, and its answer starts a turn by itself. The transcript shows the call and its result, the sidebar the running and ended subagents, and a click on one (or `/agents N`) opens its own transcript; a subagent's approval question names the subagent. TaskOutput and TaskStop work on a background subagent; Escape and leaving the screen stop it | no (the subagent's own calls ask as usual) |
| SendMessage | sends a message to a subagent: a running one reads it with its next request, an ended one is resumed in the background with its earlier conversation | no |
| ReplyToChannel | a reply to a chat channel; the screen has no channel, so it refuses with the original's text | no |
| MemoryRecall, MemorySearch, MemoryRemember, MemorySessions, MemoryStats | the built-in memory (below) | no |
| `mcp__SERVER__TOOL` | the tools of the MCP servers you declared (below) | yes; the yolo switch runs them |

### Permission modes and the yolo switch

- **Build** (the default): reads run, and so do shell commands that only read; a tool that writes a file, runs any other command or fetches a page asks first. A panel takes the place of the input box: allow once, always allow in this project, deny. "Always allow in this project" grants the whole tool until the screen exits. That is a deliberate difference from the original, which stores a command or path pattern. With saved sessions on, the grant is stored for the project directory and holds in later runs; `/permissions` lists the stored grants and `/permissions remove TOOL` takes one back.
- **Yolo** (F5, `/yolo`, or `--yolo` at start; each press switches it on or off): tool calls run without asking, except dangerous commands, which still ask once per call: `rm` with recursive and force options, the destructive `git` subcommands, `find -delete`, `dd`, `mkfs`, `mount`, `rsync --delete` and their kind. This is the original's `guarded` mode.
- **Plan**: only reads; the model works out a plan and hands it to you with ExitPlanMode. Plan mode sits on top of the mode you were in, which comes back when the plan is approved.
- **Unrestricted** (the original's `yolo`): nothing asks.
- Shift+Tab cycles through the modes, `/mode` lists and switches them, `--mode` and `POLYBIUS_MODE` set the mode at start.
- With saved sessions on, the mode last chosen in a project is stored (yolo included) and is the mode the screen starts in for that project; a mode given at start wins and is not stored.

Command lines are read by a full shell parser (a port of the `unbash` package the original uses): quotes, pipes, lists, substitutions, redirections, compound commands. A command line counts as read-only when every command in it is on the original's read-only list and nothing is written. One deliberate difference: the original's parser silently stops at some words (`fi`, `done`, `then`, `)` or `;;` where no command can start, and the words `toString` and `valueOf`) and judges only what came before, so it takes `ls; valueOf; rm -rf build` for a read-only line. Here such a line counts as unreadable: it asks in build mode. In yolo mode a line the parser cannot read runs without asking, as in the original; the questions of yolo mode are for dangerous commands the parser does read.

### Saved sessions

- Every turn is written, as it happens, into the session database, which has the original's tables and row shapes: `~/.polybius/cli/db/db.sqlite` (or the path in `POLYBIUS_SESSION_DB_PATH`; the original's names `ZCODE_SESSION_DB_PATH` and `ZCODE_SESSION_DB` are read too). The file is created at the first prompt.
- `polybius chat -c` (or `--continue`) reopens the newest session of the directory, `--resume ID` a named one: the transcript, the todo list, the mode and the conversation the model sees come back.
- Saved besides the conversation, in the original's tables: a usage row per model step, tool call and turn; the input history (Up and Down recall earlier prompts of the project, across restarts); a generated title for each session (asked from the model after the first prompt; shown in the `/resume` list); a subagent's own conversation as a child session (so a reopened session can still message an ended subagent); the queue of prompts and notices.
- Checkpoints: after every successful Write or Edit of a saved session, the file as it was before is kept under `~/.polybius/cli/artifacts`. `/rewind` lists the checkpoints, `/rewind ID` (or `latest`) puts that file back, or removes a file the tool had created. `/fork ID` starts a new session from that point with the conversation up to it. One deliberate difference: a file that changed after its checkpoint is never overwritten or removed; the command refuses it and names it. Snapshots are whole copies and are never deleted, as in the original.
- In the screen: `/resume` opens a menu of the saved sessions of the directory (a selection panel with a filter above the input box; `/continue` with several saved sessions and `--resume` without an id open it too), `/resume ID` reopens a named one, `/new` (or `/clear`) starts a new one.
- `--no-save` or `POLYBIUS_SAVE=off` turns saving off for a run. If the database cannot be opened or written, the screen says so once and goes on unsaved.
- After a reopen the file-read state is back (an Edit needs no fresh Read while the file is unchanged; a file that changed is refused) and Edit rows show their diff again. The screen does not offer a rewind of the conversation itself to an earlier message (the runtime's own compiles, see the `crates/zc-core` row below); `/rewind` restores files.
- A project's stored settings (mode, grants, the auto-compact setting, trusted MCP servers) are kept under the exact directory. One deliberate difference: the original keys them by a shortened form of the path, so that two directories can share them; this port does not.

### Context compaction

- When the conversation fills the model's window, it is summarized by the model and goes on from the summary; the transcript keeps showing everything, with a separator row where it happened.
- Automatic compaction starts at 95 percent of the window by default (194,560 tokens at a 204,800-token window). `/autocompact 75|80|90|95|off` changes it, `--auto-compact` and `POLYBIUS_AUTO_COMPACT` set it at start, and the sidebar shows it. The setting is stored per project. This is a deliberate difference from the original, whose threshold is fixed by a formula (170,800 tokens at that window).
- With `off` nothing is compacted automatically. A guard remains: when the context is within 1,000 tokens of the window, the request is not sent, the screen says so, and the prompt comes back into the input box. The same guard applies when automatic compaction failed three times in a row.
- `/compact [instructions]` (or `/compress`) compacts on demand at any time.
- The window is the one the server reports; `--context-window N` sets it where the server does not.

### MCP servers

- Servers are declared as the original declares them: in `~/.polybius/cli/config.json`, and in `polybius.json` or `.polybius/config.json` of a project (from the git root down to the working directory; the original's `zcode.json` and `.zcode/config.json` are read where the polybius file is absent), under `mcp.servers.NAME` with `command`, `args`, `env`, `cwd`.
- Stdio servers and remote servers are supported. A remote server is declared with `type` (`http` for streamable HTTP, or `sse`), `url`, and optionally `headers` and `oauth`. Servers start with the session, remote ones off the input thread; their tools are offered to the model as `mcp__SERVER__TOOL`.
- A remote server that asks for authorization gets the original's OAuth flow: the authorization address is shown in the transcript and opened in your browser, a listener on localhost takes the answer, and the tokens are kept encrypted in `~/.polybius/v2/credentials.json` (mode 600). Escape ends the wait for one server.
- With a tool call a server, local or remote, is sent what the original sends: the tool name, the arguments, and a `_meta` block with the session id, the turn id, the trace and span ids and the full path of the workspace.
- One deliberate difference: a server declared in a project file never starts without your word. The screen asks once (start once, always in this project, do not start) and asks again when the declaration changes; a cloned project cannot run a command by being opened. Servers of your own user file start without asking. With the yolo switch on, or in Unrestricted mode, a project's server starts for the run without the question, and a notice row says so; a server you refused in the run stays stopped.
- `/mcp list|status|connect|disconnect` and the sidebar show the servers. Leaving the screen stops them with their whole process group.

### Agent profiles and the subagent view

- A profile is a Markdown file with front matter (`name`, `description`, optionally `tools`, `disallowedTools`, `model`, `permissionMode`, `skills`, `background`) and a body; the body is the subagent's prompt. Profiles are read from `~/.polybius/agents/` and from `.polybius/agents/` and `.zcode/agents/` of the project (a profile under `.polybius/` replaces one of the same name under `.zcode/`), at the start and whenever a session is started or reopened.
- A profile with the name of a built-in type replaces it; a project profile replaces a user profile of the same name. `permissionMode` counts only in your own profiles: a project's profile cannot make its subagent skip the approval question.
- A profile's `model` is `provider/model` of your configuration (with `thoughtLevel` for the reasoning level): the subagent then talks to that provider while the conversation stays on its own. A provider, model or level the configuration does not have fails the Agent call with the original's text. Without a configuration the model id goes to the screen's one endpoint.
- A file that cannot be read as a profile is named in a notice row (the original only logs it).
- A click on a subagent in the sidebar opens its transcript in place of the conversation: read-only, growing while the subagent runs, with a row that tells you when the main conversation waits for an answer. Esc returns. `/agents` lists the subagents and `/agents N` opens one without the mouse (an addition of this port). After a reopen the saved subagents open the same way.

### Configuration

- polybius keeps everything it writes in its own directory, `~/.polybius`. It never reads or writes `~/.zcodium` (the original's directory) or `~/.zcode` (the official client's), also when they exist; nothing is shared with either program. A project's own files follow the same rule of names: `.polybius/` and `polybius.json` are read first, the original's `.zcode/` and `zcode.json` where the polybius name is absent (not when the project directory is your home directory), and polybius writes only under its own names: a change to a setting that exists only in the original's file creates the polybius file from that file's content plus the change, and the original's file stays as it is.
- The screen reads configuration in the original's format: `~/.polybius/cli/config.json`, then `polybius.json` and `.polybius/config.json` of the project (from the git root down to the working directory; the original's names where the polybius file is absent), then the original's `ZCODE_*` variables (each can also be written `POLYBIUS_*`, and that name wins), then the screen's own variables and options, which win. A file that is invalid in any key is left out as a whole and named in a notice row.
- A provider and model declared there (the personal provider file `~/.polybius/v2/provider_config.json`, or the older `provider` and `model` keys of `config.json`) are used when no `--base-url` or `--model` is given: endpoint, key, context window, output limit and the request fields of the reasoning level, as the original computes them from its built-in provider rules (bundled as data). Only providers that speak the chat completions API can be used so far; another one is refused with a notice.
- Nothing is read from a provider that you did not select, no model list or account data is downloaded, and the identifying headers of the original are not sent.
- Without any configuration the screen behaves as before: it talks to `--base-url`, `POLYBIUS_BASE_URL` or the default of the build.
- The original's instruction files are sent to the model after the screen's own home file: `~/.polybius/AGENTS.md`, then the nearest `AGENTS.md` from the working directory up to the git root.
- Feature switches: `features.subagent: false` takes the Agent and SendMessage tools away, `features.skill: false` or `skills.enabled: false` the Skill tool and the skill listing. `modelStream.idleTimeoutMs` ends a request whose stream stays silent that long (`Model stream stalled: no event received for Nms.`; the screen does not retry). The proxy and CA settings of `network` apply to model requests and to WebFetch, its timeout to WebFetch.
- Nothing is written when the screen starts; `/locale ID` writes `ui.locale` into the project's polybius file when a project file already declares one (a `zcode.json` is never changed), else into your user file (the screen itself stays English). On a configured provider `/model PROVIDER/MODEL` and `/effort LEVEL` switch for the session and store the choice in `~/.polybius/v2/provider_config.json` (mode 600; the key stands in it as plain text, as in the original). `permission` settings of the files apply; `features.memory: false` or `memory.use: false` in a file turns the built-in memory off.

### Memory

[XKS-Memory](https://github.com/Lasimeri/XKS-Memory) is built in (crate `xksm`, version 1.0.0).

- Every turn of a conversation is stored in the local XKS-Memory store (`~/XKS-memories`, or `XKSM_HOME`) under the harness name `polybius`. Nothing leaves the machine.
- Earlier turns of other sessions that fit a new prompt are recalled and given to the model with the prompt; a dim row says how many.
- The model has five memory tools: recall by words and meaning, exact word search, storing a note, the list of sessions, the state of the store.
- You reach the same with `/memory` (state), `/memory WORDS` (recall), `/memory search WORDS`, `/memory all WORDS` (every harness of the store), `/memory sessions`, `/memory remember TEXT` and `/memory last` (what was recalled for the last prompt).
- `--no-memory` or `POLYBIUS_MEMORY=off` turns it off for a run.
- The store is the one the command line tool and the Claude Code plugin of XKS-Memory use, so its other harnesses and its viewer see these turns too.
- A store of XKS-Memory before 1.0.0 (the file `agents.xksm`) is never opened, changed or moved; a row at the start names it once while the new store is still empty.

### Commands and keys

| Command | |
|---|---|
| `/new`, `/clear` | start a new session |
| `/resume [ID]`, `/continue` | list the saved sessions, or reopen one |
| `/rewind [ID]`, `/fork [ID]` | list the checkpoints, put a file back, or start a new session from a checkpoint |
| `/compact [TEXT]`, `/compress` | summarize the conversation to free context |
| `/autocompact [75\|80\|90\|95\|off]` | show or set when the conversation is compacted automatically |
| `/permissions [remove TOOL]` | list the grants stored for the project, or take one back |
| `/mcp [list\|status\|connect\|disconnect]` | the MCP servers |
| `/agents [N]` | list the subagents of the session, or open the transcript of one |
| `/locale [ID]`, `/language` | show the locales, or store one in the configuration file |
| `/model [ID]` | show the models, or switch |
| `/effort [LEVEL]`, `/variant` | show the reasoning levels of a configured model, or switch |
| `/mode [ID]` | show the permission modes, or switch |
| `/yolo [on\|off]` | yolo on or off |
| `/system [TEXT]` | show or set the custom system prompt; `/system reload` reads the instruction file again |
| `/memory ...` | the built-in memory |
| `/copy`, `/retry` | copy the last answer; send the last prompt again |
| `/help`, `/quit` | list commands and keys; leave |

`/` at the start of a message opens the command list: up and down select, tab fills, enter runs.

| Key | |
|---|---|
| Enter | send |
| Shift+Enter, Ctrl+J | new line |
| Esc | stop the request and the running tool |
| PgUp, PgDn | scroll |
| Up, Down | earlier prompts (of the project, across restarts, when sessions are saved) |
| F2 | mouse: wheel scrolls, or the terminal's own selection |
| F3 | thinking rows folded or shown |
| F4 | sidebar |
| F5 | yolo on or off |
| Shift+Tab | next permission mode |
| Ctrl+C | quit |

### Options

```
polybius chat [--base-url URL] [--model ID] [--system TEXT] [--temperature N] [--top-p N]
              [--max-tokens N] [--theme dark|light] [--thinking shown|folded]
              [--mode build|edit|plan|yolo|guarded] [--yolo] [--no-memory] [--no-home-file]
              [--resume ID] [--continue | -c] [--no-save] [--context-window N]
              [--auto-compact 75|80|90|95|off] [--check] [--runtime]
```

Environment: `POLYBIUS_BASE_URL`, `POLYBIUS_MODEL`, `POLYBIUS_SYSTEM`, `POLYBIUS_API_KEY`, `POLYBIUS_MODE`, `POLYBIUS_MEMORY=off`, `POLYBIUS_SAVE=off`, `POLYBIUS_CONTEXT_WINDOW`, `POLYBIUS_AUTO_COMPACT`, `POLYBIUS_RUNTIME=1`. `--context-window` sets the model's window where the server does not report one (a llama.cpp server does). `polybius chat --check` asks the endpoint for its models and prints them, without opening the screen. A setting the original reads from a variable `ZCODE_X` can be given as `POLYBIUS_X`, which wins when both are set (for example `POLYBIUS_STORAGE_DIR` or `POLYBIUS_SESSION_DB_PATH`).

### The runtime switch (experimental)

`--runtime` or `POLYBIUS_RUNTIME=1` makes the screen run its prompt turns on the one-to-one port of the original's runtime object (`crates/zc-core`) in place of its own loop. It is off by default; without it nothing of the runtime is built.

- The runtime is built at the first prompt, through the ported assembly (`crates/zc-bootstrap`) and the ported model adapter (`crates/zc-adapters`). Its session events come back into the screen through the original's reducer (`crates/zc-tui`), the approval panel answers its permission requests, and Escape cancels its turn.
- `crates/polybius/tests/runtime_screen.rs` runs the built program under a pseudo-terminal on both paths against the same scripted model server and compares what the screen shows: 66 scenarios, among them prompts and tool calls with their approval questions in every permission mode, Escape, prompts and commands typed during a turn, saving and reopening a session, `/rewind` and `/fork`, `/model`, `/compact` and an automatic compaction, subagents with their sidebar section and their view, MCP calls on a stdio server and on a remote one, the question and plan panels, generated titles, skills, the memory commands, and background commands with their stop at exit.
- Where the two paths differ, the runtime path does what the original does: a call you deny stays in the transcript as pending, without a reason row (the screen's own loop shows it as failed with the reason), and a plan you decline with feedback shows no result row; the Reads of one answer are listed before its other calls; every request carries an output limit; without an API key the authorization header is `Bearer none`; and there is no guard of its own at a full context: the screen's guard stops a prompt before it is sent, but a turn that fills the window while it runs goes on sending. The requests are not byte-equal either: the runtime path sends the system prompt and the tool set as the original builds them.
- The screen around the runtime is the same code on both paths: the transcript, the sidebar, the input box, the approval panel, the slash commands, the start of the MCP servers and the built-in memory.
- It has not been run against a live model.

## The headless mode

```
polybius -p "PROMPT" [--output-format text|json|stream-json] [--json] [--mode MODE]
polybius hooks|commands|skills|plugins ...
```

`polybius -p` is the port of the original's `zcode -p`: it sends one prompt, runs the turn on the ported runtime (`crates/zc-core`) through the ported command line and assembly code (`crates/zc-cli`, `crates/zc-bootstrap`), prints the answer and exits. The provider and the model come from the configuration under `~/.polybius`, as in the original. A session is resumed by its id or with `-c`.

- `crates/polybius/tests/headless.rs` runs the built program against a scripted model server and compares standard output, standard error and the exit status with what the original printed in the same case, after ids and times are masked. 81 of 82 recorded cases are equal: plain answers as text and as JSON, a tool call, a write that is refused and one that is allowed, a server error with its retries, wrong options, resuming a session, `/init`, `/workflow`, `/help`, a project's hooks, 13 runs of `/goal`, 23 of custom commands and 22 of `/expert`. The case that differs is the JSON event stream (`--output-format stream-json`), in four values that come from the skills of the original's bundled plugins, which this repository does not contain.
- `polybius hooks` is the original's command for the trust in a project's hooks (grant, review, revoke): 48 recorded runs of the original give the same output and exit status.
- `polybius commands`, `polybius skills` and `polybius plugins` are the original's listing and plugin commands; they are compared with recorded output of the original in the same test file.
- Answered with "not available in this build yet": the original's own interactive screen, its app server and agent server, the storage migration, the internal search, the plugin host and the workflow child. `--browser-use=headless` answers that browser use is not available in this build.
- The original's account login is left out by decision; `/login` says so.
- At its first run it writes the marker file `.polybius-root.json` into `~/.polybius`. The original moves a data directory without its marker aside and starts a new one; this port keeps the directory where it is.
- It has been run against scripted servers only, not against a live model.

## What is here

| Part | State |
|---|---|
| `crates/zc-rt` | threads, cancellation tokens, clocks, mailbox, child processes, signals, pty |
| `crates/zc-json`, `crates/zc-regex` | JSON and regular expressions with JavaScript semantics, and `JSON.parse` with the error texts of the JavaScript engine (recorded under Node.js 26; the original asks for Node.js 24, which was not measured) |
| `crates/zc-schema` | runtime schemas that validate values and emit JSON Schema (replaces zod) |
| `crates/zc-term` | terminal engine: raw mode, cell grid, diffed output, input decoder, layout, widgets, markdown |
| `crates/zc-net` | HTTP/1.1 client and small server, TLS, server-sent events, WebSocket, proxies |
| `crates/zc-libs` | diff, YAML, TOML, semver, cron, time zones, zip, glob, ignore rules, encodings, images, the shell command-line parser, the order of names as the original's `localeCompare` gives it, a comparison in constant time, the functions of the `path` module of Node.js for POSIX paths and of its `os` module that the port calls |
| `crates/zc-option-map`, `zc-shared-types`, `zc-cua` | the first three packages ported from TypeScript; `zc-cua` has since gained the 8 files of the original's Computer Use broker package: 3 are ported (every function that would act answers that Computer Use is not available in this build, as the original's open source does) and 5 are still skeleton |
| `crates/zc-testkit` | pty driver, terminal screen model, golden files |
| `crates/zc-shared` | ported: shared types, settings, both versions of the app-server wire protocol schemas |
| `crates/zc-contracts` | ported: port traits, events and their reducer, tool input shapes, stored message shapes |
| `crates/zc-provider`, `zc-provider-node`, `zc-i18n` | ported: provider configuration and registry, built-in provider cache, string tables |
| `crates/zc-aisdk` | replacement of the AI SDK subset the model adapters call: language model interface, OpenAI-compatible chat provider, the text stream loop, tools, retries, the Anthropic messages provider and the OpenAI responses provider |
| `crates/polybius` | the binary: the chat screen with the agent loop, the approval panel, the permission modes, the subagents, the saved sessions, the compaction, the MCP servers, the loaded configuration and the memory (`chat*.rs`), the experimental switch that runs the turns on the ported runtime (`chat_runtime*.rs`), the headless prompt mode and the hooks command, both handed to `crates/zc-cli` (`main.rs`), and three verification commands |
| `crates/xksm` | XKS-Memory built in: its C core of version 1.0.0 (vendored unchanged under `c/`, compiled by the build script; the store is the core's own directory format), Rust bindings with a generated layout check, and the agent-harness logic (store a turn, recall for a prompt, search, notes, sessions) |
| `crates/zc-core` | partly ported: the tools named above, the shell command analysis with its read-only policy and command registry, the runtime task registry with background task tracking and completion notices, the subagent profiles with the loader of profile files, prompts, tool filter and messages, workspace checkpoints with rewind and fork, context compaction (policy, selection, summary request), MCP tool entries and result formats, the permission service, the dangerous-command matcher, the plan and todo reminders, the system prompt builder, and the one-to-one port of the original's runtime object and agent loop: the object constructs, and a turn runs on it from the queued command through the turn loop, the model step, the tool scheduler and the tool executor to the stored messages; eight end to end turns (a plain answer, a tool call, a cancellation, two prompts in a row, a steered turn, an invalid tool input, a model error, two queued commands) give the results of the original, which were recorded by running it with the same scripted model; compaction (manual, automatic, reactive), resume from the store, the rewind command with its rewind of files and of the conversation, the session fork, MCP tool registration and the subagent runner compile, and so does the runtime's method table (174 methods); 42 of the original's 44 built-in tools are registered on it: the two off-peak tools are left out by decision, and the `js` tool (off by default, as in the original) fails every call because its Node session is not ported; the chat screen runs its turns on it behind the experimental switch `--runtime`; `polybius -p` runs its turn on it; the browser client that the model's JavaScript drives (its command builders, its selection, its facade) is ported and gives the command chains of the original on recorded cases, but nothing reaches it yet: its entry file waits for the Node session; the host's side of a call of the model's JavaScript is ported (the code would run in a `bun` child, one for each call, with frames over three pipes, a budget and a stop) and no program calls it yet; 4 of the crate's 590 files are still skeleton: the browser client's entry, 1 of the Node session (another holds its data types only), and 2 left out by decision (off-peak, telemetry) |
| `crates/zc-adapters` | partly ported: session storage on SQLite (41 modules), the device, network and file-system adapters with file and text search, the HTTP client for web fetches (proxy settings, extra CA bundle, body limit), the command execution adapter (shell selection, output files, time limits, background runs, stopping the whole process group), the skill adapter, the configuration adapters (schema, user and project files, environment, merge), the MCP client for stdio servers (handshake, tool calls, cancellation, reconnect, stopping the process group) and for remote servers (the streamable HTTP and SSE transports, the OAuth flow, the encrypted credential store, the localhost callback listener; a connection that ends is reported with the cause that the original reports: 24 of 32 recorded cases are replayed and equal, the other 8 are tested by hand), the context source adapter (environment facts, project context, instruction files), the sixteen plugin adapter files (marketplaces, sources and the loader, behind the `plugins` command), the browser adapter (session, page snapshot, commands), written over an interface to the browser library and tested against a scripted one: no program loads the real library and no browser is started, the model adapter that sends the runtime's requests through `zc-aisdk` to providers of the chat completions API (58 files ported, 4 account files left out by decision): a streamed request, a non-streamed request and the debug record of model traffic equal the original's on a scripted server (118 compared lines in four tests); 3 of the crate's 248 files are still skeleton, each a small file that only re-exports |
| `crates/zc-tui` | partly ported: the transcript model, the tool and thought rows, the approval panel, the question panel, the plan review, the todo section of the sidebar, the mode switch, the reducer that turns session events into screen state (it makes the same state updates as the original on 19 recorded event streams: 292 events, 443 updates), the input helpers and the pure parts of the submit path, the subagent list with its view and sidebar section, the sidebar with its MCP, modified files and API sections, the selection panel with its text field, and the theme package; all 93 files of the original's package are ported; beside them stands the renderer that the ported interface asks its caller for, a part of the port's own in seven files so far: seven of its ten pieces stand (the screen as cells, the limit of 30 paints a second, the paint thread with the colours of code patches, the input of the terminal, the editor of the input box, the signals that end the interface with the repaint behind a stop and a continue, and the maker over a real terminal, tested on pseudo terminals that the tests open themselves) and the wheel half of the mouse; the clicks, the selection and the terminal's answers to questions are not built, and no command of the program starts this interface yet; the ported views (the transcript rows, the panels, the sidebar, the input, Markdown with coloured code) are tested against recorded output of the original, and none of them is wired into the chat screen yet, which draws with its own code |
| `crates/zc-dwf` | ported: the workflow journal and run types, the ordering reduction of a workflow graph, the text splice of a hole body, and the controller of a provider's concurrency (its cap rises by one after four successes in a row while a request waits, falls to three quarters after a refusal, rests through a cooldown and goes back to its start after five idle minutes; equal to 102 recorded rows and to the original's own 32 test cases; one of its two files of types is partial); a workflow script is parsed by an analyzer that the host program installs through an interface (the analyzer stays JavaScript), and no program installs one yet |
| `crates/zc-bootstrap` | partly ported: the import of the older provider keys of `config.json`, and the assembly of the runtime from the configuration: the runtime configuration, the model factory, the model runtime over the provider registry, the input facade through which a prompt is submitted, the session facade, the subagent observation and session query, the trust check for a project's hooks, and the built-in `/init` and `/workflow` prompts; sixteen steps of the factory that builds the app and the app object itself (all 105 members of its trait stand, the eleven of the dynamic workflows answering nothing yet; of the original's 1,300 lines, 560, 594 to 739 and 1,129 to 1,278 are open, all of them the dynamic workflows), each step equal to recorded cases; the prompt mode of the command line runs on the app that this factory builds (since 2026-12-29); the ten files of the script workflows (the format, the description of a script, its preparation, the child that runs it and the answers to its requests, its tool port and methods), none called by a program yet; the governor of the workflows' concurrency, equal to 90 recorded rows of the original and tested under two threads, with two deliberate differences from the original (it sets no timer of zero, and a waiter that leaves lets the next one in), the browser broker of `node_repl`, the loading of plugins, and the seven files of the review of a workspace's hooks; 185 of the crate's 274 files are still skeleton (54 of the app layer, 63 of protocol version 1, 53 of version 4, 15 others) |
| `crates/zc-services` | partly ported: the services of the original's desktop application, on which every screen beyond the chat rests. 212 of the crate's 429 files are ported (12 of them but for their Windows branches): the data root (ownership marker, initializer, migration), the storage paths, the service logger, the Node environment lookup and the resolver of runtime tools, the credential service with its cipher, the settings write queue and the normalising of a settings patch, the parser of command files, the reading and writing of a user's agent files, the plugin management, the file watcher, the file search of a workspace, the sampler of process resources, 17 files of the bots (commands, group sessions, the delivery log, the state of a topic; no provider that speaks to a messaging service), 16 of the sessions (titles, the mailbox, the modes, schemas of the task database), and 14 of the service that hosts the agent (the collector of an agent's error output, the storage startup gate, the bridge and the relay of a topic's resources); and, among the 102 files ported since 2026-12-25, the archives of the plugin sync and of the skill sync (pack and unpack below a directory made new, with a bound on the unpacked size), the wait for a process tree to end, two migrations of the project database, the guard of a remote host's projects, the parser of the head of a foreign session, the backup of an imported one and the import of a foreign session from below a user's home, the repository of the groups of tasks, and the repository of the bots' two files; only the data root is called by a program; 217 files are still skeleton |
| `crates/zc-cli` | partly ported: the argument parser, the headless prompt mode with its three output formats, the `hooks`, `commands`, `skills` and `plugins` commands, and the command center behind the slash commands of the command line (`/goal`, `/expert` and custom commands are wired); 28 of the crate's 85 files are still skeleton (15 of them the start of the original's own interactive screen, then the protocol console, the login and others) |
| `crates/zc-node-repl-host` | begun: the original's MCP server `node_repl`, through which the model's JavaScript reaches the browser. Six of its eight files are ported and equal recorded cases of the original: the tool's contract with the texts the model reads, the lookup of the browser bridge, the result of a call, the browser bridge itself, which speaks to the browser broker over its socket, and the broker and the bridge of computer use (the original's open source holds a computer-use library that answers only that it is not available in this build). The server and the lifecycle of the child process that runs the JavaScript are not ported, so no program starts it |
| `crates/zc-rpc` | begun: the original's RPC package. Its foundation (disposables, events, the cancellation token) is ported and is the form in which a ported service offers an event; the buffer and the serialization are still skeleton |
| `lanes/` | working notes of the porting lanes (status, decisions, requests, scripts that pin values against the original) |

The port is driven by a ledger (`ledger/port.tsv`): one row per TypeScript file with its Rust path, measured from the import graph of the original. Expected values in tests are pinned by running the original, not by reading it.

## Rules of this repository

- No terminal-UI or terminal-backend crate, in any form. The terminal interface is written by hand on std and libc. This is enforced mechanically; see `guard/README.md`.
- The dependency set is a closed, vendored allowlist (`guard/allow.txt`, sources under `vendor/`). Builds are offline.
- Conventions for ported code are in `docs/PORTING.md`.

## Building

Rust 1.99 or newer and a C compiler (the build compiles the bundled SQLite and the C core of XKS-Memory).

```
cargo build --offline --locked
cargo test --offline --locked --workspace
```

Some tests compare with a reference build of the original that is not part of this repository; without it they skip with a note. One test compares the `xksm` crate with the `xksm` command line tool of XKS-Memory and is skipped where that tool is not installed; the crate carries XKS-Memory 1.0.0, so an older tool gives other results.

The `x` script, the files under `guard/` and `ledger/tools/`, and the scripts under `lanes/` are development tooling tied to the machine the port is developed on. In the published copy their machine-specific paths are replaced by placeholders (`/path/to/polybius-dev` and similar), so they do not run as published; none of them is needed for a build.

## Licence

Code translated from upstream ZCode is under the Apache License 2.0 (`LICENSE-APACHE`, notices in `NOTICE.md`). Code translated from ZCodium's own changes and the code written for this port are under the MIT License (`LICENSE`). See `NOTICE-PORT.md`. The C core of XKS-Memory under `crates/xksm/c` is under the MIT License (`crates/xksm/c/LICENSE`). The shell parser under `crates/zc-libs/src/bash` is a translation of `unbash` (ISC License) and the command registry data comes from Fig autocomplete (MIT License); both texts are in `NOTICE-PORT.md`. Vendored crates keep their own licences.
