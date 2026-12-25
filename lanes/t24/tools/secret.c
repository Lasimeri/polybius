/* WHICH TYPES OF THE PORT CAN HOLD A SECRET AND CAN BE PRINTED (lane t24, run 12).
 *   tcc -Wall -Werror -run secret.c freq PORT_ROOT OUT_DIR
 *       writes OUT_DIR/FIELD-NAMES.txt: the 200 most frequent field names, 8 to a line, name=count
 *   tcc -Wall -Werror -run secret.c carriers PORT_ROOT OUT_DIR
 *       writes OUT_DIR/CARRIER-NAMES.txt: the port's type names that may carry a secret by what they are
 *   tcc -Wall -Werror -run secret.c all PORT_ROOT OUT_DIR COMMIT VERDICTS_TSV
 *       writes SECRET-TYPES.tsv, SECRET-HOLDERS.tsv, SECRET-BREAKS.tsv, CANDIDATES.tsv, SECRET-DEBUG.md
 *
 * THE WORDS, with the types each catches at commit 7e669a8 (the page prints them on every run):
 *   password 10, passphrase 3, secret 10, token 330, apikey 34, credential 30, authorization 42, cookie 2,
 *   privatekey 4, headers 111, appkey 3, passhash 2 (substring of the name without underscores);
 *   env 103, environment 9, header 22, auth/oauth 38, url 203, uri 51, endpoint 35, proxy 17 (one segment);
 *   host/hostname 30, command/commands 87 (whole name); args 63, arguments 11, argv 10, input 166,
 *   params 9 (last segment).
 * WHY env AND headers: an environment and a header map carry keys and tokens under any entry name.
 * ADDED to the brief's list after reading the 200 names: url uri endpoint proxy host (an address a user
 * wrote), args arguments argv input params command (free arguments of a call), auth oauth header
 * environment appkey passhash. LEFT OUT: bare `key` (mostly identifiers: key 49, workspace_key 48), and
 * content body output prompt text value config options as NAMES (the free-JSON shape below takes some).
 * THE CARRIER TYPES (a field whose TYPE can hold a secret, whatever its name), chosen after reading the
 * type names of mode carriers, with the types each catches: Headers 18, HeaderRecord 11, HeaderList 10,
 * SourceHeaders 1, EnvRecord 47, PluginEnv 3, CliEnv 2, ExecutionEnvOverlay 2, Url 8, ProxyEndpoint 4,
 * ProxyConfig 2, ModelRequestAuth 4, ModelExecutionRequestAuth 3, HelloAuth 2, HighspeedRequestAuth 2,
 * ZCodeProviderRequestAuth 2, McpAuthorizationCodeOAuthConfig 7, McpClientCredentialsOAuthConfig 2,
 * McpOAuthConfig 4, McpOAuthCanonicalCredentials 2, ZCodeProtocolMcpOAuth 2, McpServerAuthorization 2,
 * ZCodeMcpServerAuthorization 3, ZCodeOfficialMcpAuthConfig 3, ZCodeOfficialMcpAuthHeadersGranted 2,
 * ZCodeProviderRuntimeHeadersApplied 2, CredentialSnapshot 2, StoredCredentialPair 2,
 * ProviderProvisioningCredentialEntry 2, OAuthTokens 5, OAuthClientInformationMixed 10,
 * ApiKeyAccessConfig 2, ApiKeyAccessConfigObject 2, RewardsAuth 0, WebRemoteControlRelayAuthInit 2,
 * WebRemoteControlRelayAuthResponse 2, ProviderOptions 15, PluginOptionValues 6; the shapes string-map 33,
 * string-pairs 51, free-JSON 159. LEFT OUT: token counts, the tokenizers' Token, cancel tokens.
 *
 * It reads every .rs file under PORT_ROOT/crates once, at the start (no "target" directory), with a
 * tokenizer of its own (comments, strings, raw strings, chars against lifetimes). NOT SEEN: types,
 * fields and impls that only a macro_rules expansion makes, and build.rs output.
 */
#include <ctype.h>
#include <dirent.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

static void die(const char *m, const char *a) { fprintf(stderr, "secret: %s %s\n", m, a); exit(2); }
static void *grow(void *p, int n, int *c, size_t sz) {
    if (n < *c) return p;
    *c = *c ? *c * 2 : 16;
    p = realloc(p, (size_t)*c * sz);
    if (!p) die("out of memory", "");
    return p;
}
#define PUSH(a, n, c) ((a) = grow((a), (n), &(c), sizeof *(a)), &(a)[(n)++])
static char *dupn(const char *s, int n) {
    char *d = malloc((size_t)n + 1);
    if (!d) die("out of memory", "");
    memcpy(d, s, (size_t)n);
    d[n] = 0;
    return d;
}
static char *fmts(const char *f, ...) {
    char b[4096];
    va_list ap;
    va_start(ap, f);
    vsnprintf(b, sizeof b, f, ap);
    va_end(ap);
    return dupn(b, (int)strlen(b));
}

/* ---------------------------------------------------------------- files and tokens */
enum { ID, PU, STR, CHR, LIFE, NUM, DOC };
typedef struct { int k, at, len, line, m; } Tok;
typedef struct { char *local, *orig, *crate; int line; const char *mod; } Use;
static int has_module(const char *crate, const char *mod);
typedef struct {
    char *path, *crate, *src;
    int len, test_file;
    Tok *t; int n, c;
    char *test;                 /* per token: inside test code */
    Use *u; int nu, cu;
    char **glob; int ng, cg;    /* crates glob-imported */
} File;
static File *files; static int nfiles, cfiles;

static void add_tok(File *f, int k, int at, int len, int line) {
    Tok *t = PUSH(f->t, f->n, f->c);
    t->k = k; t->at = at; t->len = len; t->line = line; t->m = -1;
}
static int idch(unsigned char c) { return isalnum(c) || c == '_' || c >= 128; }
static void lex(File *f) {
    const char *s = f->src;
    int i = 0, n = f->len, line = 1;
    while (i < n) {
        char c = s[i];
        int st = i, l0 = line;
        if (c == '\n') { line++; i++; continue; }
        if (isspace((unsigned char)c)) { i++; continue; }
        if (c == '/' && i + 1 < n && s[i + 1] == '/') {
            while (i < n && s[i] != '\n') i++;
            if (i - st > 2 && s[st + 2] == '/' && !(i - st > 3 && s[st + 3] == '/')) add_tok(f, DOC, st + 3, i - st - 3, l0);
            continue;
        }
        if (c == '/' && i + 1 < n && s[i + 1] == '*') {
            int d = 1;
            i += 2;
            while (i < n && d) {
                if (s[i] == '\n') line++;
                if (s[i] == '*' && i + 1 < n && s[i + 1] == '/') { d--; i += 2; }
                else if (s[i] == '/' && i + 1 < n && s[i + 1] == '*') { d++; i += 2; }
                else i++;
            }
            continue;
        }
        { /* raw strings: r"", r#""#, br"", cr"" */
            int j = i;
            if ((s[j] == 'b' || s[j] == 'c') && j + 1 < n && s[j + 1] == 'r') j++;
            if (s[j] == 'r') {
                int h = 0, k = j + 1;
                while (k < n && s[k] == '#') { h++; k++; }
                if (k < n && s[k] == '"') {
                    k++;
                    for (;;) {
                        if (k >= n) break;
                        if (s[k] == '\n') line++;
                        if (s[k] == '"') {
                            int q = 0;
                            while (q < h && k + 1 + q < n && s[k + 1 + q] == '#') q++;
                            if (q == h) { k += 1 + h; break; }
                        }
                        k++;
                    }
                    add_tok(f, STR, st, k - st, l0);
                    i = k;
                    continue;
                }
                if (h == 1 && j == i && k < n && idch((unsigned char)s[k])) { /* r#ident */
                    i = k;
                    while (i < n && idch((unsigned char)s[i])) i++;
                    add_tok(f, ID, k, i - k, l0);
                    continue;
                }
            }
        }
        if (c == '"' || ((c == 'b' || c == 'c') && i + 1 < n && s[i + 1] == '"')) {
            i += c == '"' ? 1 : 2;
            while (i < n && s[i] != '"') {
                if (s[i] == '\\' && i + 1 < n) { if (s[i + 1] == '\n') line++; i += 2; continue; }
                if (s[i] == '\n') line++;
                i++;
            }
            i++;
            add_tok(f, STR, st, i - st, l0);
            continue;
        }
        if (c == '\'' || (c == 'b' && i + 1 < n && s[i + 1] == '\'')) {
            int j = i + (c == 'b' ? 2 : 1);
            if (j < n && s[j] == '\\') {
                j += 2;
                while (j < n && s[j] != '\'') j++;
                add_tok(f, CHR, st, j + 1 - st, l0);
                i = j + 1;
                continue;
            }
            if (j < n) {
                int k = j + 1;
                while (k < n && ((unsigned char)s[k] & 0xC0) == 0x80) k++;
                if (k < n && s[k] == '\'') { add_tok(f, CHR, st, k + 1 - st, l0); i = k + 1; continue; }
            }
            i = j;
            while (i < n && idch((unsigned char)s[i])) i++;
            add_tok(f, LIFE, st, i - st, l0);
            continue;
        }
        if (isdigit((unsigned char)c)) {
            while (i < n && (idch((unsigned char)s[i]) || (s[i] == '.' && i + 1 < n && isdigit((unsigned char)s[i + 1])))) i++;
            add_tok(f, NUM, st, i - st, l0);
            continue;
        }
        if (idch((unsigned char)c)) {
            while (i < n && idch((unsigned char)s[i])) i++;
            add_tok(f, ID, st, i - st, l0);
            continue;
        }
        if ((c == ':' && i + 1 < n && s[i + 1] == ':') || (c == '-' && i + 1 < n && s[i + 1] == '>') || (c == '=' && i + 1 < n && s[i + 1] == '>')) {
            add_tok(f, PU, i, 2, l0);
            i += 2;
            continue;
        }
        add_tok(f, PU, i, 1, l0);
        i++;
    }
    /* match () [] {} */
    int *stack = malloc(sizeof(int) * (size_t)(f->n + 1)), sp = 0;
    for (int k = 0; k < f->n; k++) {
        if (f->t[k].k != PU || f->t[k].len != 1) continue;
        char p = s[f->t[k].at];
        if (p == '(' || p == '[' || p == '{') stack[sp++] = k;
        else if ((p == ')' || p == ']' || p == '}') && sp) { int o = stack[--sp]; f->t[o].m = k; f->t[k].m = o; }
    }
    free(stack);
}
static int is(const File *f, int i, const char *w) {
    if (i < 0 || i >= f->n) return 0;
    const Tok *t = &f->t[i];
    return (t->k == ID || t->k == PU) && (int)strlen(w) == t->len && !memcmp(f->src + t->at, w, (size_t)t->len);
}
static int isk(const File *f, int i, int k) { return i >= 0 && i < f->n && f->t[i].k == k; }
static char *txt(const File *f, int i) { return dupn(f->src + f->t[i].at, f->t[i].len); }

static void walk(const char *root, const char *rel) {
    char *dir = fmts("%s/%s", root, rel);
    DIR *d = opendir(dir);
    if (!d) die("no directory", dir);
    struct dirent *e;
    char **names = 0; int n = 0, c = 0;
    while ((e = readdir(d))) {
        if (e->d_name[0] == '.' || !strcmp(e->d_name, "target")) continue;
        *PUSH(names, n, c) = dupn(e->d_name, (int)strlen(e->d_name));
    }
    closedir(d);
    for (int i = 0; i < n; i++)          /* sorted below by path */
    {
        char *r = fmts("%s/%s", rel, names[i]), *full = fmts("%s/%s", root, r);
        struct stat st;
        if (lstat(full, &st)) die("cannot stat", r);
        if (S_ISDIR(st.st_mode)) walk(root, r);
        else if (S_ISREG(st.st_mode) && strlen(r) > 3 && !strcmp(r + strlen(r) - 3, ".rs")) {
            File *f = PUSH(files, nfiles, cfiles);
            memset(f, 0, sizeof *f);
            f->path = r;
            const char *a = r + 7, *b = strchr(a, '/'); /* after "crates/" */
            f->crate = b ? dupn(a, (int)(b - a)) : dupn(a, (int)strlen(a));
            FILE *in = fopen(full, "rb");
            if (!in) die("cannot read", r);
            f->src = malloc((size_t)st.st_size + 1);
            f->len = (int)fread(f->src, 1, (size_t)st.st_size, in);
            f->src[f->len] = 0;
            fclose(in);
        }
    }
    free(names);
}
static int by_path(const void *a, const void *b) { return strcmp(((const File *)a)->path, ((const File *)b)->path); }

/* ---------------------------------------------------------------- items */
typedef struct { char *variant, *name; int type, line, from, to, doc_from, doc_to; } Field;
typedef struct {
    char *name, *crate;
    int file, line, kind;       /* 'S' struct, 'E' enum, 'U' union, 'A' alias */
    int vis;                    /* 0 private, 1 restricted, 2 pub */
    int test, derived, derives_error, hand_file, hand_line;
    int from, to;               /* alias: tokens of the right side */
    char *needs;                /* trait that needs Debug */
} Type;
static Type *types; static int ntypes, ctypes;
static Field *fields; static int nfields, cfields;
typedef struct { char *name, *supers; } Trait;
static Trait *traits; static int ntraits, ctraits;
typedef struct { char *trait, *type; int file, line; } Impl;
static Impl *impls; static int nimpls, cimpls;
typedef struct { int file; char *name, *path; int test; } Mod;
static Mod *mods; static int nmods, cmods;

/* skip a generic list that starts at '<'; returns the token after it */
static int skip_angles(const File *f, int i) {
    int d = 0;
    for (; i < f->n; i++) {
        if (is(f, i, "<")) d++;
        else if (is(f, i, ">")) { if (!--d) return i + 1; }
        else if ((is(f, i, "(") || is(f, i, "[") || is(f, i, "{")) && f->t[i].m > i) i = f->t[i].m;
    }
    return i;
}
/* end of a type that starts at i: the first ',' at depth 0, or `end` */
static int type_end(const File *f, int i, int end) {
    int d = 0;
    for (; i < end; i++) {
        if (is(f, i, "<")) d++;
        else if (is(f, i, ">")) d--;
        else if ((is(f, i, "(") || is(f, i, "[") || is(f, i, "{")) && f->t[i].m > i) i = f->t[i].m;
        else if (d <= 0 && is(f, i, ",")) return i;
    }
    return end;
}
/* skips docs, attributes and visibility; records the docs */
static int lead(const File *f, int i, int end, int *df, int *dt, int *vis) {
    *df = *dt = -1;
    while (i < end) {
        if (isk(f, i, DOC)) { if (*df < 0) *df = i; *dt = ++i; continue; }
        if (is(f, i, "#") && is(f, i + 1, "[") && f->t[i + 1].m > 0) { i = f->t[i + 1].m + 1; continue; }
        if (is(f, i, "pub")) {
            if (vis) *vis = 2;
            i++;
            if (is(f, i, "(") && f->t[i].m > 0) { if (vis) *vis = 1; i = f->t[i].m + 1; }
            continue;
        }
        break;
    }
    return i;
}
static void add_field(int type, const char *variant, const char *name, int line, int from, int to, int df, int dt) {
    Field *x = PUSH(fields, nfields, cfields);
    x->type = type; x->variant = dupn(variant, (int)strlen(variant)); x->name = dupn(name, (int)strlen(name));
    x->line = line; x->from = from; x->to = to; x->doc_from = df; x->doc_to = dt;
}
static void named_fields(const File *f, int type, const char *variant, int open) {
    int i = open + 1, end = f->t[open].m;
    while (i < end) {
        int df, dt;
        i = lead(f, i, end, &df, &dt, 0);
        if (i >= end || !isk(f, i, ID) || !is(f, i + 1, ":")) { i++; continue; }
        int e = type_end(f, i + 2, end);
        add_field(type, variant, txt(f, i), f->t[i].line, i + 2, e, df, dt);
        i = e + 1;
    }
}
static void tuple_fields(const File *f, int type, const char *variant, int open, int vdf, int vdt) {
    int i = open + 1, end = f->t[open].m, k = 0;
    while (i < end) {
        int df, dt;
        i = lead(f, i, end, &df, &dt, 0);
        if (i >= end) break;
        int e = type_end(f, i, end);
        char num[16];
        snprintf(num, sizeof num, "%d", k++);
        add_field(type, variant, num, f->t[i].line, i, e, df < 0 ? vdf : df, df < 0 ? vdt : dt);
        i = e + 1;
    }
}
static void variants(const File *f, int type, int open) {
    int i = open + 1, end = f->t[open].m;
    while (i < end) {
        int df, dt;
        i = lead(f, i, end, &df, &dt, 0);
        if (i >= end || !isk(f, i, ID)) { i++; continue; }
        char *v = txt(f, i);
        i++;
        if (is(f, i, "{") && f->t[i].m > 0) { named_fields(f, type, v, i); i = f->t[i].m + 1; }
        else if (is(f, i, "(") && f->t[i].m > 0) { tuple_fields(f, type, v, i, df, dt); i = f->t[i].m + 1; }
        while (i < end && !is(f, i, ",")) i++;
        i++;
    }
}
static int range_has(const File *f, int a, int b, const char *w) {
    for (int i = a; i <= b; i++) if (is(f, i, w)) return 1;
    return 0;
}
/* end of the item that starts after an attribute: the matching '}' of its first brace, or ';' */
static int item_end(const File *f, int i) {
    for (; i < f->n; i++) {
        if (is(f, i, ";")) return i;
        if (is(f, i, "{")) return f->t[i].m > 0 ? f->t[i].m : f->n - 1;
        if ((is(f, i, "(") || is(f, i, "[")) && f->t[i].m > i) i = f->t[i].m;
    }
    return f->n - 1;
}
/* marks test code: items under cfg(test) or test attributes, and #![cfg(test)] */
static void mark_tests(File *f) {
    f->test = calloc((size_t)f->n + 1, 1);
    for (int i = 0; i + 1 < f->n; i++) {
        if (!is(f, i, "#")) continue;
        int inner = is(f, i + 1, "!"), o = i + 1 + inner;
        if (!is(f, o, "[") || f->t[o].m < 0) continue;
        int e = f->t[o].m;
        int t = (is(f, o + 1, "cfg") && range_has(f, o, e, "test") && !range_has(f, o, e, "not")) || is(f, o + 1, "test") ||
                (range_has(f, o + 1, e, "test") && is(f, e - 1, "test") && is(f, e - 2, "::"));
        if (!t) continue;
        if (inner) { f->test_file = 1; continue; }
        int end = item_end(f, e + 1);
        for (int k = i; k <= end; k++) f->test[k] = 1;
    }
}
static char *crate_of_seg(const char *seg, const char *own) {
    if (!strcmp(seg, "crate") || !strcmp(seg, "super") || !strcmp(seg, "self")) return (char *)own;
    for (int i = 0; i < nfiles; i++) {
        const char *a = files[i].crate, *b = seg;
        while (*a && *b && (*a == *b || (*a == '-' && *b == '_'))) a++, b++;
        if (!*a && !*b) return files[i].crate;
    }
    return 0;
}
/* use tree: tokens [i,end) with the crate found at its first segment; returns after the tree */
static int use_tree(File *f, int i, int end, char *crate, const char *last) {
    while (i < end) {
        if (is(f, i, "::")) { i++; continue; }
        if (is(f, i, "{") && f->t[i].m > 0) {
            int j = i + 1, e = f->t[i].m;
            while (j < e) { j = use_tree(f, j, e, crate, last); if (is(f, j, ",")) j++; else if (j < e) j++; }
            return e + 1;
        }
        if (is(f, i, "*")) {
            if (crate && strcmp(crate, "-")) *PUSH(f->glob, f->ng, f->cg) = crate;
            return i + 1;
        }
        if (!isk(f, i, ID)) return i;
        char *seg = txt(f, i);
        if (!crate && !last) {
            crate = crate_of_seg(seg, f->crate);
            if (!crate) crate = has_module(f->crate, seg) ? f->crate : "-"; /* "-": std or an outside crate */
        }
        if (is(f, i + 1, "::")) { last = seg; i += 2; continue; }
        const char *orig = !strcmp(seg, "self") && last ? last : seg;
        const char *local = orig;
        int j = i + 1;
        if (is(f, j, "as") && isk(f, j + 1, ID)) { local = txt(f, j + 1); j += 2; }
        Use *u = PUSH(f->u, f->nu, f->cu);
        u->local = dupn(local, (int)strlen(local)); u->orig = dupn(orig, (int)strlen(orig));
        u->crate = crate; u->line = f->t[i].line; u->mod = last;
        return j;
    }
    return i;
}
/* the last path segment of a type or trait written at i (before `stop`) */
static char *last_seg(const File *f, int i, int stop) {
    char *s = 0;
    for (; i < stop; i++) {
        if (isk(f, i, LIFE) || is(f, i, "&") || is(f, i, "mut") || is(f, i, "dyn") || is(f, i, "::") || is(f, i, "!")) continue;
        if (!isk(f, i, ID)) break;
        s = txt(f, i);
        if (is(f, i + 1, "::")) continue;
        break;
    }
    return s;
}
static void parse(int fi) {
    File *f = &files[fi];
    int *attrs = 0, na = 0, ca = 0, vis = 0;
    for (int i = 0; i < f->n; i++) {
        if (isk(f, i, DOC)) continue;
        if (is(f, i, "#")) {
            int o = i + 1 + is(f, i + 1, "!");
            if (is(f, o, "[") && f->t[o].m > 0) { *PUSH(attrs, na, ca) = o; i = f->t[o].m; continue; }
        }
        if (is(f, i, "pub")) {
            vis = 2;
            if (is(f, i + 1, "(") && f->t[i + 1].m > 0) { vis = 1; i = f->t[i + 1].m; }
            continue;
        }
        if ((is(f, i, "struct") || is(f, i, "enum") || (is(f, i, "union") && (is(f, i + 2, "{") || is(f, i + 2, "<")))) && isk(f, i + 1, ID)) {
            int ti = ntypes;
            Type *t = PUSH(types, ntypes, ctypes);
            memset(t, 0, sizeof *t);
            t->name = txt(f, i + 1); t->crate = f->crate; t->file = fi; t->line = f->t[i + 1].line;
            t->kind = is(f, i, "struct") ? 'S' : is(f, i, "enum") ? 'E' : 'U';
            t->vis = vis; t->test = f->test[i] || f->test_file; t->hand_file = -1;
            for (int a = 0; a < na; a++) {
                int o = attrs[a], e = f->t[o].m;
                for (int k = o + 1; k < e; k++) {
                    if (!is(f, k, "derive") || !is(f, k + 1, "(")) continue;
                    for (int m = k + 2; m < f->t[k + 1].m; m++) {
                        if (is(f, m, "Debug")) t->derived = 1;
                        if (is(f, m, "Error")) t->derives_error = 1;
                    }
                }
            }
            int j = i + 2;
            if (is(f, j, "<")) j = skip_angles(f, j);
            while (j < f->n && !is(f, j, "{") && !is(f, j, "(") && !is(f, j, ";")) j = is(f, j, "<") ? skip_angles(f, j) : j + 1;
            if (is(f, j, "{") && f->t[j].m > 0) {
                if (t->kind == 'E') variants(f, ti, j); else named_fields(f, ti, "", j);
                i = f->t[j].m;
            } else if (is(f, j, "(") && f->t[j].m > 0) { tuple_fields(f, ti, "", j, -1, -1); i = f->t[j].m; }
            else i = j;
        } else if (is(f, i, "type") && isk(f, i + 1, ID) && !f->test[i]) {
            int j = i + 2;
            if (is(f, j, "<")) j = skip_angles(f, j);
            if (is(f, j, "=")) {
                int e = j + 1;
                while (e < f->n && !is(f, e, ";")) e = (is(f, e, "(") || is(f, e, "[") || is(f, e, "{")) && f->t[e].m > e ? f->t[e].m + 1 : e + 1;
                Type *t = PUSH(types, ntypes, ctypes);
                memset(t, 0, sizeof *t);
                t->name = txt(f, i + 1); t->crate = f->crate; t->file = fi; t->line = f->t[i + 1].line;
                t->kind = 'A'; t->from = j + 1; t->to = e; t->hand_file = -1;
                i = e;
            }
        } else if (is(f, i, "trait") && isk(f, i + 1, ID)) {
            Trait *t = PUSH(traits, ntraits, ctraits);
            t->name = txt(f, i + 1);
            char b[2048] = " ";
            int j = i + 2;
            if (is(f, j, "<")) j = skip_angles(f, j);
            int colon = is(f, j, ":");
            for (; j < f->n && !is(f, j, "{") && !is(f, j, ";") && !is(f, j, "where"); j++) {
                if (is(f, j, "<")) { j = skip_angles(f, j) - 1; continue; }
                if (colon && isk(f, j, ID) && !is(f, j + 1, "::") && strlen(b) + (size_t)f->t[j].len + 2 < sizeof b) { strcat(b, txt(f, j)); strcat(b, " "); }
            }
            t->supers = dupn(b, (int)strlen(b));
        } else if (is(f, i, "impl")) {
            int j = i + 1;
            if (is(f, j, "<")) j = skip_angles(f, j);
            int k = j, fr = -1;
            while (k < f->n && !is(f, k, "{") && !is(f, k, ";") && !is(f, k, "where")) {
                if (is(f, k, "<")) { k = skip_angles(f, k); continue; }
                if (is(f, k, "for") && !is(f, k + 1, "<")) fr = k;
                k++;
            }
            if (fr > 0) {
                /* the trait is the last segment before its generics */
                char *tr = last_seg(f, j, fr), *ty = last_seg(f, fr + 1, k);
                if (tr && ty) {
                    Impl *m = PUSH(impls, nimpls, cimpls);
                    m->trait = tr; m->type = ty; m->file = fi; m->line = f->t[i].line;
                }
            }
        } else if (is(f, i, "mod") && isk(f, i + 1, ID) && is(f, i + 2, ";")) {
            Mod *m = PUSH(mods, nmods, cmods);
            m->file = fi; m->name = txt(f, i + 1); m->path = 0; m->test = f->test[i];
            for (int a = 0; a < na; a++)
                if (is(f, attrs[a] + 1, "path") && isk(f, attrs[a] + 3, STR)) {
                    const Tok *s = &f->t[attrs[a] + 3];
                    m->path = dupn(f->src + s->at + 1, s->len - 2);
                }
        } else if (is(f, i, "use")) {
            int e = i + 1;
            while (e < f->n && !is(f, e, ";")) e = is(f, e, "{") && f->t[e].m > e ? f->t[e].m + 1 : e + 1;
            use_tree(f, i + 1, e, 0, 0);
            i = e;
        }
        na = 0;
        vis = 0;
    }
    free(attrs);
}
static int find_file(const char *path) {
    File k;
    k.path = (char *)path;
    File *p = bsearch(&k, files, (size_t)nfiles, sizeof *files, by_path);
    return p ? (int)(p - files) : -1;
}
/* files declared by `#[cfg(test)] mod x;`, their children, and the tests/ benches/ directories */
static void spread_tests(void) {
    for (int i = 0; i < nfiles; i++)
        if (strstr(files[i].path, "/tests/") || strstr(files[i].path, "/benches/")) files[i].test_file = 1;
    for (int round = 0; round < 8; round++)
        for (int i = 0; i < nmods; i++) {
            File *f = &files[mods[i].file];
            if (!mods[i].test && !f->test_file) continue;
            char *dir = dupn(f->path, (int)(strrchr(f->path, '/') - f->path));
            const char *base = strrchr(f->path, '/') + 1;
            char *own = strcmp(base, "mod.rs") && strcmp(base, "lib.rs") && strcmp(base, "main.rs")
                            ? fmts("%s/%.*s", dir, (int)strlen(base) - 3, base) : dir;
            int k = -1;
            if (mods[i].path) k = find_file(fmts("%s/%s", dir, mods[i].path));
            else {
                k = find_file(fmts("%s/%s.rs", own, mods[i].name));
                if (k < 0) k = find_file(fmts("%s/%s/mod.rs", own, mods[i].name));
            }
            if (k >= 0) files[k].test_file = 1;
        }
    for (int i = 0; i < ntypes; i++) if (files[types[i].file].test_file) types[i].test = 1;
}

static const char *port_root; /* where the lane lists are found from */
static void load(const char *root) {
    port_root = root;
    walk(root, "crates");
    qsort(files, (size_t)nfiles, sizeof *files, by_path);
    for (int i = 0; i < nfiles; i++) { lex(&files[i]); mark_tests(&files[i]); }
    for (int i = 0; i < nfiles; i++) parse(i);
    spread_tests();
}

/* ---------------------------------------------------------------- field names */
typedef struct { const char *s; int n; } Count;
static int by_str(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static int by_count(const void *a, const void *b) {
    const Count *x = a, *y = b;
    return x->n != y->n ? y->n - x->n : strcmp(x->s, y->s);
}
static void freq(const char *out) {
    char **v = 0; int n = 0, c = 0;
    for (int i = 0; i < nfields; i++)
        if (!isdigit((unsigned char)fields[i].name[0])) *PUSH(v, n, c) = fields[i].name;
    qsort(v, (size_t)n, sizeof *v, by_str);
    Count *u = 0; int nu = 0, cu = 0;
    for (int i = 0; i < n; i++) {
        if (nu && !strcmp(u[nu - 1].s, v[i])) u[nu - 1].n++;
        else { Count *x = PUSH(u, nu, cu); x->s = v[i]; x->n = 1; }
    }
    qsort(u, (size_t)nu, sizeof *u, by_count);
    FILE *o = fopen(fmts("%s/FIELD-NAMES.txt", out), "w");
    if (!o) die("cannot write in", out);
    fprintf(o, "files %d, types %d, named fields %d, distinct names %d\n", nfiles, ntypes, n, nu);
    for (int i = 0; i < nu && i < 200; i++) fprintf(o, "%s=%d%s", u[i].s, u[i].n, i % 8 == 7 ? "\n" : " ");
    fprintf(o, "\nDISTINCT NAMES that hold one of: key url uri arg auth env header pass cred bearer sign cmd command endpoint proxy input param\n");
    static const char *probe[] = { "key", "url", "uri", "arg", "auth", "env", "header", "pass", "cred", "bearer", "sign", "cmd", "command", "endpoint", "proxy", "input", "param" };
    for (size_t p = 0; p < sizeof probe / sizeof *probe; p++) {
        int names = 0, k = 0;
        fprintf(o, "%s:", probe[p]);
        for (int i = 0; i < nu; i++) {
            if (!strstr(u[i].s, probe[p])) continue;
            if (k < 14) { fprintf(o, " %s=%d", u[i].s, u[i].n); k++; }
            names++;
        }
        fprintf(o, " (%d names)\n", names);
    }
    fclose(o);
}

static int users_of(int t);
#include "secret2.h"

int main(int argc, char **argv) {
    if (argc < 4) die("usage", "secret.c MODE PORT_ROOT OUT_DIR ...");
    load(argv[2]);
    if (!strcmp(argv[1], "freq")) freq(argv[3]);
    else if (!strcmp(argv[1], "all") && argc == 6) all(argv[3], argv[4], argv[5]);
    else if (!strcmp(argv[1], "carriers")) carrier_names(argv[3]);
    else die("unknown mode", argv[1]);
    return 0;
}
