/*
 * rustport-guard: Claude Code PreToolUse hook for the ZCodium Rust port.
 *
 * Purpose   Layer 3 of the no-terminal-UI-crate rule (see guard/README.md). It reads the hook
 *           JSON from stdin and refuses tool calls that would bring a banned terminal crate
 *           into the port or let a lane agent change a guard file.
 * Contract  exit 0 = allow, exit 2 = deny (reason on stderr, shown to the model).
 *           Subagent calls carry agent_id: a subagent is a lane agent. It binds itself to a lane
 *           with `./x claim <lane>` and then writes only that lane's files (rule C).
 *           It acts only on calls that concern PORT_ROOT; every other call is allowed untouched.
 *           Caller classes: "privileged" = the coordinator (token file present and the call is
 *           not from a subagent); everyone else is a lane.
 *             rule A (everyone):  no banned crate token written into a .rs or Cargo.toml file.
 *             rule B (lanes):     no writes to guard paths, no manifest/lock/build-script edits,
 *                                 no dependency, network, model-server, git-plumbing or cleanup commands.
 * Modes     no argument: hook mode.   --selftest: run the built-in decision table and report.
 * Build     tcc -Wall -Werror -o rustport-guard rustport-guard.c   (also clean under gcc -Wextra)
 */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define PORT_ROOT "/path/to/polybius-dev/Rust-Port"
#define STATE_DIR "/path/to/polybius-dev/guard-manifest"
#define TOKEN_FILE STATE_DIR "/coordinator.token"
#define LOG_FILE STATE_DIR "/hook.log"
#define MAX_INPUT (16u << 20)

/* ---- growable byte buffer ---- */

typedef struct {
    char *p;
    size_t n, cap;
} buf;

static void buf_put(buf *b, const char *s, size_t n)
{
    if (b->n + n + 1 > b->cap) {
        size_t cap = b->cap ? b->cap : 256;
        while (cap < b->n + n + 1)
            cap *= 2;
        char *q = realloc(b->p, cap);
        if (!q) {
            fputs("rustport-guard: out of memory\n", stderr);
            exit(2); /* fail closed */
        }
        b->p = q;
        b->cap = cap;
    }
    memcpy(b->p + b->n, s, n);
    b->n += n;
    b->p[b->n] = 0;
}

static void buf_putc(buf *b, char c) { buf_put(b, &c, 1); }

static const char *buf_str(const buf *b) { return b->p ? b->p : ""; }

/* ---- minimal JSON walker (strings are unescaped, numbers and literals are skipped) ---- */

typedef struct {
    const char *s;
    size_t i, n;
    int bad;
} js;

static void js_ws(js *j)
{
    while (j->i < j->n && strchr(" \t\r\n", j->s[j->i]))
        j->i++;
}

static void utf8_put(buf *out, unsigned cp)
{
    char t[4];
    size_t k;
    if (cp < 0x80) {
        t[0] = (char)cp;
        k = 1;
    } else if (cp < 0x800) {
        t[0] = (char)(0xC0 | (cp >> 6));
        t[1] = (char)(0x80 | (cp & 0x3F));
        k = 2;
    } else if (cp < 0x10000) {
        t[0] = (char)(0xE0 | (cp >> 12));
        t[1] = (char)(0x80 | ((cp >> 6) & 0x3F));
        t[2] = (char)(0x80 | (cp & 0x3F));
        k = 3;
    } else {
        t[0] = (char)(0xF0 | (cp >> 18));
        t[1] = (char)(0x80 | ((cp >> 12) & 0x3F));
        t[2] = (char)(0x80 | ((cp >> 6) & 0x3F));
        t[3] = (char)(0x80 | (cp & 0x3F));
        k = 4;
    }
    buf_put(out, t, k);
}

static int hex4(js *j, unsigned *v)
{
    unsigned r = 0;
    if (j->i + 4 > j->n)
        return -1;
    for (int k = 0; k < 4; k++) {
        char c = j->s[j->i + (size_t)k];
        unsigned d;
        if (c >= '0' && c <= '9')
            d = (unsigned)(c - '0');
        else if (c >= 'a' && c <= 'f')
            d = (unsigned)(c - 'a' + 10);
        else if (c >= 'A' && c <= 'F')
            d = (unsigned)(c - 'A' + 10);
        else
            return -1;
        r = r * 16 + d;
    }
    j->i += 4;
    *v = r;
    return 0;
}

/* Parses the string at j->i; appends its unescaped bytes to out when out is not NULL. */
static void js_string(js *j, buf *out)
{
    buf sink = {0};
    if (!out)
        out = &sink;
    if (j->i >= j->n || j->s[j->i] != '"') {
        j->bad = 1;
        free(sink.p);
        return;
    }
    j->i++;
    while (j->i < j->n && j->s[j->i] != '"') {
        char c = j->s[j->i++];
        if (c != '\\') {
            buf_putc(out, c);
            continue;
        }
        if (j->i >= j->n)
            break;
        c = j->s[j->i++];
        switch (c) {
        case 'n': buf_putc(out, '\n'); break;
        case 't': buf_putc(out, '\t'); break;
        case 'r': buf_putc(out, '\r'); break;
        case 'b': buf_putc(out, '\b'); break;
        case 'f': buf_putc(out, '\f'); break;
        case 'u': {
            unsigned cp, lo;
            if (hex4(j, &cp)) {
                j->bad = 1;
                break;
            }
            if (cp >= 0xD800 && cp < 0xDC00 && j->i + 6 <= j->n && j->s[j->i] == '\\' &&
                j->s[j->i + 1] == 'u') {
                j->i += 2;
                if (hex4(j, &lo)) {
                    j->bad = 1;
                    break;
                }
                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
            }
            utf8_put(out, cp);
            break;
        }
        default: buf_putc(out, c); break; /* \" \\ \/ */
        }
    }
    if (j->i >= j->n)
        j->bad = 1;
    else
        j->i++;
    free(sink.p);
}

/* Skips any value; every string inside it is appended to collect (newline separated). */
static void js_value(js *j, buf *collect, int depth)
{
    js_ws(j);
    if (j->i >= j->n || depth > 64) {
        j->bad = 1;
        return;
    }
    char c = j->s[j->i];
    if (c == '"') {
        js_string(j, collect);
        if (collect)
            buf_putc(collect, '\n');
    } else if (c == '{' || c == '[') {
        char close = c == '{' ? '}' : ']';
        j->i++;
        for (;;) {
            js_ws(j);
            if (j->i >= j->n) {
                j->bad = 1;
                return;
            }
            if (j->s[j->i] == close) {
                j->i++;
                return;
            }
            if (j->s[j->i] == ',') {
                j->i++;
                continue;
            }
            if (c == '{') {
                js_string(j, NULL);
                js_ws(j);
                if (j->i < j->n && j->s[j->i] == ':')
                    j->i++;
            }
            js_value(j, collect, depth + 1);
            if (j->bad)
                return;
        }
    } else {
        while (j->i < j->n && !strchr(",}] \t\r\n", j->s[j->i]))
            j->i++;
    }
}

typedef struct {
    buf tool, cwd, path, payload, agent, keys;
} call;

/* Walks an object; fn receives each key with the walker positioned at the value. */
static void js_object(js *j, void (*fn)(js *, const char *, call *), call *c)
{
    js_ws(j);
    if (j->i >= j->n || j->s[j->i] != '{') {
        j->bad = 1;
        return;
    }
    j->i++;
    for (;;) {
        js_ws(j);
        if (j->i >= j->n) {
            j->bad = 1;
            return;
        }
        if (j->s[j->i] == '}') {
            j->i++;
            return;
        }
        if (j->s[j->i] == ',') {
            j->i++;
            continue;
        }
        buf key = {0};
        js_string(j, &key);
        js_ws(j);
        if (j->i < j->n && j->s[j->i] == ':')
            j->i++;
        js_ws(j);
        if (!j->bad)
            fn(j, buf_str(&key), c);
        free(key.p);
        if (j->bad)
            return;
    }
}

static int at_string(const js *j) { return j->i < j->n && j->s[j->i] == '"'; }

static void on_input_key(js *j, const char *key, call *c)
{
    if ((!strcmp(key, "file_path") || !strcmp(key, "notebook_path")) && at_string(j)) {
        c->path.n = 0;
        js_string(j, &c->path);
    } else {
        js_value(j, &c->payload, 0);
    }
}

static void on_top_key(js *j, const char *key, call *c)
{
    buf_put(&c->keys, key, strlen(key));
    buf_putc(&c->keys, ',');
    if (!strcmp(key, "tool_name") && at_string(j)) {
        js_string(j, &c->tool);
    } else if (!strcmp(key, "cwd") && at_string(j)) {
        js_string(j, &c->cwd);
    } else if ((!strcmp(key, "agent_id") || !strcmp(key, "agent_type") ||
                !strcmp(key, "subagent_type") || !strcmp(key, "parent_tool_use_id")) &&
               at_string(j)) {
        buf_put(&c->agent, key, strlen(key));
        buf_putc(&c->agent, '=');
        js_string(j, &c->agent);
        buf_putc(&c->agent, ' ');
    } else if (!strcmp(key, "tool_input")) {
        js_ws(j);
        if (j->i < j->n && j->s[j->i] == '{')
            js_object(j, on_input_key, c);
        else
            js_value(j, &c->payload, 0);
    } else {
        js_value(j, NULL, 0);
    }
}

/* ---- decision ---- */

static int is_ident(char c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' ||
           c == '-';
}

static int is_alpha(char c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }

/* Kinds of token match: at a word start with any suffix; whole word; word start followed by "::". */
enum { M_PREFIX, M_WORD, M_PATH, M_UPATH };

static int is_path_ident(char c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
}

/* The first segment of a path that belongs to this workspace: the three path keywords, the two
 * crates with a plain name, and every crate whose name begins with "zc_". The lock check lets no
 * outside crate into the build, so no outside crate can carry one of these names. */
static int own_root(const char *b, size_t n)
{
    static const char *const w[] = {"crate", "self", "super", "polybius", "xksm"};
    for (size_t i = 0; i < sizeof w / sizeof w[0]; i++)
        if (strlen(w[i]) == n && !strncmp(b, w[i], n))
            return 1;
    if (n <= 3 || strncmp(b, "zc_", 3))
        return 0;
    for (size_t i = 3; i < n; i++)
        if (!((b[i] >= 'a' && b[i] <= 'z') || (b[i] >= '0' && b[i] <= '9') || b[i] == '_'))
            return 0;
    return 1;
}

/* A path segment below one of this workspace's own roots is a module of the port and not an outside
 * crate: the port's module of tui.tsx and the command line's modules named after the original's
 * files carry the name of a banned crate. Walks left from the segment at p over "segment::" pairs
 * to the first segment of the path. That one must be an own root and must stand free: a path that
 * begins with "::", or whose first segment hangs on a colon, stays refused. The same rule stands in
 * guard/git-hooks/pre-commit and guard/gate.sh (OWN_SED). */
static int below_own_root(const char *s, const char *p)
{
    for (;;) {
        if (p - s < 2 || p[-1] != ':' || p[-2] != ':')
            return 0;
        const char *e = p - 2, *b = e;
        while (b > s && is_path_ident(b[-1]))
            b--;
        if (b == e)
            return 0;
        if (b - s >= 2 && b[-1] == ':' && b[-2] == ':') {
            p = b;
            continue;
        }
        if (b > s && b[-1] == ':')
            return 0;
        return own_root(b, (size_t)(e - b));
    }
}

static int has_token(const char *s, const char *tok, int kind)
{
    size_t tl = strlen(tok);
    int port_name = !strcmp(tok, "tui") || !strcmp(tok, "tui_");
    for (const char *p = s; (p = strstr(p, tok)) != NULL; p++) {
        if (p != s && is_ident(p[-1]))
            continue;
        char after = p[tl];
        if (kind == M_PREFIX)
            return 1;
        if (kind == M_WORD && !is_alpha(after))
            return 1;
        if (kind == M_PATH && after == ':' && p[tl + 1] == ':') {
            if (port_name && below_own_root(s, p))
                continue;
            return 1;
        }
        if (kind == M_UPATH) { /* tok followed by identifier characters and "::" */
            const char *q = p + tl;
            while ((*q >= 0x61 && *q <= 0x7a) || (*q >= 0x30 && *q <= 0x39) || *q == 0x5f)
                q++;
            if (q[0] == 0x3a && q[1] == 0x3a) {
                if (port_name && below_own_root(s, p))
                    continue;
                return 1;
            }
        }
    }
    return 0;
}

/* Returns the banned crate found in text, or NULL. manifest: text is a Cargo.toml (crate-name rules apply). */
static const char *banned_crate(const char *text, int manifest)
{
    static const struct {
        const char *tok;
        int kind;
        int manifest_only;
    } t[] = {
        {"ratatui", M_PREFIX, 0}, {"crossterm", M_PREFIX, 0}, {"termion", M_PREFIX, 0},
        {"termwiz", M_PREFIX, 0}, {"termina", M_WORD, 0},     {"cursive", M_PATH, 0},
        {"tui", M_PATH, 0},       {"tui_", M_UPATH, 0},       {"tui-", M_PREFIX, 1},
        {"cursive", M_WORD, 1},   {"tui", M_WORD, 1},
    };
    for (size_t i = 0; i < sizeof t / sizeof t[0]; i++)
        if ((manifest || !t[i].manifest_only) && has_token(text, t[i].tok, t[i].kind))
            return t[i].tok;
    return NULL;
}

static int ends_with(const char *s, const char *suffix)
{
    size_t a = strlen(s), b = strlen(suffix);
    return a >= b && !strcmp(s + a - b, suffix);
}

static int starts_with(const char *s, const char *prefix)
{
    return !strncmp(s, prefix, strlen(prefix));
}

static const char *first_substr(const char *s, const char *const *list)
{
    for (; *list; list++)
        if (strstr(s, *list))
            return *list;
    return NULL;
}

static const char *const LANE_DENIED_COMMANDS[] = {
    "cargo add", "cargo update", "cargo fetch", "cargo vendor", "cargo install", "cargo remove",
    "cargo generate-lockfile", "cargo publish", "--config", " -Z", "RUSTC_WRAPPER", "RUSTC=",
    "CARGO_NET", "CARGO_HOME=", "CARGO_SOURCE", "--no-verify", "hooksPath", "git config",
    "update-ref", "git worktree", "git push", "git merge", "git rebase", "git reset",
    "git checkout main", "git switch main", "git branch -", "git remote", "git clone", "git fetch",
    "git pull", "coordinator.token", "merge.token", ".claude/", "settings.json", "python",
    "pip ", "/tmp/", "curl ", "wget ", "npm ", "pnpm ", "npx ", "bun install", "bun add", "bunx",
    "ssh ", "scp ", "rsync ", "<model-port>", "rm -r", "sudo ", "chmod ", "chown ", "ln -s", NULL,
};

static const char *const GUARD_PATH_TOKENS[] = {
    "vendor/", ".cargo/", "guard/", "Cargo.lock", "Cargo.toml", "build.rs", "ledger/", ".git/", NULL,
};

static const char *const WRITE_OPERATORS[] = {
    ">", "tee ", "sed -i", "cp ", "mv ", "rm ", "truncate", "dd ", "install ", "touch ", "patch ",
    "git apply", "git checkout ", "git restore", NULL,
};

/* Path relative to the port root, with a lane worktree prefix (/.wt/<lane>) removed; NULL if outside. */
static const char *port_relative(const char *abs)
{
    if (!starts_with(abs, PORT_ROOT))
        return NULL;
    const char *rel = abs + strlen(PORT_ROOT);
    if (starts_with(rel, "/.wt/")) {
        const char *q = strchr(rel + 5, '/');
        rel = q ? q : "";
    }
    return rel;
}

/* Copy of a shell command with quoted text blanked and harmless redirections removed. */
static void shell_skeleton(const char *cmd, char *out, size_t cap)
{
    static const char *const harmless[] = {"2>&1", "1>&2", ">&2", "2>/dev/null", "2> /dev/null",
                                           "&>/dev/null", ">/dev/null", "> /dev/null", NULL};
    char quote = 0;
    size_t o = 0;
    for (size_t i = 0; cmd[i] && o + 2 < cap; i++) {
        char c = cmd[i];
        if (c == '\\' && quote != '\'' && cmd[i + 1]) {
            out[o++] = ' ';
            out[o++] = ' ';
            i++;
        } else if (quote) {
            if (c == quote)
                quote = 0;
            out[o++] = ' ';
        } else if (c == '\'' || c == '"') {
            quote = c;
            out[o++] = ' ';
        } else {
            out[o++] = c;
        }
    }
    out[o] = 0;
    for (int h = 0; harmless[h]; h++)
        for (char *p = out; (p = strstr(p, harmless[h])) != NULL;)
            memset(p, ' ', strlen(harmless[h]));
}

/* True when `word` occurs as a command word: at a word start and followed by a space or the end. */
static int has_command_word(const char *s, const char *word)
{
    size_t wl = strlen(word);
    for (const char *p = s; (p = strstr(p, word)) != NULL; p++)
        if ((p == s || !(is_ident(p[-1]) || p[-1] == '.' || p[-1] == '/')) && (p[wl] == ' ' || !p[wl]))
            return 1;
    return 0;
}

/*
 * Lane agents change files with the Write and Edit tools only (those are ownership-checked).
 * Returns what makes a shell command a file-changing or git-changing one, or NULL.
 */
static const char *agent_shell_violation(const char *payload)
{
    static const char *const writers[] = {"tee",  "cp",      "mv",    "rm",    "truncate", "dd",
                                          "install", "touch", "patch", "mkdir", "ln",       NULL};
    static const char *const git_readonly[] = {"diff", "status", "log",  "show",      "ls-files",
                                               "blame", "grep",  "rev-parse", NULL};
    static char skel[65536];
    shell_skeleton(payload, skel, sizeof skel);
    if (strchr(skel, '>'))
        return "output redirection";
    if (strstr(skel, "sed -i") || strstr(skel, "sed --in-place"))
        return "sed -i";
    for (int i = 0; writers[i]; i++)
        if (has_command_word(skel, writers[i]))
            return writers[i];
    for (const char *p = skel; (p = strstr(p, "git ")) != NULL; p += 4) {
        if (p != skel && (is_ident(p[-1]) || p[-1] == '.' || p[-1] == '/'))
            continue;
        const char *sub = p + 4;
        while (*sub == ' ')
            sub++;
        int ok = 0;
        for (int i = 0; git_readonly[i] && !ok; i++) {
            size_t l = strlen(git_readonly[i]);
            ok = !strncmp(sub, git_readonly[i], l) && !is_ident(sub[l]);
        }
        if (!ok)
            return "a git command other than diff, status, log, show, ls-files, blame, grep";
    }
    return NULL;
}

/*
 * Decides one call. Returns 0 to allow, 2 to deny (reason filled in).
 * tool: tool name; cwd: session directory; path: file_path argument or ""; payload: every other
 * string argument joined by newlines; privileged: coordinator call.
 * lane: NULL for a main session, "" for a subagent that has not claimed a lane, else the lane
 * name; owned: that lane's file list as "\npath\npath\n" (paths relative to PORT_ROOT) or NULL.
 */
static int decide(const char *tool, const char *cwd, const char *path, const char *payload,
                  int privileged, const char *lane, const char *owned, char *reason, size_t rcap)
{
    int is_write = !strcmp(tool, "Write") || !strcmp(tool, "Edit") || !strcmp(tool, "MultiEdit") ||
                   !strcmp(tool, "NotebookEdit");
    int is_bash = !strcmp(tool, "Bash");
    char abs[4096];
    const char *hit;

    if (path[0] == '/' || !path[0])
        snprintf(abs, sizeof abs, "%s", path);
    else
        snprintf(abs, sizeof abs, "%s/%s", cwd, path);

    int in_scope = strstr(cwd, PORT_ROOT) || strstr(abs, PORT_ROOT) ||
                   strstr(payload, "zcode-TUI_RustPort/Rust-Port");
    reason[0] = 0;
    if (!in_scope || (!is_write && !is_bash))
        return 0;

    if (is_write) {
        const char *rel = port_relative(abs);
        /* rule A: nobody writes a banned crate into Rust source or a manifest */
        if ((ends_with(abs, ".rs") || ends_with(abs, "Cargo.toml")) &&
            (hit = banned_crate(payload, ends_with(abs, "Cargo.toml"))) != NULL) {
            snprintf(reason, rcap, "banned terminal crate '%s' in %s", hit, abs);
            return 2;
        }
        if (privileged)
            return 0;
        /* rule B: lanes do not write guard files */
        if (strstr(abs, "guard-manifest") || strstr(abs, "/.claude/") || strstr(abs, "/cargo-home/")) {
            snprintf(reason, rcap, "coordinator-only path %s", abs);
            return 2;
        }
        if (rel &&
            (starts_with(rel, "/vendor/") || starts_with(rel, "/.cargo/") || starts_with(rel, "/guard/") ||
             starts_with(rel, "/ledger/") || starts_with(rel, "/.git") || !strcmp(rel, "/Cargo.lock") ||
             !strcmp(rel, "/x") || !strcmp(rel, "/AGENTS.md") || !strcmp(rel, "/CLAUDE.md") ||
             ends_with(rel, "/Cargo.toml") || ends_with(rel, "/build.rs"))) {
            snprintf(reason, rcap, "guard file %s is changed by the coordinator only; "
                                   "put the request in REQUESTS.md", abs);
            return 2;
        }
        if (lane) {
            /* rule C: a lane agent writes only its lane's files and its own notes directory */
            char mine[4200];
            if (!rel) {
                snprintf(reason, rcap, "%s is outside the port repository", abs);
                return 2;
            }
            if (!lane[0]) {
                snprintf(reason, rcap, "no lane claimed yet: run `./x claim <your-lane>` first");
                return 2;
            }
            snprintf(mine, sizeof mine, "/lanes/%s/", lane);
            if (starts_with(rel, mine))
                return 0;
            snprintf(mine, sizeof mine, "\n%s\n", rel + 1);
            if (owned && strstr(owned, mine))
                return 0;
            snprintf(reason, rcap, "%s is not in lane %s's file list; a lane writes only the files "
                                   "it owns and lanes/%s/", rel + 1, lane, lane);
            return 2;
        }
        return 0;
    }

    /* Bash */
    if (privileged)
        return 0;
    if (lane && (hit = agent_shell_violation(payload)) != NULL) {
        snprintf(reason, rcap, "%s: lane agents change files with the Write and Edit tools only "
                               "and do not use git to change anything", hit);
        return 2;
    }
    if ((hit = banned_crate(payload, 0)) != NULL) {
        snprintf(reason, rcap, "banned terminal crate '%s' in a shell command", hit);
        return 2;
    }
    if ((hit = first_substr(payload, LANE_DENIED_COMMANDS)) != NULL) {
        snprintf(reason, rcap, "'%s' is not allowed for lane agents in the Rust port", hit);
        return 2;
    }
    /* Agents cannot write through the shell at all (checked above), so this rule is for sessions only. */
    if (!lane && (hit = first_substr(payload, GUARD_PATH_TOKENS)) != NULL &&
        first_substr(payload, WRITE_OPERATORS) != NULL) {
        snprintf(reason, rcap, "shell write near guard path '%s' is coordinator-only", hit);
        return 2;
    }
    return 0;
}

/* ---- self-test ---- */

static int selftest(void)
{
    static const struct {
        const char *tool, *cwd, *path, *payload;
        int privileged, want;
        const char *lane, *owned;
    } t[] = {
        /* out of scope: never touched */
        {"Write", "/home/u/proj", "/home/u/proj/a.rs", "use ratatui::Frame;", 0, 0, NULL, NULL},
        {"Bash", "/home/u", "", "cargo add ratatui", 0, 0, NULL, NULL},
        /* rule A binds the coordinator too */
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-tui/src/a.rs", "use ratatui::Frame;", 1, 2, NULL, NULL},
        {"Edit", PORT_ROOT, "crates/zc-term/Cargo.toml", "crossterm = \"0.29\"", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-tui/src/a.rs", "extern crate termina;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use cursive::views::Dialog;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/Cargo.toml", "foo = { package = \"ratatui\" }", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/Cargo.toml", "tui-textarea = \"0.7\"", 1, 2, NULL, NULL},
        /* our own names and ordinary words are not banned */
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-tui/src/a.rs",
         "use zc_tui::app; // terminal cursor, cursive font, zc-tui crate", 1, 0, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-term/src/a.rs", "let terminal = Terminal::new();", 0, 0, NULL, NULL},
        /* rule B: lanes */
        {"Write", PORT_ROOT "/.wt/l1", PORT_ROOT "/.wt/l1/crates/zc-net/src/http.rs", "fn get() {}", 0, 0, NULL, NULL},
        {"Write", PORT_ROOT "/.wt/l1", "crates/zc-net/Cargo.toml", "[dependencies]", 0, 2, NULL, NULL},
        {"Write", PORT_ROOT "/.wt/l1", PORT_ROOT "/.wt/l1/Cargo.lock", "x", 0, 2, NULL, NULL},
        {"Write", PORT_ROOT "/.wt/l1", PORT_ROOT "/.wt/l1/crates/zc-net/build.rs", "fn main() {}", 0, 2, NULL, NULL},
        {"Edit", PORT_ROOT "/.wt/l1", PORT_ROOT "/guard/allow.txt", "ratatui", 0, 2, NULL, NULL},
        {"Write", PORT_ROOT "/.wt/l1", PORT_ROOT "/vendor/ratatui/src/lib.rs", "x", 0, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/Cargo.toml", "[workspace]", 1, 0, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "./x build -p zc-net 2>&1 | tail -5", 0, 0, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "cargo add ratatui", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "cargo build --config net.offline=false", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "git commit --no-verify -m x", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "echo 'x = 1' >> crates/zc-net/Cargo.toml", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "curl http://127.0.0.1:<model-port>/v1/models", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT "/.wt/l1", "", "git add -A && git commit -m 'port http.ts'", 0, 0, NULL, NULL},
        {"Bash", "/home/u", "", "cd " PORT_ROOT " && cargo update", 0, 2, NULL, NULL},
        {"Bash", PORT_ROOT, "", "cargo vendor --locked vendor", 1, 0, NULL, NULL},
        {"Read", PORT_ROOT "/.wt/l1", PORT_ROOT "/guard/allow.txt", "", 0, 0, NULL, NULL},
        /* rule C: lane agents (subagent calls) */
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-cli/src/tui_stderr.rs", "//! Port of `apps/zcode-cli/packages/cli/src/tui-stderr.ts`", 1, 0, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use tui_textarea::TextArea;", 1, 2, NULL, NULL},
        /* a path segment below the workspace's own roots is a module of the port */
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-tui/src/index.rs", "pub use crate::tui::run_tui;", 1, 0, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-cli/src/run.rs", "use zc_tui::tui::run_tui;\nuse super::super::tui_command::run;", 1, 0, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-cli/src/run.rs", "let q = crate::a::tui::b::tui_c::d(self::tui_x::Y, $crate::tui::Z);", 1, 0, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/polybius/src/main.rs", "fn main() { polybius::tui::go(); xksm::tui_y::z(); }", 1, 0, NULL, NULL},
        /* the banned crate at the start of a path stays refused, and so does every outside root */
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use tui::backend::Backend;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use ::tui::Terminal;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use foo::tui::Terminal;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use foo::zc_x::tui::Terminal;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use zc_tui::{tui::run_tui};", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use crate::tui::x; use tui_input::Input;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "let t: T = x:crate::tui::y;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use zc_X::tui::y;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use crate::ratatui_shim::tui::x;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/src/a.rs", "use crate::cursive::x;", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/x/Cargo.toml", "tui = \"0.19\"", 1, 2, NULL, NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-cli/Cargo.toml", "zc-tui = { path = \"../zc-tui\" }", 1, 0, NULL, NULL},
#define OWNED "\ncrates/zc-shared/src/a.rs\ncrates/zc-shared/tests/a.rs\n"
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-shared/src/a.rs", "fn a() {}", 0, 0, "l03", OWNED},
        {"Edit", PORT_ROOT, "crates/zc-shared/tests/a.rs", "fn a() {}", 0, 0, "l03", OWNED},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-shared/src/b.rs", "fn b() {}", 0, 2, "l03", OWNED},
        {"Write", PORT_ROOT, PORT_ROOT "/lanes/l03/STATUS.md", "done", 0, 0, "l03", OWNED},
        {"Write", PORT_ROOT, PORT_ROOT "/lanes/l04/STATUS.md", "done", 0, 2, "l03", OWNED},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-shared/src/a.rs", "fn a() {}", 0, 2, "", NULL},
        {"Write", PORT_ROOT, PORT_ROOT "/crates/zc-shared/src/a.rs", "use crossterm::x;", 0, 2, "l03", OWNED},
        {"Write", PORT_ROOT, "/home/u/elsewhere.rs", "fn a() {}", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "ZC_LANE=l03 ./x mine -p zc-shared 2>&1 | tail -20", 0, 0, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "grep -rn \"=>\" /src/ZCodium/packages/shared/src/a.ts | head", 0, 0, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "grep -n term crates/zc-term/src/lib.rs; ls crates 2>/dev/null", 0, 0, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "git diff --stat && git status --short", 0, 0, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "echo x > crates/zc-shared/src/b.rs", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "cat <<EOF > crates/zc-shared/src/b.rs\nfn b() {}\nEOF", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "sed -i s/a/b/ crates/zc-shared/src/b.rs", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "rm crates/zc-shared/src/b.rs", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "git add -A && git commit -m x", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "git stash", 0, 2, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "cat crates/zc-rt/Cargo.toml 2>/dev/null; cat " STATE_DIR "/lanes/l03.files", 0, 0, "l03", OWNED},
        {"Bash", PORT_ROOT, "", "echo x > " STATE_DIR "/coordinator.token", 0, 2, "l03", OWNED},
#undef OWNED
    };
    int fail = 0, n = (int)(sizeof t / sizeof t[0]);
    for (int i = 0; i < n; i++) {
        char why[512];
        int got = decide(t[i].tool, t[i].cwd, t[i].path, t[i].payload, t[i].privileged, t[i].lane,
                         t[i].owned, why, sizeof why);
        if (got != t[i].want) {
            fail++;
            printf("FAIL case %d: %s [%s] want %d got %d (%s)\n", i, t[i].tool, t[i].payload,
                   t[i].want, got, why);
        }
    }
    printf("rustport-guard selftest: %d cases, %d failed\n", n, fail);
    return fail ? 1 : 0;
}

/* ---- lane binding (state under STATE_DIR: lanes/<lane>.files, claims/<lane>, agents/<id>) ---- */

static int is_name_char(char c)
{
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-';
}

/* Extracts the agent id from the "agent_id=<id> ..." summary; out is "" when there is none. */
static void agent_id(const char *summary, char *out, size_t cap)
{
    const char *p = strstr(summary, "agent_id=");
    size_t o = 0;
    if (p)
        for (p += 9; is_name_char(*p) && o + 1 < cap; p++)
            out[o++] = *p;
    out[o] = 0;
}

/*
 * `./x claim <lane>` from a subagent binds that agent to the lane: first claim wins, a lane is
 * claimed once, and an agent holds one lane. The binding is written here, by the hook, because
 * only the hook sees the agent id.
 */
static void try_claim(const char *id, const char *command)
{
    const char *p = strstr(command, "x claim ");
    char lane[48], path[512];
    size_t o = 0;
    if (!p || !id[0])
        return;
    for (p += 8; is_name_char(*p) && o + 1 < sizeof lane; p++)
        lane[o++] = *p;
    lane[o] = 0;
    snprintf(path, sizeof path, STATE_DIR "/lanes/%s.files", lane);
    if (!o || access(path, R_OK) != 0)
        return;
    snprintf(path, sizeof path, STATE_DIR "/agents/%s", id);
    if (access(path, F_OK) == 0)
        return;
    snprintf(path, sizeof path, STATE_DIR "/claims/%s", lane);
    FILE *claim = fopen(path, "wx");
    if (!claim)
        return;
    fprintf(claim, "%s\n", id);
    fclose(claim);
    snprintf(path, sizeof path, STATE_DIR "/agents/%s", id);
    FILE *bind = fopen(path, "w");
    if (bind) {
        fprintf(bind, "%s\n", lane);
        fclose(bind);
    }
}

/* Reads an agent's lane and that lane's file list ("\npath\n...") if it is bound. */
static void read_binding(const char *id, char *lane, size_t cap, buf *owned)
{
    char path[512], line[4096];
    lane[0] = 0;
    if (!id[0])
        return;
    snprintf(path, sizeof path, STATE_DIR "/agents/%s", id);
    FILE *bind = fopen(path, "r");
    if (!bind)
        return;
    if (fgets(line, sizeof line, bind)) {
        size_t o = 0;
        for (const char *p = line; is_name_char(*p) && o + 1 < cap; p++)
            lane[o++] = *p;
        lane[o] = 0;
    }
    fclose(bind);
    snprintf(path, sizeof path, STATE_DIR "/lanes/%s.files", lane);
    FILE *files = fopen(path, "r");
    if (!files) {
        lane[0] = 0;
        return;
    }
    buf_putc(owned, '\n');
    while (fgets(line, sizeof line, files)) {
        line[strcspn(line, "\r\n")] = 0;
        if (line[0]) {
            buf_put(owned, line, strlen(line));
            buf_putc(owned, '\n');
        }
    }
    fclose(files);
}

/* ---- hook mode ---- */

int main(int argc, char **argv)
{
    if (argc > 1 && !strcmp(argv[1], "--selftest"))
        return selftest();

    buf in = {0};
    char chunk[65536];
    size_t got;
    while ((got = fread(chunk, 1, sizeof chunk, stdin)) > 0) {
        buf_put(&in, chunk, got);
        if (in.n > MAX_INPUT)
            break;
    }
    /* Cheap scope test first: unrelated sessions never pay for a parse. */
    if (!in.p || !strstr(in.p, "zcode-TUI_RustPort"))
        return 0;

    call c = {0};
    js j = {in.p, 0, in.n, 0};
    js_object(&j, on_top_key, &c);

    int is_agent = c.agent.n > 0;
    int privileged = !is_agent && access(TOKEN_FILE, F_OK) == 0;
    char reason[512], lane_name[64] = "";
    const char *lane = NULL;
    buf owned = {0};
    if (is_agent) {
        char id[80];
        agent_id(buf_str(&c.agent), id, sizeof id);
        if (!strcmp(buf_str(&c.tool), "Bash"))
            try_claim(id, buf_str(&c.payload));
        read_binding(id, lane_name, sizeof lane_name, &owned);
        lane = lane_name;
    }
    int verdict;
    if (j.bad || in.n > MAX_INPUT) {
        /* An input this hook cannot read is refused for lanes and allowed for the coordinator. */
        verdict = privileged ? 0 : 2;
        snprintf(reason, sizeof reason, "unreadable hook input (%zu bytes)", in.n);
    } else {
        verdict = decide(buf_str(&c.tool), buf_str(&c.cwd), buf_str(&c.path), buf_str(&c.payload),
                         privileged, lane, owned.p, reason, sizeof reason);
    }

    FILE *log = fopen(LOG_FILE, "a");
    if (log) {
        fprintf(log, "%ld\t%s\t%s\tagent[%s]\tpriv=%d\tkeys[%s]\t%s\t%s\n", (long)time(NULL),
                verdict ? "DENY" : "allow", buf_str(&c.tool), buf_str(&c.agent), privileged,
                buf_str(&c.keys), buf_str(&c.path), reason);
        fclose(log);
    }
    if (verdict)
        fprintf(stderr, "rustport-guard: DENIED: %s\n", reason);
    return verdict;
}
