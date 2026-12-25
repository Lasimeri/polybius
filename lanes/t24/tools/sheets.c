/* Port sheets for the first service directories (lane t24, run 4).
 * Reuses the lexer and the by-name resolver of census.c.
 *   tcc -Wall -Werror -run sheets.c ORIGINAL_ROOT LEDGER_TSV JQ_PROGRAM PORT_ROOT \
 *       SERVICE_ORDER_TSV SERVICE_ORDER_FILES_TSV REPLACEMENTS_MAP_TSV OUT_DIR
 * Writes OUT_DIR/externals.tsv, replacements.tsv, SHEETS.md, sheets/NAME.md and
 * work/{unresolved.tsv,excluded-dirs.tsv}. */
#define main census_main
#include "census.c"
#undef main

/* ---- a lexer that keeps line numbers (census.c's lexer on one line at a time is not
 * possible, so the lines are found by following the token text through the source) ---- */
static int *tl; static int ctl_;
static void lex_lines(const char *src) {
    lex(src);
    if (ntk > ctl_) { ctl_ = ntk + 1024; tl = realloc(tl, (size_t)ctl_ * sizeof *tl); }
    const char *p = src;
    int line = 1;
    for (int i = 0; i < ntk; i++) {
        /* skip blanks and comments */
        for (;;) {
            if (*p == '\n') { line++; p++; }
            else if (isspace((unsigned char)*p)) p++;
            else if (*p == '/' && p[1] == '/') { while (*p && *p != '\n') p++; }
            else if (*p == '/' && p[1] == '*') { p += 2; while (*p && !(*p == '*' && p[1] == '/')) { if (*p == '\n') line++; p++; } if (*p) p += 2; }
            else break;
        }
        tl[i] = line;
        const char *next;
        if (tk[i].t == 'i' || tk[i].t == 'p') next = p + strlen(tk[i].s);
        else if (*p == '"' || *p == '\'') next = p + strlen(tk[i].s) + 2;
        else if (*p == '/') { /* regex */
            const char *s = p + 1; int cls = 0;
            while (*s && *s != '\n' && (cls || *s != '/')) { if (*s == '\\' && s[1]) s++; else if (*s == '[') cls = 1; else if (*s == ']') cls = 0; s++; }
            if (*s == '/') s++;
            while (isalpha((unsigned char)*s)) s++;
            next = s;
        } else { /* template piece: from a backquote or a closing brace to a backquote or ${ */
            const char *s = p + 1;
            while (*s && *s != '`' && !(*s == '$' && s[1] == '{')) { if (*s == '\\' && s[1]) s++; s++; }
            next = *s == '`' ? s + 1 : s;
        }
        while (p < next && *p) { if (*p == '\n') line++; p++; }
    }
}
static void load_tokens(int f) { char *s = slurp(files[f].path, NULL); lex_lines(s); free(s); }

/* ---- small string sets with counts ---- */
typedef struct { char *s; int n; } Ent;
typedef struct { Ent *e; int n, c; } Set;
static void set_add(Set *s, const char *k, int by) {
    for (int i = 0; i < s->n; i++) if (!strcmp(s->e[i].s, k)) { s->e[i].n += by; return; }
    GROW(s->e, s->n, s->c);
    s->e[s->n].s = strdup(k); s->e[s->n++].n = by;
}
static int cmpent(const void *a, const void *b) { return strcmp(((const Ent *)a)->s, ((const Ent *)b)->s); }
static void set_sort(Set *s) { if (s->n) qsort(s->e, (size_t)s->n, sizeof *s->e, cmpent); }
static void set_print(FILE *o, Set *s, int counts, int max) {
    set_sort(s);
    for (int i = 0; i < s->n && i < max; i++) {
        fprintf(o, "%s%s", i ? ", " : "", s->e[i].s);
        if (counts) fprintf(o, " %d", s->e[i].n);
    }
    if (s->n > max) fprintf(o, ", and %d more", s->n - max);
}

/* ---- declarations and exports of a file ---- */
typedef struct { char *name; const char *kind; int line, exported; Set methods; } Item_;
typedef struct { char *name, *orig, *spec; int line, type, star; } Re;
typedef struct { int done; Item_ *d; int n, c; Re *r; int nr, cr; } Decls;
static Decls *decls;

static void add_item(Decls *D, const char *name, const char *kind, int line, int exported) {
    for (int i = 0; i < D->n; i++) if (!strcmp(D->d[i].name, name) && !strcmp(D->d[i].kind, kind)) { D->d[i].exported |= exported; return; }
    GROW(D->d, D->n, D->c);
    Item_ *it = &D->d[D->n++];
    memset(it, 0, sizeof *it);
    it->name = strdup(name); it->kind = kind; it->line = line; it->exported = exported;
}
static void add_re(Decls *D, const char *name, const char *orig, const char *spec, int line, int type, int star) {
    GROW(D->r, D->nr, D->cr);
    Re *r = &D->r[D->nr++];
    r->name = strdup(name); r->orig = strdup(orig); r->spec = spec ? strdup(spec) : NULL; r->line = line; r->type = type; r->star = star;
}
static int opens(int i) { return is(i, "{") || is(i, "(") || is(i, "["); }
static int closes(int i) { return is(i, "}") || is(i, ")") || is(i, "]"); }

/* public methods of the class whose body brace is at or after token j */
static void class_methods(int j, Set *m) {
    int angle = 0, par = 0;
    for (; j < ntk; j++) {
        if (is(j, "<")) angle++;
        else if (is(j, ">") && !is(j - 1, "=") && angle) angle--;
        else if (is(j, "(")) par++;
        else if (is(j, ")")) par--;
        else if (is(j, "{") && !angle && !par) break;
    }
    int depth = 0;
    for (; j < ntk; j++) {
        if (opens(j)) { depth++; continue; }
        if (closes(j)) { if (!--depth) return; continue; }
        if (depth != 1 || !ident(j)) continue;
        /* walk back over modifiers to the member boundary */
        int k = j - 1, hidden = 0;
        static const char *MOD[] = { "public", "private", "protected", "static", "async", "get", "set", "override", "readonly", "abstract", "declare", "*", "#" };
        for (;;) {
            int hit = -1;
            for (int q = 0; q < 13; q++) if (is(k, MOD[q])) hit = q;
            if (hit < 0) break;
            if (hit == 1 || hit == 2 || hit == 12) hidden = 1;
            k--;
        }
        if (!(is(k, "{") || is(k, ";") || is(k, "}") || (k >= 0 && tl[k] < tl[k + 1] && (is(k, ")") || tk[k].t == 's')))) continue;
        int a = j + 1;
        if (is(a, "?")) a++;
        int method = is(a, "(") || is(a, "<");
        if (is(a, "=")) {
            int b = a + 1;
            if (is(b, "async")) b++;
            if (is(b, "(") || (ident(b) && is(b + 1, "="))) {
                /* an arrow function: find => at the same depth before ; */
                int d = 0;
                for (int q = b; q < ntk && d >= 0; q++) {
                    if (opens(q)) d++;
                    else if (closes(q)) d--;
                    else if (!d && is(q, "=") && is(q + 1, ">")) { method = 1; break; }
                    else if (!d && is(q, ";")) break;
                }
            }
        }
        if (method && !hidden) set_add(m, tk[j].s, 1);
    }
}

static Decls *decls_of(int f) {
    Decls *D = &decls[f];
    if (D->done) return D;
    D->done = 1;
    load_tokens(f);
    static Item it[4096];
    int level = 0;
    for (int i = 0; i < ntk; i++) {
        if (opens(i)) { level++; continue; }
        if (closes(i)) { level--; continue; }
        if (level || !ident(i) || is(i - 1, ".")) continue;
        int exp = is(i, "export");
        int j = i, def = 0;
        if (exp) {
            j++;
            int type = 0;
            if (is(j, "type") && (is(j + 1, "{") || is(j + 1, "*"))) { type = 1; j++; }
            if (is(j, "*")) {
                const char *ns = "*";
                if (is(j + 1, "as")) { ns = tk[j + 2].s; j += 2; }
                if (is(j + 1, "from") && str(j + 2)) add_re(D, ns, "*", tk[j + 2].s, tl[i], type, 1);
                i = j;
                continue;
            }
            if (is(j, "{")) {
                int n, e = braces(j, it, &n, 4096);
                const char *spec = is(e, "from") && str(e + 1) ? tk[e + 1].s : NULL;
                for (int k = 0; k < n; k++) add_re(D, it[k].b, it[k].a, spec, tl[i], type || it[k].type, 0);
                i = e - 1;
                continue;
            }
            if (is(j, "default")) { def = 1; j++; }
        }
        while (is(j, "declare") || is(j, "abstract") || is(j, "async")) j++;
        if (is(j, "const") && is(j + 1, "enum")) j++;
        const char *kind = NULL;
        if (is(j, "function")) kind = "function";
        else if (is(j, "class")) kind = "class";
        else if (is(j, "const")) kind = "constant";
        else if (is(j, "let") || is(j, "var")) kind = "variable";
        else if (is(j, "type")) kind = "type";
        else if (is(j, "interface")) kind = "interface";
        else if (is(j, "enum")) kind = "enum";
        else if (is(j, "namespace")) kind = "namespace";
        if (!kind) {
            if (def) add_item(D, "default", "value", tl[i], 1);
            continue;
        }
        int n = j + 1;
        if (is(n, "*")) n++;
        if ((!strcmp(kind, "constant") || !strcmp(kind, "variable")) && (is(n, "{") || is(n, "["))) {
            int d = 0;
            for (; n < ntk; n++) {
                if (opens(n)) d++;
                else if (closes(n)) { if (!--d) break; }
                else if (ident(n) && !is(n + 1, ":")) add_item(D, tk[n].s, kind, tl[n], exp);
            }
            continue;
        }
        if (ident(n) && (strcmp(kind, "type") || is(n + 1, "=") || is(n + 1, "<"))) {
            add_item(D, def ? "default" : tk[n].s, kind, tl[i], exp);
            if (!strcmp(kind, "class")) {
                for (int k = 0; k < D->n; k++) if (D->d[k].line == tl[i] && !strcmp(D->d[k].kind, "class")) class_methods(n + 1, &D->d[k].methods);
            }
            i = n;
        } else if (def) add_item(D, "default", kind, tl[i], 1);
    }
    return D;
}
/* kind of a name as file f declares it */
static const char *kind_in(int f, const char *name) {
    Decls *D = decls_of(f);
    for (int i = 0; i < D->n; i++) if (!strcmp(D->d[i].name, name)) return D->d[i].kind;
    return NULL;
}

/* ---- external imports and what the file does to the world ---- */
static const char *BUILTIN[] = { "assert", "async_hooks", "buffer", "child_process", "cluster", "console", "constants", "crypto", "dgram", "diagnostics_channel", "dns", "domain", "events", "fs", "http", "http2", "https", "inspector", "module", "net", "os", "path", "perf_hooks", "process", "punycode", "querystring", "readline", "repl", "stream", "string_decoder", "sys", "timers", "tls", "trace_events", "tty", "url", "util", "v8", "vm", "wasi", "worker_threads", "zlib", "sqlite", "test", "sea" };
/* the name of an outside module: node:NAME[/sub] for a builtin, the package name otherwise */
static int external_name(const char *spec, char *out, size_t cap) {
    if (spec[0] == '.' || spec[0] == '#' || spec[0] == '/' || starts(spec, "@zcode/") || starts(spec, "@/") || starts(spec, "~/")) return 0;
    for (int i = 0; i < npkgs; i++) {
        const char *nm = pkgs[i].name;
        size_t l = nm ? strlen(nm) : 0;
        if (l && !strncmp(spec, nm, l) && (spec[l] == 0 || spec[l] == '/')) return 0;
    }
    const char *s = starts(spec, "node:") ? spec + 5 : spec;
    size_t first = strcspn(s, "/");
    for (size_t i = 0; i < sizeof BUILTIN / sizeof *BUILTIN; i++)
        if (strlen(BUILTIN[i]) == first && !strncmp(BUILTIN[i], s, first)) { snprintf(out, cap, "node:%s", s); return 1; }
    if (starts(spec, "node:") || starts(spec, "bun:")) { snprintf(out, cap, "%s", spec); return 1; }
    if (s[0] == '@') first += 1 + strcspn(s + first + 1, "/");
    snprintf(out, cap, "%.*s", (int)first, s);
    return 1;
}
typedef struct { char *mod; Set names; int type_only; } Ext;
typedef struct { char *local, *mod; int type; } Bind;
typedef struct { Ext *x; int n, c; Bind *b; int nb, cb; } Outside;
static Ext *ext_of(Outside *o, const char *mod) {
    for (int i = 0; i < o->n; i++) if (!strcmp(o->x[i].mod, mod)) return &o->x[i];
    GROW(o->x, o->n, o->c);
    Ext *e = &o->x[o->n++];
    memset(e, 0, sizeof *e);
    e->mod = strdup(mod); e->type_only = 1;
    return e;
}
static void add_bind(Outside *o, const char *local, const char *mod, int type) {
    GROW(o->b, o->nb, o->cb);
    Bind *b = &o->b[o->nb++];
    b->local = strdup(local); b->mod = strdup(mod); b->type = type;
}
/* needs the file's tokens loaded */
static void outside_of(Outside *o) {
    static Item it[4096];
    memset(o, 0, sizeof *o);
    for (int i = 0; i < ntk; i++) {
        if (!ident(i) || is(i - 1, ".")) continue;
        char mod[PATHN];
        if ((is(i, "require") && is(i + 1, "(") && str(i + 2)) || (is(i, "import") && is(i + 1, "(") && str(i + 2))) {
            if (!external_name(tk[i + 2].s, mod, sizeof mod)) continue;
            Ext *e = ext_of(o, mod);
            if (!is(i - 1, "typeof")) e->type_only = 0;
            set_add(&e->names, "(whole module)", 1);
            continue;
        }
        if (is(i, "import") && str(i + 1)) {
            if (external_name(tk[i + 1].s, mod, sizeof mod)) ext_of(o, mod)->type_only = 0;
            continue;
        }
        int imp = is(i, "import"), exp = is(i, "export");
        if (!imp && !exp) continue;
        int j = i + 1, type = 0;
        if (is(j, "type") && !is(j + 1, "from") && !is(j + 1, ",")) { type = 1; j++; }
        if (exp && !is(j, "{") && !is(j, "*")) continue;
        int first = j, from = -1;
        for (; j < ntk; j++) {
            if (is(j, ";") || is(j, "=") || is(j, "(") || is(j, "import") || is(j, "export")) break;
            if (is(j, "from") && str(j + 1)) { from = j; break; }
        }
        if (from < 0 || !external_name(tk[from + 1].s, mod, sizeof mod)) continue;
        Ext *e = ext_of(o, mod);
        for (j = first; j < from; j++) {
            if (is(j, "*")) {
                if (is(j + 1, "as")) { add_bind(o, tk[j + 2].s, mod, type); set_add(&e->names, "* (namespace)", 1); j += 2; }
                else set_add(&e->names, "* (re-export)", 1);
                if (!type) e->type_only = 0;
            } else if (is(j, "{")) {
                int n; j = braces(j, it, &n, 4096) - 1;
                for (int k = 0; k < n; k++) {
                    set_add(&e->names, it[k].a, 1);
                    add_bind(o, it[k].b, mod, type || it[k].type);
                    if (!type && !it[k].type) e->type_only = 0;
                }
            } else if (ident(j)) {
                set_add(&e->names, "default", 1);
                add_bind(o, tk[j].s, mod, type);
                if (!type) e->type_only = 0;
            }
        }
        i = from + 1;
    }
    /* members used through a default or namespace binding */
    for (int b = 0; b < o->nb; b++) for (int i = 0; i + 2 < ntk; i++)
        if (ident(i) && !is(i - 1, ".") && !strcmp(tk[i].s, o->b[b].local) && is(i + 1, ".") && ident(i + 2)) {
            Ext *e = ext_of(o, o->b[b].mod);
            int whole = 0;
            for (int k = 0; k < e->names.n; k++) if (!strcmp(e->names.e[k].s, "* (namespace)") || !strcmp(e->names.e[k].s, "default") || !strcmp(e->names.e[k].s, "promises")) whole = 1;
            if (whole) { char m[PATHN]; snprintf(m, sizeof m, ".%s", tk[i + 2].s); set_add(&e->names, m, 1); }
        }
}
enum { W_FS, W_NET, W_PROC, W_DB, W_TIMER, W_ENV, W_CLOCK, W_N };
static const char *WNAME[W_N] = { "file system", "network", "child processes", "database", "timers", "environment", "clock" };
static int world_of_module(const char *m) {
    static const struct { const char *m; int w; } T[] = {
        { "node:fs", W_FS }, { "node:fs/promises", W_FS }, { "fs-extra", W_FS }, { "chokidar", W_FS }, { "glob", W_FS }, { "fast-glob", W_FS }, { "proper-lockfile", W_FS }, { "write-file-atomic", W_FS }, { "tar", W_FS }, { "yauzl", W_FS }, { "yazl", W_FS }, { "adm-zip", W_FS }, { "extract-zip", W_FS },
        { "node:http", W_NET }, { "node:https", W_NET }, { "node:net", W_NET }, { "node:tls", W_NET }, { "node:dns", W_NET }, { "node:dns/promises", W_NET }, { "node:dgram", W_NET }, { "node:http2", W_NET }, { "ws", W_NET }, { "undici", W_NET }, { "axios", W_NET }, { "node-fetch", W_NET }, { "https-proxy-agent", W_NET }, { "http-proxy-agent", W_NET }, { "socks-proxy-agent", W_NET }, { "ssh2", W_NET },
        { "node:child_process", W_PROC }, { "execa", W_PROC }, { "cross-spawn", W_PROC }, { "node-pty", W_PROC }, { "@lydell/node-pty", W_PROC }, { "tree-kill", W_PROC },
        { "node:sqlite", W_DB }, { "better-sqlite3", W_DB }, { "bun:sqlite", W_DB }, { "drizzle-orm", W_DB },
        { "node:timers", W_TIMER }, { "node:timers/promises", W_TIMER }, { "node:os", W_ENV } };
    for (size_t i = 0; i < sizeof T / sizeof *T; i++) if (!strcmp(m, T[i].m)) return T[i].w;
    return -1;
}
typedef struct { int n[W_N]; Set names[W_N]; } World;
static void hit(World *w, int k, const char *name) { w->n[k]++; set_add(&w->names[k], name, 1); }
static void world_of(const Outside *o, World *w) {
    memset(w, 0, sizeof *w);
    for (int i = 0; i < ntk; i++) {
        if (!ident(i)) continue;
        int dot = is(i - 1, ".");
        if (dot && !(is(i - 2, "globalThis"))) {
            if (is(i, "prepare") && is(i + 1, "(")) hit(w, W_DB, ".prepare");
            if (is(i, "transaction") && is(i + 1, "(")) hit(w, W_DB, ".transaction");
            continue;
        }
        const char *s = tk[i].s;
        if ((!strcmp(s, "setTimeout") || !strcmp(s, "setInterval") || !strcmp(s, "setImmediate") || !strcmp(s, "queueMicrotask")) && is(i + 1, "(")) { hit(w, W_TIMER, s); continue; }
        if (!strcmp(s, "fetch") && is(i + 1, "(") && !is(i - 1, "function") && !is(i - 1, "async")) { hit(w, W_NET, "fetch"); continue; }
        if (!strcmp(s, "WebSocket") && is(i - 1, "new")) { hit(w, W_NET, "new WebSocket"); continue; }
        if (!strcmp(s, "Date") && is(i - 1, "new") && is(i + 1, "(") && is(i + 2, ")")) { hit(w, W_CLOCK, "new Date()"); continue; }
        if (!strcmp(s, "Date") && is(i + 1, ".") && is(i + 2, "now")) { hit(w, W_CLOCK, "Date.now"); continue; }
        if (!strcmp(s, "performance") && is(i + 1, ".") && is(i + 2, "now")) { hit(w, W_CLOCK, "performance.now"); continue; }
        if (!strcmp(s, "process") && is(i + 1, ".") && ident(i + 2)) {
            static const char *E[] = { "env", "platform", "arch", "cwd", "argv", "pid", "ppid", "execPath", "version", "versions", "getuid" };
            const char *m = tk[i + 2].s;
            char b[64];
            snprintf(b, sizeof b, "process.%.40s", m);
            for (int k = 0; k < 11; k++) if (!strcmp(m, E[k])) hit(w, W_ENV, b);
            if (!strcmp(m, "hrtime")) hit(w, W_CLOCK, b);
            if (!strcmp(m, "kill")) hit(w, W_PROC, b);
        }
        for (int b = 0; b < o->nb; b++) {
            if (o->b[b].type || strcmp(s, o->b[b].local)) continue;
            int k = world_of_module(o->b[b].mod);
            if (k < 0) break;
            char chain[256];
            snprintf(chain, sizeof chain, "%.80s", s);
            int j = i + 1;
            for (;;) {
                int q = is(j, "?") && is(j + 1, ".") ? j + 1 : j;
                if (!is(q, ".") || !ident(q + 1)) break;
                size_t u = strlen(chain);
                snprintf(chain + u, sizeof chain - u, ".%.60s", tk[q + 1].s);
                j = q + 2;
            }
            if (is(j, "<")) { int d = 0, lim = j + 60; for (; j < ntk && j < lim; j++) { if (is(j, "<")) d++; else if (is(j, ">") && !--d) { j++; break; } } }
            if (is(j, "(")) hit(w, k, chain);
            break;
        }
    }
}
static int count_cases(int f) {
    load_tokens(f);
    int n = 0;
    for (int i = 0; i < ntk; i++) {
        if (!(is(i, "it") || is(i, "test")) || is(i - 1, ".")) continue;
        int j = i + 1;
        while (is(j, ".") && ident(j + 1)) j += 2;
        if (!(is(j, "(") || (tk[j < ntk ? j : i].t == 's'))) continue;
        int start = i == 0 || is(i - 1, "{") || is(i - 1, "}") || is(i - 1, ";") || is(i - 1, ")") || is(i - 1, "await") ||
                    (tl[i] > tl[i - 1] && !is(i - 1, ".") && !is(i - 1, "=") && !is(i - 1, "(") && !is(i - 1, ",") && !is(i - 1, "?") && !is(i - 1, ":") && !is(i - 1, "&") && !is(i - 1, "|"));
        if (start) n++;
    }
    return n;
}

/* ---- ledger files and the port ---- */
static const char *port_root;
static const char *rust_state(const char *rp) {
    char full[PATHN], line[4096];
    snprintf(full, sizeof full, "%s/%s", port_root, rp);
    FILE *f = fopen(full, "r");
    if (!f) return "absent";
    int n = 0, stub = 0;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n")] = 0;
        if (!n++) stub = starts(line, "//! Port of") && ends(line, "Not yet ported.");
    }
    fclose(f);
    return n == 1 && stub ? "skeleton" : "ported";
}

typedef struct { char *mod, *file, *names, *verdict, *missing; } Map;
static Map *maps; static int nmaps, cmaps;
static void load_map(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) { fprintf(stderr, "no map %s: every outside module is UNASSIGNED\n", path); return; }
    static char line[8192];
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (!*line || line[0] == '#') continue;
        char *s = strdup(line), *c[5];
        for (int i = 0; i < 5; i++) { c[i] = s ? s : ""; if (s) { char *t = strchr(s, '\t'); if (t) *t++ = 0; s = t; } }
        GROW(maps, nmaps, cmaps);
        maps[nmaps].mod = c[0]; maps[nmaps].file = c[1]; maps[nmaps].names = c[2]; maps[nmaps].verdict = c[3]; maps[nmaps++].missing = c[4];
    }
    fclose(f);
}
static const Map *map_of(const char *mod) {
    for (int i = 0; i < nmaps; i++) if (!strcmp(maps[i].mod, mod)) return &maps[i];
    return NULL;
}
/* is `name` declared pub in the port file */
static int pub_name(const char *rp, const char *name) {
    char full[PATHN], line[8192];
    snprintf(full, sizeof full, "%s/%s", port_root, rp);
    FILE *f = fopen(full, "r");
    if (!f) return 0;
    size_t l = strlen(name);
    int found = 0;
    while (!found && fgets(line, sizeof line, f)) {
        const char *p = line;
        while (*p == ' ' || *p == '\t') p++;
        if (!starts(p, "pub ")) continue;
        for (const char *q = strstr(p, name); q; q = strstr(q + 1, name)) {
            char a = q[-1], b = q[l];
            if (!(isalnum((unsigned char)a) || a == '_') && !(isalnum((unsigned char)b) || b == '_')) { found = 1; break; }
        }
    }
    fclose(f);
    return found;
}

/* ---- the nodes ---- */
typedef struct { char *name; int layer, extra, order_lines; int *f; int n, c; char sheet[256];
    long lines; int exports, cases; Set skel, none, norow; int noledger; long free_lines; } Node;
static Node *nodes; static int nnodes, cnodes;

static int is_test(const char *p) { return ends(p, ".test.ts") || ends(p, ".spec.ts") || ends(p, ".test.tsx") || ends(p, ".spec.tsx"); }
static void ensure_dir(const char *d) { mkdir(d, 0755); struct stat st; if (stat(d, &st) || !S_ISDIR(st.st_mode)) { fprintf(stderr, "no directory %s\n", d); exit(2); } }

/* the file a named import of f really comes from */
static int defining(int target, const char *name) {
    int hops[64], nh = 0;
    Found r;
    if (!find_name(target, name, 0, hops, &nh, &r)) return target;
    return r.file;
}
typedef struct { int file; Set names; } Dep;
typedef struct { Dep *d; int n, c; } Deps;
static void dep_add(Deps *D, int file, const char *name) {
    int i;
    for (i = 0; i < D->n; i++) if (D->d[i].file == file) break;
    if (i == D->n) { GROW(D->d, D->n, D->c); memset(&D->d[D->n], 0, sizeof *D->d); D->d[D->n++].file = file; }
    set_add(&D->d[i].names, name, 1);
}
static int cmpdep(const void *a, const void *b) { return ((const Dep *)a)->file - ((const Dep *)b)->file; }
static void deps_of(int f, Deps *D) {
    Sym *s = &syms[f];
    memset(D, 0, sizeof *D);
    load_tokens(f);
    for (int k = 0; k < s->ni; k++) {
        Imp *m = &s->i[k];
        char nm[512];
        if (!strcmp(m->name, "*")) {
            int any = 0;
            if (*m->local) for (int i = 0; i + 2 < ntk; i++)
                if (ident(i) && !is(i - 1, ".") && !strcmp(tk[i].s, m->local) && is(i + 1, ".") && ident(i + 2)) {
                    snprintf(nm, sizeof nm, "%s%s", m->type ? "type " : "", tk[i + 2].s);
                    dep_add(D, defining(m->target, tk[i + 2].s), nm); any = 1;
                }
            if (!any) dep_add(D, m->target, "(whole module)");
        } else if (!*m->name) dep_add(D, m->target, "(side effect)");
        else { snprintf(nm, sizeof nm, "%s%s", m->type ? "type " : "", m->name); dep_add(D, defining(m->target, m->name), nm); }
    }
    for (int k = 0; k < s->nx; k++) {
        Xp *x = &s->x[k];
        if (x->target < 0) continue;
        if (!x->orig) dep_add(D, x->target, "(re-exports all)");
        else { char nm[512]; snprintf(nm, sizeof nm, "%s%s", x->type ? "type " : "", x->orig); dep_add(D, defining(x->target, x->orig), nm); }
    }
    if (D->n) qsort(D->d, (size_t)D->n, sizeof *D->d, cmpdep);
}

static void tsv_field(const char *p, char *out, size_t cap) { snprintf(out, cap, "%s", p); out[strcspn(out, "\t\r\n")] = 0; }

int main(int argc, char **argv) {
    if (argc != 9) { fprintf(stderr, "usage: ROOT LEDGER JQ PORT ORDER ORDER_FILES MAP OUT\n"); return 2; }
    root = argv[1]; port_root = argv[4];
    const char *out = argv[8];
    char work[PATHN], sheetdir[PATHN];
    ensure_dir(out);
    snprintf(work, sizeof work, "%s/work", out); ensure_dir(work);
    snprintf(sheetdir, sizeof sheetdir, "%s/sheets", out); ensure_dir(sheetdir);
    excluded_f = out_open(work, "excluded-dirs.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n; char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_packages(argv[3]);
    load_ledger(argv[2]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    decls = calloc((size_t)nfiles, sizeof *decls);
    unres = out_open(work, "unresolved.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);
    load_map(argv[7]);

    /* externals over every zc-services file of the ledger */
    Set mods = { 0 }, vmods = { 0 };
    Set *mnames = calloc(512, sizeof *mnames);
    char **mkey = calloc(512, sizeof *mkey);
    int nkey = 0, nsvc = 0;
    for (int r = 0; r < nrows; r++) {
        if (strcmp(rows[r].f[3], "zc-services") || rows[r].file < 0) continue;
        nsvc++;
        load_tokens(rows[r].file);
        Outside o; outside_of(&o);
        for (int i = 0; i < o.n; i++) {
            int k;
            for (k = 0; k < nkey; k++) if (!strcmp(mkey[k], o.x[i].mod)) break;
            if (k == nkey) { if (nkey == 512) { fprintf(stderr, "too many modules\n"); return 2; } mkey[nkey++] = o.x[i].mod; }
            set_add(&mods, o.x[i].mod, 1);
            set_add(&vmods, o.x[i].mod, o.x[i].type_only ? 0 : 1);
            for (int q = 0; q < o.x[i].names.n; q++) set_add(&mnames[k], o.x[i].names.e[q].s, 1);
        }
    }
    set_sort(&mods);
    FILE *ex = out_open(out, "externals.tsv"), *rp = out_open(out, "replacements.tsv");
    fprintf(ex, "module\tfiles\tfiles_with_value_import\tnames_with_file_count\n");
    fprintf(rp, "module\tfiles\tfiles_with_value_import\tverdict\tport_file\tpublic_names\tmissing\tnames_the_services_take\n");
    int badnames = 0;
    for (int i = 0; i < mods.n; i++) {
        int k, v = 0;
        for (k = 0; k < nkey; k++) if (!strcmp(mkey[k], mods.e[i].s)) break;
        for (int q = 0; q < vmods.n; q++) if (!strcmp(vmods.e[q].s, mods.e[i].s)) v = vmods.e[q].n;
        fprintf(ex, "%s\t%d\t%d\t", mods.e[i].s, mods.e[i].n, v);
        set_print(ex, &mnames[k], 1, 200); fprintf(ex, "\n");
        const Map *m = map_of(mods.e[i].s);
        fprintf(rp, "%s\t%d\t%d\t%s\t%s\t%s\t%s\t", mods.e[i].s, mods.e[i].n, v,
                m ? m->verdict : "UNASSIGNED", m ? m->file : "", m ? m->names : "", m ? m->missing : "");
        set_print(rp, &mnames[k], 1, 200); fprintf(rp, "\n");
        if (m && *m->file && *m->names) {
            char b[2048]; snprintf(b, sizeof b, "%s", m->names);
            for (char *t = strtok(b, ", "); t; t = strtok(NULL, ", "))
                if (!pub_name(m->file, t)) { fprintf(stderr, "NOT PUB: %s in %s\n", t, m->file); badnames++; }
        }
    }
    fclose(ex); fclose(rp);
    printf("zc-services files read: %d; outside modules: %d; map rows: %d; names not found pub: %d\n", nsvc, mods.n, nmaps, badnames);

    /* nodes of layers 0 and 1, and logger */
    FILE *of = fopen(argv[5], "r");
    if (!of) { perror(argv[5]); return 2; }
    static char line[65536];
    int first = 1;
    while (fgets(line, sizeof line, of)) {
        if (first) { first = 0; continue; }
        char *c[7], *s = line;
        for (int i = 0; i < 7; i++) { c[i] = s ? s : ""; if (s) { char *t = strchr(s, '\t'); if (t) *t++ = 0; s = t; } }
        int layer = atoi(c[0]), extra = !strcmp(c[3], "logger");
        if (layer > 1 && !extra) continue;
        GROW(nodes, nnodes, cnodes);
        Node *n = &nodes[nnodes++];
        memset(n, 0, sizeof *n);
        n->name = strdup(c[3]); n->layer = layer; n->extra = extra; n->order_lines = atoi(c[6]);
        if (starts(c[3], "(root)/")) { snprintf(n->sheet, sizeof n->sheet, "root-%s", c[3] + 7); char *d = strrchr(n->sheet, '.'); if (d) *d = 0; }
        else snprintf(n->sheet, sizeof n->sheet, "%s", c[3]);
    }
    fclose(of);
    of = fopen(argv[6], "r");
    if (!of) { perror(argv[6]); return 2; }
    Set noledger_files = { 0 };
    while (fgets(line, sizeof line, of)) {
        char node[256], path[PATHN];
        char *t = strchr(line, '\t');
        if (!t) continue;
        *t++ = 0;
        tsv_field(line, node, sizeof node);
        tsv_field(t, path, sizeof path);
        for (int i = 0; i < nnodes; i++) if (!strcmp(nodes[i].name, node)) {
            int f = find_file(path);
            if (f >= 0 && files[f].ledger >= 0) { GROW(nodes[i].f, nodes[i].n, nodes[i].c); nodes[i].f[nodes[i].n++] = f; }
            else { nodes[i].noledger++; set_add(&noledger_files, path, 1); }
        }
    }
    fclose(of);

    /* test files and their targets */
    int *tests = NULL; int ntests = 0, ctests = 0;
    Deps *tdeps = NULL;
    for (int f = 0; f < nfiles; f++) if (is_test(files[f].path)) { GROW(tests, ntests, ctests); tests[ntests++] = f; }
    tdeps = calloc((size_t)ntests + 1, sizeof *tdeps);
    int *tcases = calloc((size_t)ntests + 1, sizeof *tcases);
    for (int t = 0; t < ntests; t++) {
        deps_of(tests[t], &tdeps[t]);
        /* a dynamic or whole import counts for the file named */
        tcases[t] = count_cases(tests[t]);
    }

    for (int ni = 0; ni < nnodes; ni++) {
        Node *N = &nodes[ni];
        Deps *D = calloc((size_t)N->n + 1, sizeof *D);
        Outside *O = calloc((size_t)N->n + 1, sizeof *O);
        World *W = calloc((size_t)N->n + 1, sizeof *W);
        int *ord = calloc((size_t)N->n + 1, sizeof *ord), *done = calloc((size_t)N->n + 1, sizeof *done), *cyc = calloc((size_t)N->n + 1, sizeof *cyc);
        int *blocked = calloc((size_t)N->n + 1, sizeof *blocked);
        for (int i = 0; i < N->n; i++) {
            deps_of(N->f[i], &D[i]);
            load_tokens(N->f[i]);
            outside_of(&O[i]);
            world_of(&O[i], &W[i]);
            N->lines += files[N->f[i]].lines;
        }
        /* port order: a file after the files of this directory that it imports */
        for (int step = 0; step < N->n; step++) {
            int best = -1, bestun = 1 << 30;
            for (int i = 0; i < N->n; i++) {
                if (done[i]) continue;
                int un = 0;
                for (int k = 0; k < D[i].n; k++) for (int j = 0; j < N->n; j++)
                    if (j != i && !done[j] && D[i].d[k].file == N->f[j]) un++;
                if (un < bestun) { bestun = un; best = i; }
            }
            done[best] = 1; cyc[best] = bestun > 0; ord[step] = best;
        }
        /* what is missing: per file, then carried along the order */
        for (int i = 0; i < N->n; i++) {
            for (int k = 0; k < D[i].n; k++) {
                int g = D[i].d[k].file, own = 0;
                for (int j = 0; j < N->n; j++) if (N->f[j] == g) own = 1;
                if (!own && files[g].ledger < 0) set_add(&N->norow, files[g].path, 1);
                if (own || files[g].ledger < 0) continue;
                const char *st = rust_state(rows[files[g].ledger].f[12]);
                if (strcmp(st, "ported")) { set_add(&N->skel, rows[files[g].ledger].f[12], 1); blocked[i] = 1; }
            }
            for (int k = 0; k < O[i].n; k++) {
                const Map *m = map_of(O[i].x[k].mod);
                if (!O[i].x[k].type_only && (!m || !strcmp(m->verdict, "NONE FOUND"))) { set_add(&N->none, O[i].x[k].mod, 1); blocked[i] = 1; }
            }
        }
        for (int round = 0; round < N->n; round++) for (int i = 0; i < N->n; i++) if (!blocked[i])
            for (int k = 0; k < D[i].n; k++) for (int j = 0; j < N->n; j++) if (D[i].d[k].file == N->f[j] && blocked[j]) blocked[i] = 1;
        for (int i = 0; i < N->n; i++) if (!blocked[i]) N->free_lines += files[N->f[i]].lines;

        char name[300];
        snprintf(name, sizeof name, "%s.md", N->sheet);
        FILE *o = out_open(sheetdir, name);
        fprintf(o, "# Port sheet: %s (layer %d%s)\n\n", N->name, N->layer, N->extra ? "; EXTRA sheet, not one of the 25" : "");
        fprintf(o, "Written by lanes/t24/tools/sheets.c; paths of the original are relative to its root.\n\n");
        fprintf(o, "- Files in the ledger: %d, lines: %ld (service-order.tsv gives the node %d lines); files of the node in no ledger row: %d.\n", N->n, N->lines, N->order_lines, N->noledger);
        fprintf(o, "- MISSING TODAY: ");
        if (!N->skel.n && !N->none.n) fprintf(o, "nothing.\n");
        else {
            fprintf(o, "%d skeleton files", N->skel.n);
            if (N->skel.n) { fprintf(o, " ("); set_print(o, &N->skel, 0, 40); fprintf(o, ")"); }
            fprintf(o, "; %d outside modules with no replacement", N->none.n);
            if (N->none.n) { fprintf(o, " ("); set_print(o, &N->none, 0, 40); fprintf(o, ")"); }
            fprintf(o, ".\n");
        }
        fprintf(o, "- Lines of files that wait on neither (through this directory's own files too): %ld.\n", N->free_lines);
        fprintf(o, "\n## Port order\n\n");
        for (int s = 0; s < N->n; s++) fprintf(o, "%d. %s%s\n", s + 1, files[N->f[ord[s]]].path, cyc[ord[s]] ? " (in an import circle with a later file)" : "");

        Set counted = { 0 };
        for (int s = 0; s < N->n; s++) {
            int i = ord[s], f = N->f[i];
            Row *r = &rows[files[f].ledger];
            fprintf(o, "\n## %s\n\n", files[f].path);
            fprintf(o, "(a) %ld lines; ledger id %s; Rust file %s (%s)%s%s\n", files[f].lines, r->f[0], r->f[12], rust_state(r->f[12]), *r->f[2] ? "; FLAG " : "", r->f[2]);

            /* (b) exports */
            Decls *X = decls_of(f);
            Set expnames = { 0 };
            fprintf(o, "\n(b) exports (kind name line):\n");
            int any = 0;
            for (int k = 0; k < X->n; k++) {
                Item_ *it = &X->d[k];
                if (!it->exported) continue;
                any = 1;
                set_add(&expnames, it->name, 1);
                fprintf(o, "- %s %s %d", it->kind, it->name, it->line);
                if (!strcmp(it->kind, "class")) {
                    fprintf(o, "; public methods: ");
                    if (it->methods.n) set_print(o, &it->methods, 0, 80); else fprintf(o, "none");
                }
                fprintf(o, "\n");
            }
            for (int k = 0; k < X->nr; k++) {
                Re *e = &X->r[k];
                any = 1;
                const char *kind = NULL, *from = NULL;
                if (e->star) {
                    fprintf(o, "- re-export %s of '%s' %d%s\n", e->name, e->spec, e->line, e->type ? " (type only)" : "");
                    continue;
                }
                if (e->spec) {
                    for (int q = 0; q < syms[f].nx; q++) {
                        Xp *x = &syms[f].x[q];
                        if (x->target >= 0 && x->orig && !strcmp(x->name, e->name)) {
                            int g = defining(x->target, x->orig);
                            kind = kind_in(g, x->orig); from = files[g].path;
                            break;
                        }
                    }
                    if (!from) from = e->spec;
                } else {
                    for (int q = 0; q < X->n; q++) if (!strcmp(X->d[q].name, e->orig)) { kind = X->d[q].kind; break; }
                    if (!kind) for (int q = 0; q < syms[f].ni; q++) if (!strcmp(syms[f].i[q].local, e->orig) && strcmp(syms[f].i[q].name, "*")) {
                        int g = defining(syms[f].i[q].target, syms[f].i[q].name);
                        kind = kind_in(g, syms[f].i[q].name); from = files[g].path;
                        break;
                    }
                }
                set_add(&expnames, e->name, 1);
                fprintf(o, "- %s %s %d", kind ? kind : (e->type ? "type" : "value"), e->name, e->line);
                if (from) fprintf(o, "; passed on from %s", from);
                if (strcmp(e->name, e->orig)) fprintf(o, "; declared as %s", e->orig);
                fprintf(o, "\n");
            }
            /* decls_of may have loaded another file's tokens: nothing below uses them */
            if (!any) fprintf(o, "- none\n");
            N->exports += expnames.n;

            /* (c) leans on */
            fprintf(o, "\n(c) leans on:\n");
            any = 0;
            for (int k = 0; k < D[i].n; k++) {
                int g = D[i].d[k].file;
                any = 1;
                if (files[g].ledger >= 0) {
                    Row *q = &rows[files[g].ledger];
                    fprintf(o, "- %s -> %s [%s]: ", files[g].path, q->f[12], rust_state(q->f[12]));
                } else fprintf(o, "- NO LEDGER ROW%s: %s: ", path_banned(files[g].path) ? " (banned by path)" : "", files[g].path);
                set_print(o, &D[i].d[k].names, 0, 60);
                fprintf(o, "\n");
            }
            for (int k = 0; k < O[i].n; k++) {
                Ext *e = &O[i].x[k];
                const Map *m = map_of(e->mod);
                any = 1;
                fprintf(o, "- outside %s%s [%s%s%s]: ", e->mod, e->type_only ? " (types only)" : "", m ? m->verdict : "UNASSIGNED", m && *m->file ? " " : "", m ? m->file : "");
                set_print(o, &e->names, 0, 60);
                fprintf(o, "\n");
            }
            if (!any) fprintf(o, "- nothing\n");

            /* (d) tests */
            fprintf(o, "\n(d) tests that import it (path, lines, cases):\n");
            any = 0;
            for (int t = 0; t < ntests; t++) {
                int has = 0;
                for (int k = 0; k < tdeps[t].n; k++) if (tdeps[t].d[k].file == f) has = 1;
                if (!has) continue;
                any = 1;
                fprintf(o, "- %s, %ld, %d\n", files[tests[t]].path, files[tests[t]].lines, tcases[t]);
                char key[32];
                snprintf(key, sizeof key, "%06d", t);
                set_add(&counted, key, 1);
            }
            if (!any) fprintf(o, "- none found\n");

            /* (e) world */
            fprintf(o, "\n(e) what it does to the world (calls):\n");
            any = 0;
            for (int k = 0; k < W_N; k++) {
                if (!W[i].n[k]) continue;
                any = 1;
                fprintf(o, "- %s %d: ", WNAME[k], W[i].n[k]);
                set_print(o, &W[i].names[k], 1, 24);
                fprintf(o, "\n");
            }
            if (!any) fprintf(o, "- none counted\n");
        }
        for (int q = 0; q < counted.n; q++) N->cases += tcases[atoi(counted.e[q].s)];
        fclose(o);
    }

    /* the summary */
    int *idx = calloc((size_t)nnodes, sizeof *idx), ni25 = 0;
    for (int i = 0; i < nnodes; i++) if (!nodes[i].extra) idx[ni25++] = i;
    for (int a = 1; a < ni25; a++) {
        int v = idx[a], b = a - 1;
        Node *V = &nodes[v];
        while (b >= 0) {
            Node *B = &nodes[idx[b]];
            int kv = !!(V->skel.n || V->none.n), kb = !!(B->skel.n || B->none.n);
            int less = kv != kb ? kv < kb : V->skel.n + V->none.n != B->skel.n + B->none.n ? V->skel.n + V->none.n < B->skel.n + B->none.n :
                       V->layer != B->layer ? V->layer < B->layer : strcmp(V->name, B->name) < 0;
            if (!less) break;
            idx[b + 1] = idx[b]; b--;
        }
        idx[b + 1] = v;
    }
    FILE *o = out_open(out, "SHEETS.md");
    fprintf(o, "# The 25 service directories of layers 0 and 1: what can be ported today\n\n");
    fprintf(o, "Written by lanes/t24/tools/sheets.c (command in lanes/t24/STATUS.md). Sheets: lanes/t24/sheets/.\n\n");
    fprintf(o, "| directory | sheet | layer | files | lines | exported names | test cases | skeletons leaned on | no replacement |\n|---|---|---|---|---|---|---|---|---|\n");
    long all = 0, today = 0, wrep = 0, wskel = 0, both = 0, freel = 0; int allf = 0, alle = 0, allc = 0, ntoday = 0;
    for (int a = 0; a < ni25; a++) {
        Node *N = &nodes[idx[a]];
        fprintf(o, "| %s | %s.md | %d | %d | %ld | %d | %d | %d | ", N->name, N->sheet, N->layer, N->n, N->lines, N->exports, N->cases, N->skel.n);
        if (N->none.n) set_print(o, &N->none, 0, 20); else fprintf(o, "-");
        fprintf(o, " |\n");
        all += N->lines; allf += N->n; alle += N->exports; allc += N->cases; freel += N->free_lines;
        if (!N->skel.n && !N->none.n) { today += N->lines; ntoday++; }
        if (N->none.n) wrep += N->lines;
        if (N->skel.n) wskel += N->lines;
        if (N->none.n && N->skel.n) both += N->lines;
    }
    fprintf(o, "\n## Sums (by directory)\n\n");
    fprintf(o, "- Directories: %d; ledger files: %d; lines: %ld; exported names: %d; test cases: %d (a test file is counted once per directory that it imports from).\n", ni25, allf, all, alle, allc);
    fprintf(o, "- LINES THAT CAN BE PORTED TODAY (nothing missing): %ld, in %d directories.\n", today, ntoday);
    fprintf(o, "- LINES THAT WAIT ON A REPLACEMENT: %ld.\n", wrep);
    fprintf(o, "- LINES THAT WAIT ON A SKELETON: %ld.\n", wskel);
    fprintf(o, "- Of these, %ld wait on both; %ld + %ld + %ld - %ld = %ld.\n", both, today, wrep, wskel, both, today + wrep + wskel - both);
    fprintf(o, "- By FILE instead of directory: %ld lines are in files that wait on neither.\n", freel);
    Set sk = { 0 }, nr = { 0 };
    for (int a = 0; a < ni25; a++) {
        Node *N = &nodes[idx[a]];
        for (int q = 0; q < N->skel.n; q++) set_add(&sk, N->skel.e[q].s, 1);
        for (int q = 0; q < N->norow.n; q++) set_add(&nr, N->norow.e[q].s, 1);
    }
    set_sort(&sk); set_sort(&nr);
    fprintf(o, "\n## What each skeleton file blocks\n\n| skeleton | directories | their lines | of them blocked by this file alone (no other skeleton, no missing module) |\n|---|---|---|---|\n");
    for (int k = 0; k < sk.n; k++) {
        long l = 0, alone = 0;
        for (int a = 0; a < ni25; a++) {
            Node *N = &nodes[idx[a]];
            for (int q = 0; q < N->skel.n; q++) if (!strcmp(N->skel.e[q].s, sk.e[k].s)) { l += N->lines; if (N->skel.n == 1 && !N->none.n) alone += N->lines; }
        }
        fprintf(o, "| %s | %d | %ld | %ld |\n", sk.e[k].s, sk.e[k].n, l, alone);
    }
    fprintf(o, "\n## Files with NO ledger row that directories lean on (not counted as missing above)\n\n| file | directories | which |\n|---|---|---|\n");
    for (int k = 0; k < nr.n; k++) {
        fprintf(o, "| %s | %d | ", nr.e[k].s, nr.e[k].n);
        int first_ = 1;
        for (int a = 0; a < ni25; a++) {
            Node *N = &nodes[idx[a]];
            for (int q = 0; q < N->norow.n; q++) if (!strcmp(N->norow.e[q].s, nr.e[k].s)) { fprintf(o, "%s%s", first_ ? "" : ", ", N->name); first_ = 0; }
        }
        fprintf(o, " |\n");
    }
    long today_norow = 0; int n_norow = 0;
    for (int a = 0; a < ni25; a++) { Node *N = &nodes[idx[a]]; if (!N->skel.n && !N->none.n && N->norow.n) { today_norow += N->lines; n_norow++; } }
    fprintf(o, "\nOf the lines that can be ported today, %ld (in %d directories) lean on a file with no ledger row.\n", today_norow, n_norow);
    fprintf(o, "\n## What each module with no replacement blocks\n\n| module | directories | their lines | of them blocked by this module alone (no skeleton, no other module) |\n|---|---|---|---|\n");
    for (int k = 0; k < nmaps; k++) {
        if (strcmp(maps[k].verdict, "NONE FOUND")) continue;
        int nd = 0; long l = 0, alone = 0;
        for (int a = 0; a < ni25; a++) {
            Node *N = &nodes[idx[a]];
            for (int q = 0; q < N->none.n; q++) if (!strcmp(N->none.e[q].s, maps[k].mod)) { nd++; l += N->lines; if (N->none.n == 1 && !N->skel.n) alone += N->lines; }
        }
        if (nd) fprintf(o, "| %s | %d | %ld | %ld |\n", maps[k].mod, nd, l, alone);
    }
    fprintf(o, "\n## Rules of the tool\n\n");
    fprintf(o, "- Missing: a file outside the directory that is imported and whose Rust file is a one-line skeleton or absent (type imports count); an outside module with a value import and the verdict NONE FOUND (lanes/t24/replacements.tsv, evidence by names). PARTLY does not block. A file in no ledger row does not block; the sheets name each.\n");
    fprintf(o, "- Test cases: it( and test( at the start of a statement, in *.test.ts and *.spec.ts files anywhere in the original that import a file by name (through re-exporting files).\n");
    fprintf(o, "- World counts: calls of names imported from the modules of each kind, plus the globals fetch, timers, process and Date. Calls through an injected object are not counted.\n");
    fprintf(o, "- Files of these directories in no ledger row: %d", noledger_files.n);
    if (noledger_files.n) { fprintf(o, " ("); set_print(o, &noledger_files, 0, 30); fprintf(o, ")"); }
    fprintf(o, ".\n");
    fclose(o);
    printf("nodes %d; ledger files %d; lines %ld; exports %d; cases %d; test files %d; today %ld; wait-replacement %ld; wait-skeleton %ld; both %ld; free-by-file %ld\n",
           ni25, allf, all, alle, allc, ntests, today, wrep, wskel, both, freel);
    for (int i = 0; i < nnodes; i++) if (nodes[i].extra) printf("extra %s: files %d lines %ld exports %d cases %d skel %d none %d\n", nodes[i].name, nodes[i].n, nodes[i].lines, nodes[i].exports, nodes[i].cases, nodes[i].skel.n, nodes[i].none.n);
    return 0;
}
