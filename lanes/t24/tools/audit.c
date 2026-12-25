/* THE AUDIT of the files that count as ported (lane t24, run 7).
 *   tcc -Wall -Werror -run audit.c ORIGINAL_ROOT LEDGER_TSV PORT_ROOT OUT_DIR COMMIT VERDICTS_TSV MODE
 * MODE: "headers"  writes OUT_DIR/work/header-sample.txt (30 headers, every Nth ported Rust file by path)
 *       "all"      writes OUT_DIR/PORT-AUDIT.tsv, PORT-AUDIT.md, ledger-status-proposal.tsv,
 *                  work/check-sample.tsv
 *       a crate    writes OUT_DIR/work/audit-CRATE.tsv (the table for one package)
 *
 * IT IS BY NAMES. A name found proves no body; a name missing may be a rename.
 *
 * ROWS: ledger class PORT whose Rust file has more than one line (newline count).
 * EXPORTS of the original: top level `export` statements. VALUES: function, class, const, let, var,
 * enum, namespace. TYPES: interface, type alias, anything under `export declare`, `export type {..}`.
 * RE-EXPORTS (`export .. from`, or `export {x}` of an imported x) are listed apart. A default export
 * without a name of its own is counted in its own column and in neither list.
 * RULE OF NAMES: a value name and a Rust item name are equal after dropping underscores and ignoring
 * case (so getMCPServer = get_mcp_server = GET_MCP_SERVER). function/const/let/var/namespace must be
 * a Rust fn, const, static or macro_rules (namespace also mod); class/enum must be a struct, enum,
 * trait, union or type alias. Items in `#[cfg(test)]` and items inside fn bodies do not count. A fn or
 * const inside impl/trait counts as found IN THE FILE and is marked "method". Methods of a class of the
 * original are NOT listed: a class is one name. Items made by macro invocations are not seen.
 * THE ENUM IDIOM: a constant X that the original also exports as a type X may be a Rust struct, enum,
 * trait, union or alias X ("as-type").
 * ELSEWHERE: a free (not impl/trait) item of the same crate's src in another file; or, when the file
 * itself names it in a `use`, a free item of any crate.
 * HEADER: the leading comment lines of the Rust file (`//`, `//!`, block comments; blank lines and
 * `#![..]` allowed; ends at the first other line or `///`).
 * CLASSES: TYPES-ONLY no value export. BY-NAMES-WHOLE every value export found in the file.
 * MOVED none missing, some only elsewhere. GAPS a value export found nowhere. THIN original exports
 * values, no gap, and Rust newlines / original newlines < THIN_SHARE. HEADER-OPEN a header word.
 */
#define NO_SHEETS_MAIN
#include "sheets5.c"

#define THIN_SHARE 0.50
/* header words; the second field: 1 = compared with case, 0 = without.
 * THE LIST: the words of the brief, plus "in part". Rule of the 30 headers read for it: every 60th of
 * the 1822 Rust files under src with more than one line, by path, the first 12 header lines of each
 * (mode "headers"). Seen there: "not ported"/"Not ported" and "in part"; the others are the brief's.
 * "NOT WHOLE" and "NOT HERE" (compared with case) were added after the check by reading, which met them.
 * "skeleton.sh" (the generator named in module files) is not a hit of "skeleton". */
static const struct { const char *w; int cs; } WORDS[] = {
    { "OPEN", 1 }, { "NOT WHOLE", 1 }, { "NOT HERE", 1 }, { "not ported", 0 }, { "in part", 0 }, { "stand-in", 0 }, { "not yet", 0 }, { "skeleton", 0 },
    { "not this run", 0 }, { "partial", 0 }, { "missing", 0 }, { "later", 0 },
};
#define NWORDS ((int)(sizeof WORDS / sizeof *WORDS))

/* ================= the original: exports ================= */
typedef struct { char *name, *local; int kind; } V_;   /* kind: f function, c class, k const, e enum, n namespace */
typedef struct {
    V_ *v; int nv, cv;
    char **t; int nt, ct;
    char **r; int nr, cr;
    int unnamed, local_values;
} Ex;
typedef struct { char *name; int kind, type, exported; } Ld;
static Ld *ld; static int nld, cld;
static char **imp; static int nimp, cimp;

static void ex_value(Ex *x, const char *name, int kind) {
    for (int i = 0; i < x->nv; i++) if (!strcmp(x->v[i].name, name)) return;
    GROW(x->v, x->nv, x->cv); x->v[x->nv].name = strdup(name); x->v[x->nv].local = NULL; x->v[x->nv++].kind = kind;
}
static void ex_str(char ***a, int *n, int *c, const char *s) {
    for (int i = 0; i < *n; i++) if (!strcmp((*a)[i], s)) return;
    GROW(*a, *n, *c); (*a)[(*n)++] = strdup(s);
}
static void ld_add(const char *name, int kind, int type, int exported) {
    GROW(ld, nld, cld); ld[nld].name = strdup(name); ld[nld].kind = kind; ld[nld].type = type; ld[nld++].exported = exported;
}
static int decl_kind(int j, int *type) {
    *type = 0;
    if (is(j, "function")) return 'f';
    if (is(j, "class")) return 'c';
    if (is(j, "const") || is(j, "let") || is(j, "var")) return 'k';
    if (is(j, "enum")) return 'e';
    if (is(j, "namespace")) return 'n';
    if (is(j, "type") || is(j, "interface")) { *type = 1; return 't'; }
    return 0;
}

static void exports_of_file(int f, Ex *x) {
    memset(x, 0, sizeof *x);
    nld = 0; nimp = 0;
    load_tokens(f);
    static Item it[4096];
    typedef struct { char *a, *b; int type; } Cl;
    Cl *cl = NULL; int ncl = 0, ccl = 0;
    int level = 0;
    for (int i = 0; i < ntk; i++) {
        if (opens(i)) { level++; continue; }
        if (closes(i)) { level--; continue; }
        if (level || !ident(i) || is(i - 1, ".")) continue;
        if (is(i, "import") && !is(i + 1, "(") && !is(i + 1, ".")) {
            int j = i + 1;
            if (is(j, "type") && !is(j + 1, "from")) j++;
            for (; j < ntk && !str(j) && !is(j, ";"); j++) {
                if (is(j, "{")) {
                    int n, e = braces(j, it, &n, 4096);
                    for (int k = 0; k < n; k++) ex_str(&imp, &nimp, &cimp, it[k].b);
                    j = e - 1;
                } else if (ident(j) && !is(j, "from") && !is(j, "as") && !is(j, "type")) ex_str(&imp, &nimp, &cimp, tk[j].s);
            }
            i = j;
            continue;
        }
        int exp = is(i, "export"), j = i, def = 0, ambient = 0;
        if (exp) {
            j++;
            int type = 0;
            if (is(j, "type") && (is(j + 1, "{") || is(j + 1, "*"))) { type = 1; j++; }
            if (is(j, "*")) {
                char b[1024];
                int k = j + 1;
                const char *ns = "*";
                if (is(k, "as")) { ns = tk[k + 1].s; k += 2; }
                if (is(k, "from") && str(k + 1)) { snprintf(b, sizeof b, "%s from %s", ns, tk[k + 1].s); ex_str(&x->r, &x->nr, &x->cr, b); i = k + 1; }
                continue;
            }
            if (is(j, "{")) {
                int n, e = braces(j, it, &n, 4096);
                int from = is(e, "from") && str(e + 1);
                for (int k = 0; k < n; k++) {
                    if (from) ex_str(&x->r, &x->nr, &x->cr, it[k].b);
                    else { GROW(cl, ncl, ccl); cl[ncl].a = strdup(it[k].a); cl[ncl].b = strdup(it[k].b); cl[ncl++].type = type || it[k].type; }
                }
                i = from ? e + 1 : e - 1;
                continue;
            }
            if (is(j, "default")) { def = 1; j++; }
            if (is(j, "=")) { x->unnamed++; continue; }
        }
        while (is(j, "declare") || is(j, "abstract") || is(j, "async")) { if (is(j, "declare")) ambient = 1; j++; }
        if (is(j, "const") && is(j + 1, "enum")) j++;
        int type, kind = decl_kind(j, &type);
        if (!exp && (is(i - 1, "=") || is(i - 1, ":") || is(i - 1, ",") || is(i - 1, "("))) continue;
        if (!kind) {
            if (def) {
                if (ident(j) && !is(j + 1, "(") && !is(j + 1, ".") && !is(j + 1, "{")) { GROW(cl, ncl, ccl); cl[ncl].a = strdup(tk[j].s); cl[ncl].b = strdup(tk[j].s); cl[ncl++].type = 0; }
                else x->unnamed++;
            }
            continue;
        }
        if (ambient) type = 1;
        int n = j + 1;
        if (is(n, "*")) n++;
        if (kind == 'k' && (is(n, "{") || is(n, "["))) {
            int d = 0;
            for (; n < ntk; n++) {
                if (opens(n)) d++;
                else if (closes(n)) { if (!--d) break; }
                else if (ident(n) && !is(n + 1, ":")) { ld_add(tk[n].s, kind, type, exp); if (exp && !type) ex_value(x, tk[n].s, kind); }
            }
            i = n;
            continue;
        }
        if (ident(n) && !is(n, "extends") && (!is(j, "type") || is(n + 1, "=") || is(n + 1, "<"))) {
            ld_add(tk[n].s, kind, type, exp);
            if (exp) { if (type) ex_str(&x->t, &x->nt, &x->ct, tk[n].s); else ex_value(x, tk[n].s, kind); }
            i = n;
        } else if (def) x->unnamed++;
    }
    for (int q = 0; q < ncl; q++) {
        int v = -1, t = -1;
        for (int k = 0; k < nld; k++) if (!strcmp(ld[k].name, cl[q].a)) { if (ld[k].type) t = k; else v = k; }
        if (v >= 0 && !cl[q].type) { ex_value(x, strcmp(cl[q].b, "default") ? cl[q].b : cl[q].a, ld[v].kind); ld[v].exported = 1; }
        else if (t >= 0 || (v >= 0 && cl[q].type)) ex_str(&x->t, &x->nt, &x->ct, cl[q].b);
        else {
            int k;
            for (k = 0; k < nimp; k++) if (!strcmp(imp[k], cl[q].a)) break;
            if (k < nimp) ex_str(&x->r, &x->nr, &x->cr, cl[q].b); else x->unnamed++;
        }
        free(cl[q].a); free(cl[q].b);
    }
    free(cl);
    for (int k = 0; k < nld; k++) if (!ld[k].type && !ld[k].exported) x->local_values++;
}

/* ================= the port: items ================= */
typedef struct { char *name, *norm; char kind; char pub, method; int file; } It_;
typedef struct {
    char *path;              /* relative to the port root */
    char crate[48];
    long lines, code_lines;  /* code_lines: up to the first `#[cfg(test)]` + `mod NAME {` at column 0 */
    unsigned long long hash;
    It_ *it; int ni, ci;
    char **use; int nu, cu;  /* normalised names brought in by `use` */
    int todo, unimpl, unreach, empty_fn;
    char words[160];
    char *header;
} Rs;
static Rs *rs; static int nrs, crs;

static void norm_of(const char *s, char *out, size_t cap) {
    size_t n = 0;
    for (; *s && n + 1 < cap; s++) if (*s != '_') out[n++] = (char)tolower((unsigned char)*s);
    out[n] = 0;
}

typedef struct { char *s; } Rt;
static Rt *rt; static int nrt, crt;
static void rt_push(const char *s, size_t n) {
    GROW(rt, nrt, crt);
    rt[nrt].s = malloc(n + 1); memcpy(rt[nrt].s, s, n); rt[nrt++].s[n] = 0;
}
static int idc(int c) { return isalnum((unsigned char)c) || c == '_' || (c & 0x80); }
static void rlex(const char *p) {
    for (int i = 0; i < nrt; i++) free(rt[i].s);
    nrt = 0;
    while (*p) {
        if (p[0] == '/' && p[1] == '/') { while (*p && *p != '\n') p++; continue; }
        if (p[0] == '/' && p[1] == '*') {
            int d = 1; p += 2;
            while (*p && d) { if (p[0] == '/' && p[1] == '*') { d++; p += 2; } else if (p[0] == '*' && p[1] == '/') { d--; p += 2; } else p++; }
            continue;
        }
        /* raw strings: r"..", r#".."#, br, cr */
        {
            const char *q = p;
            if (*q == 'b' || *q == 'c') q++;
            if (*q == 'r') {
                q++; int h = 0; while (*q == '#') { h++; q++; }
                if (*q == '"') {
                    q++;
                    for (; *q; q++) if (*q == '"') { int k = 0; while (k < h && q[1 + k] == '#') k++; if (k == h) break; }
                    p = *q ? q + 1 + h : q;
                    rt_push("\"", 1);
                    continue;
                }
                if (h == 1 && p[0] == 'r' && idc(*q)) { p = q; continue; } /* r#ident */
            }
        }
        if (*p == '"' || ((*p == 'b' || *p == 'c') && p[1] == '"')) {
            if (*p != '"') p++;
            for (p++; *p && *p != '"'; p++) if (*p == '\\' && p[1]) p++;
            if (*p) p++;
            rt_push("\"", 1);
            continue;
        }
        if (*p == '\'' || (*p == 'b' && p[1] == '\'')) {
            if (*p == 'b') p++;
            if (p[1] == '\\') { for (p += 3; *p && *p != '\''; p++); if (*p) p++; continue; }
            int n = 1; while ((p[1 + n] & 0xc0) == 0x80) n++;
            if (p[1] && p[1 + n] == '\'') { p += n + 2; continue; }
            for (p++; idc(*p); p++);           /* lifetime */
            continue;
        }
        if (idc(*p)) { const char *s = p; while (idc(*p)) p++; rt_push(s, (size_t)(p - s)); continue; }
        if (!isspace((unsigned char)*p)) rt_push(p, 1);
        p++;
    }
}
static const char *tok(int i) { return i >= 0 && i < nrt ? rt[i].s : ""; }
static int eq(int i, const char *s) { return !strcmp(tok(i), s); }
static int word(int i) { return i >= 0 && i < nrt && idc(rt[i].s[0]) && !isdigit((unsigned char)rt[i].s[0]); }

static void item_add(Rs *r, const char *name, char kind, int pub, int method) {
    char nb[256];
    norm_of(name, nb, sizeof nb);
    if (!*nb) return;
    GROW(r->it, r->ni, r->ci);
    It_ *x = &r->it[r->ni++];
    x->name = strdup(name); x->norm = strdup(nb); x->kind = kind; x->pub = (char)pub; x->method = (char)method; x->file = 0;
}

static void scan_items(Rs *r, const char *src) {
    rlex(src);
    static char st[1024];
    int depth = 0, par = 0, pub = 0, test = 0;
    char pend = 0;
    for (int i = 0; i < nrt; i++) {
        int in_test = 0, in_fn = 0, in_impl = 0;
        for (int k = 0; k < depth; k++) { if (st[k] == 'x') in_test = 1; if (st[k] == 'f') in_fn = 1; if (st[k] == 'i' || st[k] == 't') in_impl = 1; }
        const char *t = tok(i);
        if (!strcmp(t, "#") && (eq(i + 1, "[") || (eq(i + 1, "!") && eq(i + 2, "[")))) {
            int inner = eq(i + 1, "!"), j = i + 1 + inner, d = 0, has_test = 0, has_not = 0, has_cfg = 0;
            for (; j < nrt; j++) {
                if (eq(j, "[") || eq(j, "(")) d++;
                else if (eq(j, "]") || eq(j, ")")) { if (!--d) break; }
                else if (eq(j, "test")) has_test = 1;
                else if (eq(j, "not")) has_not = 1;
                else if (eq(j, "cfg")) has_cfg = 1;
            }
            if (has_test && !has_not && (has_cfg || j - i <= 4)) { if (inner) return; test = 1; }
            i = j;
            continue;
        }
        if (!strcmp(t, "(") || !strcmp(t, "[")) { par++; continue; }
        if (!strcmp(t, ")") || !strcmp(t, "]")) { par--; continue; }
        if (!strcmp(t, "{")) {
            char k = test ? 'x' : pend ? pend : 'o';
            if (par && !test) k = 'o';
            if (k == 'f' && eq(i + 1, "}") && !in_test) r->empty_fn++;
            if (depth < 1023) st[depth++] = k;
            if (!par) { pend = 0; test = 0; }
            pub = 0;
            continue;
        }
        if (!strcmp(t, "}")) { if (depth) depth--; pub = 0; continue; }
        if (!strcmp(t, ";")) { if (!par) { pend = 0; test = 0; pub = 0; } continue; }
        if (in_test || !word(i)) continue;
        if (eq(i + 1, "!") && !eq(i + 2, "=")) {
            if (!test) {
                if (!strcmp(t, "todo")) r->todo++;
                else if (!strcmp(t, "unimplemented")) r->unimpl++;
                else if (!strcmp(t, "unreachable")) r->unreach++;
                else if (!strcmp(t, "macro_rules") && word(i + 2) && !in_fn) item_add(r, tok(i + 2), 'M', 0, in_impl);
            }
            continue;
        }
        if (!strcmp(t, "pub")) {
            pub = 1;
            if (eq(i + 1, "(")) { int d = 0; for (i++; i < nrt; i++) { if (eq(i, "(")) d++; else if (eq(i, ")") && !--d) break; } }
            continue;
        }
        if (par) continue;
        if (!strcmp(t, "use") && !pend) {
            int j = i + 1;
            for (; j < nrt && !eq(j, ";"); j++)
                if (word(j) && (eq(j + 1, ",") || eq(j + 1, "}") || eq(j + 1, ";")) && !eq(j, "self") && !test) {
                    char nb[256]; norm_of(tok(j), nb, sizeof nb);
                    GROW(r->use, r->nu, r->cu); r->use[r->nu++] = strdup(nb);
                }
            i = j; pub = 0; test = 0;
            continue;
        }
        char kind = 0, open = 'o';
        int n = i + 1;
        if (!strcmp(t, "fn") && word(n)) { kind = 'F'; open = 'f'; }
        else if (!strcmp(t, "struct") && word(n)) kind = 'S';
        else if (!strcmp(t, "enum") && word(n)) kind = 'E';
        else if (!strcmp(t, "union") && word(n) && (eq(n + 1, "{") || eq(n + 1, "<"))) kind = 'S';
        else if (!strcmp(t, "trait") && word(n)) { kind = 'T'; open = 't'; }
        else if (!strcmp(t, "type") && word(n)) kind = 'A';
        else if (!strcmp(t, "mod") && word(n)) { kind = 'm'; open = 'm'; }
        else if (!strcmp(t, "const") && !eq(i - 1, "*") && !eq(n, "fn") && !eq(n, "unsafe") && !eq(n, "async") && !eq(n, "extern") && word(n) && eq(n + 1, ":")) kind = 'C';
        else if (!strcmp(t, "static") && word(n)) { if (eq(n, "mut")) n++; if (eq(n + 1, ":")) kind = 'C'; }
        else if (!strcmp(t, "impl") && !pend) { pend = test ? 'x' : 'i'; pub = 0; continue; }
        if (!kind) continue;
        if (!in_fn && !test) item_add(r, tok(n), kind, pub, in_impl);
        if (!pend) pend = test ? 'x' : open;
        pub = 0;
        i = n;
    }
}

static const char *ci_find(const char *h, const char *n, int cs) {
    size_t l = strlen(n);
    for (; *h; h++) if (cs ? !strncmp(h, n, l) : !strncasecmp(h, n, l)) return h;
    return NULL;
}
static void header_of(Rs *r, const char *src) {
    const char *p = src;
    int block = 0;
    size_t cap = strlen(src) + 1, n = 0;
    char *h = malloc(cap);
    while (*p) {
        const char *e = strchr(p, '\n'); if (!e) e = p + strlen(p);
        const char *q = p; while (q < e && isspace((unsigned char)*q)) q++;
        int take = 0;
        if (block) { take = 1; }
        else if (q == e) take = 0;
        else if (!strncmp(q, "#![", 3)) take = 0;
        else if (!strncmp(q, "///", 3) && q[3] != '/') break;
        else if (!strncmp(q, "//", 2)) take = 1;
        else if (!strncmp(q, "/*", 2)) { take = 1; block = 1; }
        else break;
        if (take) {
            memcpy(h + n, p, (size_t)(e - p)); n += (size_t)(e - p); h[n++] = '\n';
            if (block) for (const char *c = q; c + 1 < e; c++) if (c[0] == '*' && c[1] == '/') block = 0;
        }
        p = *e ? e + 1 : e;
    }
    h[n] = 0;
    r->header = h;
    /* words are looked for in the text with comment marks and line ends folded to one space */
    char *fl = malloc(n + 2); size_t m = 0;
    for (const char *c = h; *c; ) {
        if (*c == '\n') {
            c++;
            while (*c == ' ' || *c == '\t') c++;
            while (*c == '/' || *c == '!' || *c == '*') c++;
            while (*c == ' ' || *c == '\t') c++;
            if (m && fl[m - 1] != ' ') fl[m++] = ' ';
            continue;
        }
        fl[m++] = *c++;
    }
    fl[m] = 0;
    *r->words = 0;
    for (int w = 0; w < NWORDS; w++) {
        const char *at = fl;
        int hit = 0;
        while (!hit && (at = ci_find(at, WORDS[w].w, WORDS[w].cs))) {
            size_t l = strlen(WORDS[w].w);
            int before = at == fl || !isalnum((unsigned char)at[-1]);
            int after = !isalnum((unsigned char)at[l]) || !strcmp(WORDS[w].w, "not this run") || !strcmp(WORDS[w].w, "partial");
            hit = before && after && !(!strcmp(WORDS[w].w, "skeleton") && !strncmp(at + l, ".sh", 3));
            at++;
        }
        if (hit) { if (*r->words) strcat(r->words, ","); strcat(r->words, WORDS[w].w); }
    }
    free(fl);
}

static char *port_slurp(const char *rel, long *len) {
    char full[PATHN];
    snprintf(full, sizeof full, "%s/%s", port_root, rel);
    FILE *f = fopen(full, "rb");
    if (!f) return NULL;
    fseek(f, 0, SEEK_END); long n = ftell(f); fseek(f, 0, SEEK_SET);
    char *s = malloc((size_t)n + 1);
    if (fread(s, 1, (size_t)n, f) != (size_t)n) { perror(rel); exit(2); }
    s[n] = 0; fclose(f);
    if (len) *len = n;
    return s;
}
static void walk_port(const char *rel) {
    char full[PATHN];
    snprintf(full, sizeof full, "%s/%s", port_root, rel);
    DIR *d = opendir(full);
    if (!d) return;
    struct dirent *e;
    while ((e = readdir(d))) {
        if (e->d_name[0] == '.' || !strcmp(e->d_name, "target")) continue;
        char sub[PATHN], sf_[PATHN];
        snprintf(sub, sizeof sub, "%s/%s", rel, e->d_name);
        snprintf(sf_, sizeof sf_, "%s/%s", port_root, sub);
        struct stat st;
        if (stat(sf_, &st)) continue;
        if (S_ISDIR(st.st_mode)) walk_port(sub);
        else if (ends(e->d_name, ".rs")) {
            GROW(rs, nrs, crs);
            memset(&rs[nrs], 0, sizeof *rs);
            rs[nrs++].path = strdup(sub);
        }
    }
    closedir(d);
}
static int cmprs(const void *a, const void *b) { return strcmp(((const Rs *)a)->path, ((const Rs *)b)->path); }
static int find_rs(const char *p) {
    int lo = 0, hi = nrs - 1;
    while (lo <= hi) { int m = (lo + hi) / 2, c = strcmp(p, rs[m].path); if (!c) return m; if (c < 0) hi = m - 1; else lo = m + 1; }
    return -1;
}
static void load_port(void) {
    walk_port("crates");
    qsort(rs, (size_t)nrs, sizeof *rs, cmprs);
    for (int i = 0; i < nrs; i++) {
        Rs *r = &rs[i];
        const char *c = r->path + 7, *s = strchr(c, '/');
        snprintf(r->crate, sizeof r->crate, "%.*s", s ? (int)(s - c) : 0, c);
        long n = 0; char *src = port_slurp(r->path, &n);
        if (!src) { fprintf(stderr, "cannot read %s\n", r->path); exit(2); }
        r->hash = 1469598103934665603ULL;
        int tests = 0;
        for (long k = 0; k < n; k++) {
            if ((!k || src[k - 1] == '\n') && !strncmp(src + k, "#[cfg(test)]\nmod ", 17)) {
                const char *m = src + k + 13, *e = strchr(m, '\n'), *b = strchr(m, '{');
                if (b && (!e || b < e)) tests = 1;      /* a test module with its body here */
            }
            if (src[k] == '\n') { r->lines++; if (!tests) r->code_lines++; }
            r->hash = (r->hash ^ (unsigned char)src[k]) * 1099511628211ULL;
        }
        header_of(r, src);
        if (s && !strncmp(s, "/src/", 5)) scan_items(r, src);
        free(src);
    }
}

/* index of free items by normalised name */
static It_ *ix; static int nix, cix;
static int cmpix(const void *a, const void *b) {
    const It_ *x = a, *y = b;
    int c = strcmp(x->norm, y->norm);
    return c ? c : x->file - y->file;
}
static void build_index(void) {
    for (int i = 0; i < nrs; i++) for (int k = 0; k < rs[i].ni; k++) if (!rs[i].it[k].method) {
        GROW(ix, nix, cix); ix[nix] = rs[i].it[k]; ix[nix++].file = i;
    }
    if (nix) qsort(ix, (size_t)nix, sizeof *ix, cmpix);
}
static int fits(int vkind, char ik) {
    if (vkind == 'c' || vkind == 'e') return ik == 'S' || ik == 'E' || ik == 'T' || ik == 'A';
    if (vkind == 'n') return ik == 'm' || ik == 'F' || ik == 'C' || ik == 'M';
    return ik == 'F' || ik == 'C' || ik == 'M';
}
/* first free item in another file; crate NULL: any crate */
static int elsewhere(const char *norm, int vkind, int self, const char *crate) {
    int lo = 0, hi = nix;
    while (lo < hi) { int m = (lo + hi) / 2; if (strcmp(ix[m].norm, norm) < 0) lo = m + 1; else hi = m; }
    for (; lo < nix && !strcmp(ix[lo].norm, norm); lo++)
        if (ix[lo].file != self && fits(vkind, ix[lo].kind) && (!crate || !strcmp(rs[ix[lo].file].crate, crate))) return ix[lo].file;
    return -1;
}

/* ================= rows ================= */
enum { L_PUB, L_PRIV, L_METHOD, L_TYPE, L_MOVED, L_NONE };
typedef struct { int where, file, other; } Hit;   /* other: an item of that name in another crate (information) */
typedef struct {
    int row, f, r;
    Ex x;
    Hit *h;
    int n[6], nowhere_schema, other_crate, banned, other_kind;   /* other_kind: missing, but the file has that name as another kind of item */
    int whole, moved, gaps, thin, open, types;
    char classes[96];
} A;
static A *au; static int nau, cau;

static void judge(A *a) {
    Rs *r = &rs[a->r];
    a->h = calloc((size_t)a->x.nv + 1, sizeof *a->h);
    for (int i = 0; i < a->x.nv; i++) {
        const char *name = a->x.v[i].name; int kind = a->x.v[i].kind;
        char nb[256]; norm_of(name, nb, sizeof nb);
        int where = L_NONE, file = -1;
        for (int k = 0; k < r->ni; k++) {
            It_ *it = &r->it[k];
            if (strcmp(it->norm, nb) || !fits(kind, it->kind)) continue;
            int w = it->method ? L_METHOD : it->pub ? L_PUB : L_PRIV;
            if (w < where) where = w;
        }
        /* `const X = {..} as const` with `type X` beside it is the original's enum: the Rust type X serves */
        int idiom = 0;
        if (kind == 'k') for (int k = 0; k < a->x.nt; k++) if (!strcmp(a->x.t[k], name)) idiom = 1;
        if (where == L_NONE && idiom) {
            for (int k = 0; k < r->ni; k++) if (!strcmp(r->it[k].norm, nb) && fits('e', r->it[k].kind)) where = L_TYPE;
        }
        if (where == L_NONE) {
            file = elsewhere(nb, kind, a->r, r->crate);
            if (file < 0 && idiom) file = elsewhere(nb, 'e', a->r, r->crate);
            if (file >= 0) where = L_MOVED;
            else {
                int used = 0;
                for (int k = 0; k < r->nu; k++) if (!strcmp(r->use[k], nb)) used = 1;
                int o = elsewhere(nb, kind, a->r, NULL);
                if (o >= 0 && used) { where = L_MOVED; file = o; }
                else if (o >= 0) { a->h[i].other = 1; a->other_crate++; }
            }
        }
        a->h[i].where = where; a->h[i].file = file;
        a->n[where]++;
        if (where == L_NONE && ends(name, "Schema")) a->nowhere_schema++;
        if (where == L_NONE) { int k = 0; while (k < r->ni && strcmp(r->it[k].norm, nb)) k++; if (k < r->ni) a->other_kind++; }
    }
    long ol = files[a->f].lines;
    a->types = !a->x.nv;
    a->gaps = a->n[L_NONE] > 0;
    a->moved = !a->gaps && a->n[L_MOVED] > 0;
    a->whole = a->x.nv && !a->gaps && !a->moved;
    a->thin = a->x.nv && !a->gaps && ol && (double)r->code_lines / (double)ol < THIN_SHARE;
    a->banned = path_banned(files[a->f].path);
    a->open = *r->words != 0;
    *a->classes = 0;
    const struct { int on; const char *n; } C[] = { { a->whole, "BY-NAMES-WHOLE" }, { a->moved, "MOVED" }, { a->gaps, "GAPS" },
        { a->types, "TYPES-ONLY" }, { a->thin, "THIN" }, { a->open, "HEADER-OPEN" } };
    for (int i = 0; i < 6; i++) if (C[i].on) { if (*a->classes) strcat(a->classes, "+"); strcat(a->classes, C[i].n); }
}

static const char *WN[] = { "pub", "private", "method", "as-type" };
static void tsv_head(FILE *o) {
    fprintf(o, "id\tcrate\tts_path\trust_path\tts_lines\trs_lines\trs_code_lines\tratio\tpath_banned\tvalues\ttypes\treexports\tunnamed_default\tfound_pub\tfound_private\tfound_method\tfound_as_type\tmoved\tnowhere\tnowhere_schema\tnowhere_but_other_kind_in_file\tnowhere_but_in_other_crate\tlocal_values\ttodo\tunimplemented\tunreachable\tempty_fn\theader_words\tclasses\tfound_names\tmoved_names\tnowhere_names\ttype_names\treexport_names\trs_hash\n");
}
static void tsv_row(FILE *o, A *a) {
    Rs *r = &rs[a->r]; long ol = files[a->f].lines;
    fprintf(o, "%s\t%s\t%s\t%s\t%ld\t%ld\t%ld\t%.2f\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%d\t%s\t%s\t",
            rows[a->row].f[0], rows[a->row].f[3], files[a->f].path, r->path, ol, r->lines, r->code_lines, ol ? (double)r->code_lines / (double)ol : 0.0,
            a->banned, a->x.nv, a->x.nt, a->x.nr, a->x.unnamed, a->n[L_PUB], a->n[L_PRIV], a->n[L_METHOD], a->n[L_TYPE], a->n[L_MOVED], a->n[L_NONE],
            a->nowhere_schema, a->other_kind, a->other_crate, a->x.local_values, r->todo, r->unimpl, r->unreach, r->empty_fn, r->words, a->classes);
    int n = 0;
    for (int i = 0; i < a->x.nv; i++) if (a->h[i].where <= L_TYPE) fprintf(o, "%s%s=%s", n++ ? " " : "", a->x.v[i].name, WN[a->h[i].where]);
    fputc('\t', o); n = 0;
    for (int i = 0; i < a->x.nv; i++) if (a->h[i].where == L_MOVED) fprintf(o, "%s%s@%s", n++ ? " " : "", a->x.v[i].name, rs[a->h[i].file].path);
    fputc('\t', o); n = 0;
    for (int i = 0; i < a->x.nv; i++) if (a->h[i].where == L_NONE) fprintf(o, "%s%s", n++ ? " " : "", a->x.v[i].name);
    fputc('\t', o);
    for (int i = 0; i < a->x.nt; i++) fprintf(o, "%s%s", i ? " " : "", a->x.t[i]);
    fputc('\t', o);
    for (int i = 0; i < a->x.nr; i++) fprintf(o, "%s%s", i ? "; " : "", a->x.r[i]);
    fprintf(o, "\t%016llx\n", r->hash);
}

/* ---- verdicts of the check: class, ts_path, name, verdict, rust name or place, reason ---- */
typedef struct { char *f[6]; } Vd;
static Vd *vd; static int nvd, cvd;
static void load_vd(const char *path) {
    FILE *f = fopen(path, "r");
    if (!f) return;
    static char line[4096];
    int first = 1;
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\n")] = 0;
        if (first) { first = 0; continue; }
        if (!*line) continue;
        GROW(vd, nvd, cvd);
        char *s = strdup(line);
        for (int i = 0; i < 6; i++) { vd[nvd].f[i] = s ? s : ""; if (s) { char *t = strchr(s, '\t'); if (t) *t++ = 0; s = t; } }
        nvd++;
    }
    fclose(f);
}
static int cmpau_path(const void *a, const void *b) { return strcmp(files[((const A *)a)->f].path, files[((const A *)b)->f].path); }
static int cmp_nowhere(const void *a, const void *b) {
    const A *x = &au[*(const int *)a], *y = &au[*(const int *)b];
    if (x->n[L_NONE] != y->n[L_NONE]) return y->n[L_NONE] - x->n[L_NONE];
    return strcmp(files[x->f].path, files[y->f].path);
}
static int cmp_tsl(const void *a, const void *b) {
    const A *x = &au[*(const int *)a], *y = &au[*(const int *)b];
    if (files[x->f].lines != files[y->f].lines) return files[y->f].lines > files[x->f].lines ? 1 : -1;
    return strcmp(files[x->f].path, files[y->f].path);
}

static const char *CN[6] = { "BY-NAMES-WHOLE", "MOVED", "GAPS", "TYPES-ONLY", "THIN", "HEADER-OPEN" };
static int in_class(const A *a, int c) {
    const int on[6] = { a->whole, a->moved, a->gaps, a->types, a->thin, a->open };
    return on[c];
}

/* the sample of the check: every Nth row of the class by path, N = count / want, from the first */
static int sample(int cls, int want, int *out) {
    int cnt = 0;
    for (int i = 0; i < nau; i++) if (in_class(&au[i], cls)) cnt++;
    int step = cnt / want; if (step < 1) step = 1;
    int k = 0, n = 0;
    for (int i = 0; i < nau && n < want; i++) if (in_class(&au[i], cls)) { if (k % step == 0) out[n++] = i; k++; }
    return n;
}
/* the name to look for: GAPS the first missing in source order; WHOLE the first function found, else the first */
static const char *sample_name(const A *a, int cls) {
    if (cls == 2) { for (int i = 0; i < a->x.nv; i++) if (a->h[i].where == L_NONE) return a->x.v[i].name; }
    else { for (int i = 0; i < a->x.nv; i++) if (a->x.v[i].kind == 'f') return a->x.v[i].name; }
    return a->x.nv ? a->x.v[0].name : "";
}

static void write_md(FILE *o, const char *commit) {
    long tl_ = 0, rl = 0;
    for (int i = 0; i < nau; i++) { tl_ += files[au[i].f].lines; rl += rs[au[i].r].lines; }
    fprintf(o, "# Audit of the files that count as ported, BY NAMES\n\n");
    fprintf(o, "Written by lanes/t24/tools/audit.c; state of the working tree taken once at commit %s. The rules stand in the head of the tool. **A name found proves no body; a name missing may be a rename.**\n\n", commit);
    fprintf(o, "## The check by reading (how far the table may be trusted)\n\n");
    int g[20], w[10], ng = sample(2, 20, g), nw = sample(0, 10, w);
    const char *V[] = { "NOT-PORTED", "RENAMED", "FOLDED", "NOT-NEEDED", "BODY", "STUB" };
    int cnt[6] = { 0 }, done_g = 0, done_w = 0, outside = 0;
    for (int k = 0; k < nvd; k++) {
        int cls = !strcmp(vd[k].f[0], "GAPS") ? 2 : 0;
        int *s = cls == 2 ? g : w, ns = cls == 2 ? ng : nw, hit = 0;
        for (int q = 0; q < ns; q++) if (!strcmp(files[au[s[q]].f].path, vd[k].f[1]) && !strcmp(sample_name(&au[s[q]], cls), vd[k].f[2])) hit = 1;
        if (!hit) outside++;
        for (int v = 0; v < 6; v++) if (!strcmp(vd[k].f[3], V[v])) cnt[v]++;
        if (cls == 2) done_g++; else done_w++;
    }
    if (!nvd) fprintf(o, "NOT MADE YET: lanes/t24/tools/audit-verdicts.tsv is empty. Sample: lanes/t24/work/check-sample.tsv.\n\n");
    else {
        fprintf(o, "Verdicts from lanes/t24/tools/audit-verdicts.tsv; sample rule: every Nth row of the class by path (N = rows / sample size).\n\n");
        fprintf(o, "- GAPS, %d names looked up: NOT PORTED %d, RENAMED %d, FOLDED %d, NOT NEEDED %d. A missing name of this table was truly not ported in %d of %d.\n", done_g, cnt[0], cnt[1], cnt[2], cnt[3], cnt[0], done_g);
        fprintf(o, "- BY-NAMES-WHOLE, %d items looked at: BODY %d, STUB %d.\n", done_w, cnt[4], cnt[5]);
        fprintf(o, "- So a GAPS row is a CANDIDATE, not a finding: read it before ordering work. NOT NEEDED includes what the owner banned. Only the first missing name of each sampled file was looked up, and one item of each whole file: the other names and bodies of those files are not checked.\n");
        {
            long ok = 0; for (int i = 0; i < nau; i++) ok += au[i].other_kind;
            fprintf(o, "- Known false alarm of the rule, counted by the tool: %ld of the missing names stand in their own Rust file as an item of ANOTHER kind (a module for an object of constants, a struct for a component or a hook).\n", ok);
        }
        fprintf(o, "- Verdicts whose row or name is no longer in the sample of this state: %d.\n\n", outside);
        fprintf(o, "| class | original | name | verdict | Rust name or place | reading |\n|---|---|---|---|---|---|\n");
        for (int k = 0; k < nvd; k++) fprintf(o, "| %s | %s | %s | %s | %s | %s |\n", vd[k].f[0], vd[k].f[1], vd[k].f[2], vd[k].f[3], vd[k].f[4], vd[k].f[5]);
        fprintf(o, "\n");
    }
    fprintf(o, "## Sums\n\nRows: %d files, %ld lines of the original, %ld lines of Rust. A file can carry several classes (BY-NAMES-WHOLE, MOVED, GAPS, TYPES-ONLY exclude each other).\n\n", nau, tl_, rl);
    static const char *cr[32]; int ncr = 0;
    for (int i = 0; i < nau; i++) { int k; for (k = 0; k < ncr; k++) if (!strcmp(cr[k], rows[au[i].row].f[3])) break; if (k == ncr && ncr < 32) cr[ncr++] = rows[au[i].row].f[3]; }
    for (int a = 0; a < ncr; a++) for (int b = a + 1; b < ncr; b++) if (strcmp(cr[a], cr[b]) > 0) { const char *t = cr[a]; cr[a] = cr[b]; cr[b] = t; }
    fprintf(o, "Files / lines of the original.\n\n| crate | all |");
    for (int c = 0; c < 6; c++) fprintf(o, " %s |", CN[c]);
    fprintf(o, "\n|---|---|---|---|---|---|---|---|\n");
    for (int k = 0; k <= ncr; k++) {
        fprintf(o, "| %s |", k < ncr ? cr[k] : "ALL");
        for (int c = -1; c < 6; c++) {
            int n = 0; long l = 0;
            for (int i = 0; i < nau; i++) if ((k == ncr || !strcmp(cr[k], rows[au[i].row].f[3])) && (c < 0 || in_class(&au[i], c))) { n++; l += files[au[i].f].lines; }
            fprintf(o, " %d / %ld |", n, l);
        }
        fprintf(o, "\n");
    }
    long v = 0, t = 0, re = 0, un = 0, nn[6] = { 0 },sch = 0, oc = 0, todo = 0, unimpl = 0, unreach = 0, empty = 0, tl2 = 0;
    for (int i = 0; i < nau; i++) {
        A *a = &au[i]; v += a->x.nv; t += a->x.nt; re += a->x.nr; un += a->x.unnamed; sch += a->nowhere_schema; oc += a->other_crate;
        for (int k = 0; k < 6; k++) nn[k] += a->n[k];
        todo += rs[a->r].todo; unimpl += rs[a->r].unimpl; unreach += rs[a->r].unreach; empty += rs[a->r].empty_fn;
        if (a->types && a->x.local_values) tl2++;
    }
    fprintf(o, "\nExports of the original in these files: %ld value names, %ld type names, %ld re-exports, %ld unnamed defaults.\n", v, t, re, un);
    fprintf(o, "Value names: %ld found pub in the file, %ld private, %ld as a method, %ld as a Rust type (the original's `const X` beside `type X`), %ld only elsewhere, %ld nowhere (of these %ld end in `Schema`, and %ld have an item of that name in another crate the file does not `use`).\n", nn[0], nn[1], nn[2], nn[3], nn[4], nn[5], sch, oc);
    {
        int bf = 0, bg = 0; long bn = 0;
        for (int i = 0; i < nau; i++) if (au[i].banned) { bf++; if (au[i].gaps) { bg++; bn += au[i].n[L_NONE]; } }
        fprintf(o, "Rows whose original path matches the banned rule of census.c (`path_banned`): %d, of them GAPS %d with %ld of the missing names. A match says the path is of an account or provider subject, not that the file is banned.\n", bf, bg, bn);
    }
    fprintf(o, "Macro words outside tests in the Rust files of the rows: todo! %ld, unimplemented! %ld, unreachable! %ld; empty fn bodies %ld.\n", todo, unimpl, unreach, empty);
    fprintf(o, "TYPES-ONLY files whose original has unexported top-level values (the audit does not see into these): %ld.\n\n", tl2);
    fprintf(o, "Ratio Rust code lines / original lines, files with value exports. Rust code lines: newlines up to the first test module written in the file (`#[cfg(test)]` and `mod NAME {` at column 0); comments count on both sides. THIN_SHARE = %.2f: see the two bins beside it in the table.\n\n| ratio below | files |\n|---|---|\n", THIN_SHARE);
    const double B[] = { 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.25, 1.5, 2.0, 1e9 };
    double lo = 0;
    for (int b = 0; b < 14; b++) {
        int n = 0;
        for (int i = 0; i < nau; i++) if (au[i].x.nv && files[au[i].f].lines) { double q = (double)rs[au[i].r].code_lines / (double)files[au[i].f].lines; if (q >= lo && q < B[b]) n++; }
        if (b < 13) fprintf(o, "| %.2f | %d |\n", B[b], n); else fprintf(o, "| above | %d |\n", n);
        lo = B[b];
    }
    int *s = malloc(((size_t)nau + 1) * sizeof *s), n = 0;
    for (int i = 0; i < nau; i++) if (au[i].gaps) s[n++] = i;
    qsort(s, (size_t)n, sizeof *s, cmp_nowhere);
    fprintf(o, "\n## The forty files with the most value exports found nowhere (of %d GAPS files)\n\n", n);
    for (int k = 0; k < 40 && k < n; k++) {
        A *a = &au[s[k]];
        fprintf(o, "%d. %s: %d of %d (Rust %ld of %ld lines): ", k + 1, files[a->f].path, a->n[L_NONE], a->x.nv, rs[a->r].lines, files[a->f].lines);
        int m = 0;
        for (int i = 0; i < a->x.nv; i++) if (a->h[i].where == L_NONE) { if (m < 25) fprintf(o, "%s%s", m ? ", " : "", a->x.v[i].name); m++; }
        if (m > 25) fprintf(o, ", and %d more (in the tsv)", m - 25);
        fprintf(o, "\n");
    }
    n = 0;
    for (int i = 0; i < nau; i++) if (au[i].thin) s[n++] = i;
    qsort(s, (size_t)n, sizeof *s, cmp_tsl);
    fprintf(o, "\n## THIN: %d files, by lines of the original\n\n| original | lines | Rust code lines | values | moved |\n|---|---|---|---|---|\n", n);
    for (int k = 0; k < n; k++) { A *a = &au[s[k]]; fprintf(o, "| %s | %ld | %ld | %d | %d |\n", files[a->f].path, files[a->f].lines, rs[a->r].code_lines, a->x.nv, a->n[L_MOVED]); }
    n = 0;
    for (int i = 0; i < nau; i++) if (rs[au[i].r].lines <= 10) s[n++] = i;
    qsort(s, (size_t)n, sizeof *s, cmp_tsl);
    fprintf(o, "\n## Rows whose Rust file has 2 to 10 lines: %d (they count as ported)\n\n| original | lines | Rust lines | classes | banned path |\n|---|---|---|---|---|\n", n);
    for (int k = 0; k < n; k++) { A *a = &au[s[k]]; fprintf(o, "| %s | %ld | %ld | %s | %d |\n", files[a->f].path, files[a->f].lines, rs[a->r].lines, a->classes, a->banned); }
    fprintf(o, "\n## HEADER-OPEN, by crate\n\nThe words say that the header holds them, not that something is open: `missing` and `later` also describe behaviour.\n\n| word | files |\n|---|---|\n");
    for (int w_ = 0; w_ < NWORDS; w_++) {
        int m = 0;
        for (int i = 0; i < nau; i++) if (au[i].open) { char b[200], k_[48]; snprintf(b, sizeof b, ",%s,", rs[au[i].r].words); snprintf(k_, sizeof k_, ",%s,", WORDS[w_].w); if (strstr(b, k_)) m++; }
        fprintf(o, "| %s | %d |\n", WORDS[w_].w, m);
    }
    for (int k = 0; k < ncr; k++) {
        int m = 0;
        for (int i = 0; i < nau; i++) if (au[i].open && !strcmp(cr[k], rows[au[i].row].f[3])) m++;
        if (!m) continue;
        fprintf(o, "\n### %s (%d)\n\n", cr[k], m);
        for (int i = 0; i < nau; i++) if (au[i].open && !strcmp(cr[k], rows[au[i].row].f[3])) fprintf(o, "- %s: %s\n", rs[au[i].r].path, rs[au[i].r].words);
    }
    free(s);
}

#ifndef NO_AUDIT_MAIN /* gaps.c (run 8) includes this file and brings its own main */
int main(int argc, char **argv) {
    if (argc != 8) { fprintf(stderr, "usage: ROOT LEDGER PORT OUT COMMIT VERDICTS MODE\n"); return 2; }
    root = argv[1]; port_root = argv[3];
    const char *out = argv[4], *commit = argv[5], *mode = argv[7];
    char work[PATHN], name[128];
    ensure_dir(out);
    snprintf(work, sizeof work, "%s/work", out); ensure_dir(work);
    load_port();
    if (!strcmp(mode, "headers")) {
        int *p = malloc((size_t)nrs * sizeof *p), n = 0;
        for (int i = 0; i < nrs; i++) if (strstr(rs[i].path, "/src/") && rs[i].lines > 1) p[n++] = i;
        FILE *o = out_open(work, "header-sample.txt");
        int step = n / 30;
        for (int k = 0; k < 30; k++) {
            Rs *r = &rs[p[k * step]];
            fprintf(o, "=== %d %s\n", k + 1, r->path);
            const char *h = r->header;
            for (int l = 0; l < 12 && *h; l++) { const char *e = strchr(h, '\n'); if (!e) break; fprintf(o, "%.*s\n", (int)(e - h > 160 ? 160 : e - h), h); h = e + 1; }
        }
        fclose(o);
        printf("files with more than one line under src: %d, step %d\n", n, step);
        return 0;
    }
    excluded_f = out_open(work, "excluded-dirs-audit.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n; char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_ledger(argv[2]);
    load_vd(argv[6]);
    banned_init();
    build_index();
    int all = !strcmp(mode, "all"), skel = 0, lost = 0;
    for (int i = 0; i < nrows; i++) {
        if (strcmp(rows[i].f[1], "PORT")) continue;
        int r = find_rs(rows[i].f[12]);
        if (r < 0 || rs[r].lines <= 1) { skel++; continue; }
        if (rows[i].file < 0) { lost++; fprintf(stderr, "no file of the original: %s\n", rows[i].f[11]); continue; }
        if (!all && strcmp(rows[i].f[3], mode)) continue;
        GROW(au, nau, cau);
        A *a = &au[nau++];
        memset(a, 0, sizeof *a);
        a->row = i; a->f = rows[i].file; a->r = r;
        exports_of_file(a->f, &a->x);
        judge(a);
    }
    qsort(au, (size_t)nau, sizeof *au, cmpau_path);
    if (all) snprintf(name, sizeof name, "PORT-AUDIT.tsv"); else snprintf(name, sizeof name, "audit-%s.tsv", mode);
    FILE *t = out_open(all ? out : work, name);
    tsv_head(t);
    for (int i = 0; i < nau; i++) tsv_row(t, &au[i]);
    fclose(t);
    int c[6] = { 0 };
    for (int i = 0; i < nau; i++) for (int k = 0; k < 6; k++) c[k] += in_class(&au[i], k);
    printf("rows %d; PORT rows with at most one Rust line %d; without original %d\n", nau, skel, lost);
    for (int k = 0; k < 6; k++) printf("%s %d\n", CN[k], c[k]);
    if (!all) return 0;
    FILE *md = out_open(out, "PORT-AUDIT.md");
    write_md(md, commit);
    fclose(md);
    int g[20], w[10], ng = sample(2, 20, g), nw = sample(0, 10, w);
    FILE *cs = out_open(work, "check-sample.tsv");
    fprintf(cs, "class\tts_path\tname\trust_path\trs_lines\n");
    for (int k = 0; k < ng; k++) fprintf(cs, "GAPS\t%s\t%s\t%s\t%ld\n", files[au[g[k]].f].path, sample_name(&au[g[k]], 2), rs[au[g[k]].r].path, rs[au[g[k]].r].lines);
    for (int k = 0; k < nw; k++) fprintf(cs, "WHOLE\t%s\t%s\t%s\t%ld\n", files[au[w[k]].f].path, sample_name(&au[w[k]], 0), rs[au[w[k]].r].path, rs[au[w[k]].r].lines);
    fclose(cs);
    FILE *st = out_open(out, "ledger-status-proposal.tsv");
    fprintf(st, "id\tts_path\tstatus\n");
    int *of = malloc((size_t)nrows * sizeof *of);
    for (int i = 0; i < nrows; i++) of[i] = -1;
    for (int i = 0; i < nau; i++) of[au[i].row] = i;
    int ns[4] = { 0 };
    for (int i = 0; i < nrows; i++) {
        fprintf(st, "%s\t%s\t", rows[i].f[0], rows[i].f[11]);
        if (of[i] >= 0) { fprintf(st, "ported:%s\n", au[of[i]].classes); ns[0]++; }
        else if (!strcmp(rows[i].f[1], "PORT")) {
            int r = find_rs(rows[i].f[12]);
            if (r >= 0 && rs[r].lines > 1) { fprintf(st, "ported:NOT-AUDITED\n"); ns[0]++; } else { fprintf(st, "skeleton\n"); ns[1]++; }
        } else {
            long n = 0; char *s = *rows[i].f[12] ? port_slurp(rows[i].f[12], &n) : NULL;
            fprintf(st, "js:%s\n", s ? "rust-file-exists" : "no-rust-file");
            ns[s ? 2 : 3]++; free(s);
        }
    }
    fclose(st);
    printf("status: ported %d, skeleton %d, js with rust file %d, js without %d, sum %d of %d rows\n", ns[0], ns[1], ns[2], ns[3], ns[0] + ns[1] + ns[2] + ns[3], nrows);
    return 0;
}
#endif
