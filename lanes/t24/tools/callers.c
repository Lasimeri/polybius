/* callers: every use of a given identifier in the src directories of the
 * original's packages, with the named function that holds it and the try
 * blocks between the use and that function.
 *
 * usage: callers ORIGINAL_ROOT OUT.tsv NAME...
 * columns: name, path, line, holder, holder_line, kind, try_line,
 *          catch_line, dotcatch, inner (anonymous function between), inner_line
 * kind: call, ref (not followed by a call), def (declaration of NAME).
 * "-" means none.  Read only on the original.
 */
#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

typedef struct { const char *p; int len; int line; char kind; int match; } Tok;
/* kind: i identifier, p punctuation, s string/template/regex, n number */

static Tok *T;
static int NT, CT;

static void push(const char *p, int len, int line, char kind) {
    if (NT == CT) {
        CT = CT ? CT * 2 : 4096;
        T = realloc(T, (size_t)CT * sizeof *T);
        if (!T) exit(2);
    }
    T[NT].p = p; T[NT].len = len; T[NT].line = line; T[NT].kind = kind;
    T[NT].match = -1; NT++;
}

static int is(int i, const char *s) {
    if (i < 0 || i >= NT || T[i].kind == 's') return 0;
    return (int)strlen(s) == T[i].len && !memcmp(T[i].p, s, (size_t)T[i].len);
}

static int idch(int c) {
    return c == '_' || c == '$' || (c >= 'a' && c <= 'z') ||
           (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c >= 128;
}

static int regex_may_start(void) {
    if (!NT) return 1;
    Tok *t = &T[NT - 1];
    if (t->kind == 'n' || t->kind == 's') return 0;
    if (t->kind == 'i')
        return is(NT - 1, "return") || is(NT - 1, "typeof") || is(NT - 1, "case");
    return !(t->p[0] == ')' || t->p[0] == ']' || t->p[0] == '}' || t->p[0] == '<');
}

static void lex(const char *s) {
    int line = 1, depth = 0, tdepth[256], nt = 0;
    const char *p = s;
    NT = 0;
    while (*p) {
        int c = (unsigned char)*p;
        if (c == '\n') { line++; p++; continue; }
        if (c == ' ' || c == '\t' || c == '\r') { p++; continue; }
        if (c == '/' && p[1] == '/') { while (*p && *p != '\n') p++; continue; }
        if (c == '/' && p[1] == '*') {
            p += 2;
            while (*p && !(*p == '*' && p[1] == '/')) { if (*p == '\n') line++; p++; }
            if (*p) p += 2;
            continue;
        }
        if (c == '"' || c == '\'') {
            const char *q = p + 1;
            while (*q && *q != c && *q != '\n') { if (*q == '\\' && q[1]) q++; q++; }
            if (*q == c) { push(p, (int)(q - p + 1), line, 's'); p = q + 1; continue; }
            push(p, 1, line, 'p'); p++; continue; /* apostrophe in JSX text */
        }
        if (c == '`' || (c == '}' && nt && tdepth[nt - 1] == depth)) {
            const char *q = p + 1;
            int opened = 0, l0 = line;
            if (c == '}') nt--;
            while (*q && *q != '`') {
                if (*q == '\\' && q[1]) q++;
                else if (*q == '$' && q[1] == '{') { opened = 1; q += 2; break; }
                if (*q == '\n') line++;
                q++;
            }
            if (opened) { if (nt < 256) tdepth[nt++] = depth; }
            else if (*q) q++;
            push(p, 1, l0, 's');
            p = q; continue;
        }
        if (c == '/' && regex_may_start()) {
            const char *q = p + 1;
            int cls = 0;
            while (*q && *q != '\n' && (cls || *q != '/')) {
                if (*q == '\\' && q[1]) q++;
                else if (*q == '[') cls = 1;
                else if (*q == ']') cls = 0;
                q++;
            }
            if (*q == '/') { push(p, (int)(q - p + 1), line, 's'); p = q + 1; continue; }
        }
        if (idch(c)) {
            const char *q = p;
            while (idch((unsigned char)*q)) q++;
            push(p, (int)(q - p), line, (c >= '0' && c <= '9') ? 'n' : 'i');
            p = q; continue;
        }
        if (c == '=' && p[1] == '>') { push(p, 2, line, 'p'); p += 2; continue; }
        if (c == '{') depth++;
        if (c == '}') depth--;
        push(p, 1, line, 'p'); p++;
    }
}

static void match_brackets(void) {
    static int st[8192];
    int n = 0;
    for (int i = 0; i < NT; i++) {
        if (T[i].kind != 'p' || T[i].len != 1) continue;
        char c = T[i].p[0];
        if (c == '(' || c == '{' || c == '[') { if (n < 8192) st[n++] = i; }
        else if (c == ')' || c == '}' || c == ']') {
            char o = c == ')' ? '(' : c == '}' ? '{' : '[';
            for (int k = n - 1; k >= 0; k--)
                if (T[st[k]].p[0] == o) {
                    T[st[k]].match = i; T[i].match = st[k]; n = k; break;
                }
        }
    }
}

static int keyword(int i) {
    static const char *k[] = { "if", "for", "while", "switch", "catch", "with",
                               "return", "await", 0 };
    for (int j = 0; k[j]; j++) if (is(i, k[j])) return 1;
    return 0;
}

/* name before the '(' at index o: function, method, or an arrow's binding */
static int name_before(int o) {
    int j = o - 1;
    if (is(j, ">")) { /* generic parameters */
        int d = 0;
        for (; j >= 0; j--) {
            if (is(j, ">")) d++;
            else if (is(j, "<")) { if (!--d) { j--; break; } }
        }
    }
    if (j >= 0 && T[j].kind == 'i' && !keyword(j) && !is(j, "async") &&
        !is(j, "function"))
        return j;
    if (is(j, "async")) j--;
    if (is(j, "function")) j--;
    if (is(j, "async")) j--;
    if ((is(j, "=") || is(j, ":")) && j > 0 && T[j - 1].kind == 'i') return j - 1;
    return -1;
}

/* for '{' at b: 't' try, 'c' catch, 'f' function (name index or -1), 'o' other */
static char classify(int b, int *name) {
    int j = b - 1;
    *name = -1;
    if (is(j, "try")) return 't';
    if (is(j, "catch")) return 'c';
    if (is(j, ")") && T[j].match >= 0 && is(T[j].match - 1, "catch")) return 'c';
    if (is(j, "=>")) {
        int k = j - 1;
        /* step back to the parameter list */
        while (k >= 0 && !is(k, ")") && !is(k, ";") && !is(k, "{") &&
               !is(k, "(") && !is(k, ",") && !is(k, "="))
            k--;
        if (is(k, ")") && T[k].match >= 0) {
            int q = T[k].match - 1;
            if (is(q, "async")) q--;
            if ((is(q, "=") || is(q, ":")) && q > 0 && T[q - 1].kind == 'i') *name = q - 1;
        } else {
            int q = j - 2;
            if (is(q, "async")) q--;
            if ((is(q, "=") || is(q, ":")) && q > 0 && T[q - 1].kind == 'i') *name = q - 1;
        }
        return 'f';
    }
    /* ") {" or "): Type {" */
    int k = j, angle = 0;
    for (int steps = 0; k >= 0 && steps < 80; steps++, k--) {
        if (is(k, ")")) {
            if (k == j || (is(k + 1, ":") && angle <= 0)) {
                int o = T[k].match;
                if (o < 0) return 'o';
                if (keyword(o - 1)) return 'o';
                *name = name_before(o);
                return 'f';
            }
            if (T[k].match >= 0) k = T[k].match;
            continue;
        }
        if (is(k, ">")) angle++;
        else if (is(k, "<")) angle--;
        else if (is(k, "}") || is(k, "]")) { if (T[k].match >= 0) k = T[k].match; }
        else if (is(k, ";") || is(k, "{") || is(k, "(") || is(k, "="))
            return 'o';
    }
    return 'o';
}

typedef struct { char kind; int name; int open; } Frame;

static FILE *out;
static char **names;
static int nnames, hits;

/* does the try block closing at token c have a catch that keeps the error?
 * bound: it names the value; uses: mentions of that name in the catch block;
 * throws: the block throws something of its own */
static int catches(int c, int *bound, int *uses, int *throws) {
    int j = c + 1, v = -1;
    if (!is(j, "catch")) return 0;
    j++;
    if (is(j, "(") && T[j].match >= 0) { v = j + 1; j = T[j].match + 1; }
    if (!is(j, "{") || T[j].match < 0) return 0;
    int u = 0, t = 0, deep = 0, returned = 0;
    for (int k = j + 1; k < T[j].match; k++) {
        if (is(k, "{")) deep++;
        if (is(k, "}")) deep--;
        if (is(k, "return")) returned = 1;
        if (is(k, "throw")) {
            /* only a rethrow that every path reaches lets the error pass */
            if (!deep && !returned && !is(k - 1, ")") && !is(k - 1, "else") &&
                v >= 0 && k + 1 < NT && T[k + 1].len == T[v].len &&
                !memcmp(T[k + 1].p, T[v].p, (size_t)T[v].len) && !is(k + 2, "."))
                return 0;
            t = 1;
        }
        if (v >= 0 && T[k].kind == 'i' && T[k].len == T[v].len &&
            !memcmp(T[k].p, T[v].p, (size_t)T[v].len))
            u++;
    }
    *bound = v >= 0; *uses = u; *throws = t;
    return 1;
}

static char how[64];

static void scan(const char *rel) {
    static Frame st[2048];
    int n = 0;
    for (int i = 0; i < NT; i++) {
        if (is(i, "{")) {
            Frame f;
            f.open = i;
            f.kind = classify(i, &f.name);
            if (n < 2048) st[n++] = f;
            continue;
        }
        if (is(i, "}")) { if (n) n--; continue; }
        if (T[i].kind != 'i') continue;
        for (int m = 0; m < nnames; m++) {
            if (!is(i, names[m])) continue;
            /* "ref": the name handed on as a value, in an argument position;
             * "word": any other mention (a variable, a property) */
            const char *kind = "word";
            if ((is(i - 1, "(") || is(i - 1, ",") || is(i - 1, ":")) &&
                (is(i + 1, ")") || is(i + 1, ",")))
                kind = "ref";
            int after = i + 1;
            if (is(after, "?") && is(after + 1, ".")) after += 2;
            if (is(after, "<")) {
                int d = 0, k = after;
                for (; k < NT && k < after + 60; k++) {
                    if (is(k, "<")) d++;
                    else if (is(k, ">")) { if (!--d) break; }
                    else if (is(k, ";")) break;
                }
                if (is(k, ">") && is(k + 1, "(")) after = k + 1;
            }
            int dot = 0;
            if (is(after, "(") && T[after].match >= 0) {
                int c = T[after].match;
                kind = (is(i - 1, "function") || is(c + 1, "{") || is(c + 1, ":"))
                       ? "def" : "call";
                if (is(i - 1, ".") || is(i - 1, "return") || is(i - 1, "await") ||
                    is(i - 1, "?"))
                    kind = "call";
                if (is(c + 1, ".") && is(c + 2, "catch")) dot = T[c + 2].line;
            }
            int holder = -1, hline = 0, tl = 0, cl = 0, inner = 0, iline = 0;
            int bound = 0, uses = 0, throws = 0;
            for (int k = n - 1; k >= 0; k--) {
                /* a try with no catch, or whose catch throws the caught value
                 * again, lets the error pass: look further out */
                if (st[k].kind == 't' && !tl) {
                    int c = T[st[k].open].match;
                    if (c >= 0 && catches(c, &bound, &uses, &throws)) {
                        tl = T[st[k].open].line;
                        cl = T[c].line;
                    }
                }
                if (st[k].kind == 'f') {
                    if (st[k].name >= 0) {
                        holder = st[k].name; hline = T[st[k].open].line; break;
                    }
                    if (!inner) { inner = 1; iline = T[st[k].open].line; }
                }
            }
            fprintf(out, "%s\t%s\t%d\t", names[m], rel, T[i].line);
            if (holder >= 0)
                fprintf(out, "%.*s\t%d\t", T[holder].len, T[holder].p, hline);
            else
                fprintf(out, "-\t0\t");
            fprintf(out, "%s\t%d\t%d\t%d\t%s\t%d\t", kind, tl, cl, dot,
                    inner ? "anon" : "-", iline);
            snprintf(how, sizeof how, "b=%d u=%d t=%d", bound, uses, throws);
            int r = i - 1;
            if (is(r, ".")) {
                r--;
                if (is(r, "?")) r--;
                if (r >= 0 && T[r].kind == 'i')
                    fprintf(out, "%.*s\t%s\n", T[r].len, T[r].p, how);
                else
                    fprintf(out, "()\t%s\n", how);
            } else
                fprintf(out, "-\t%s\n", how);
            hits++;
        }
    }
}

static int nfiles;

static int wanted(const char *name) {
    const char *e = strrchr(name, '.');
    if (!e) return 0;
    if (strstr(name, ".test.") || strstr(name, ".spec.") || strstr(name, ".d.ts"))
        return 0;
    return !strcmp(e, ".ts") || !strcmp(e, ".tsx") || !strcmp(e, ".js") ||
           !strcmp(e, ".mjs") || !strcmp(e, ".cjs");
}

static void walk(const char *root, const char *rel) {
    char path[4096];
    struct dirent **list;
    snprintf(path, sizeof path, "%s/%s", root, rel);
    int n = scandir(path, &list, 0, alphasort);
    for (int i = 0; i < n; i++) {
        const char *name = list[i]->d_name;
        char sub[4096], full[4096];
        struct stat sb;
        if (name[0] == '.' || !strcmp(name, "node_modules") || !strcmp(name, "dist") ||
            !strcmp(name, "test") || !strcmp(name, "tests") ||
            !strcmp(name, "__tests__"))
            goto next;
        snprintf(sub, sizeof sub, "%s/%s", rel, name);
        snprintf(full, sizeof full, "%s/%s", root, sub);
        if (lstat(full, &sb)) goto next;
        if (S_ISDIR(sb.st_mode)) walk(root, sub);
        else if (S_ISREG(sb.st_mode) && wanted(name)) {
            FILE *f = fopen(full, "rb");
            if (!f) goto next;
            char *buf = malloc((size_t)sb.st_size + 1);
            size_t got = fread(buf, 1, (size_t)sb.st_size, f);
            buf[got] = 0;
            fclose(f);
            int any = 0;
            for (int m = 0; m < nnames && !any; m++) any = strstr(buf, names[m]) != 0;
            if (any) { lex(buf); match_brackets(); scan(sub); }
            nfiles++;
            free(buf);
        }
    next:
        free(list[i]);
    }
    if (n >= 0) free(list);
}

int main(int argc, char **argv) {
    if (argc < 4) { fprintf(stderr, "usage: callers ROOT OUT.tsv NAME...\n"); return 2; }
    names = argv + 3;
    nnames = argc - 3;
    out = fopen(argv[2], "w");
    if (!out) { perror(argv[2]); return 2; }
    static const char *tops[] = { "apps/zcode-cli/packages", "packages" };
    for (int t = 0; t < 2; t++) {
        char path[4096];
        struct dirent **list;
        snprintf(path, sizeof path, "%s/%s", argv[1], tops[t]);
        int n = scandir(path, &list, 0, alphasort);
        for (int i = 0; i < n; i++) {
            if (list[i]->d_name[0] != '.') {
                char rel[4096];
                snprintf(rel, sizeof rel, "%s/%s/src", tops[t], list[i]->d_name);
                walk(argv[1], rel);
            }
            free(list[i]);
        }
        if (n >= 0) free(list);
    }
    fclose(out);
    printf("files scanned %d, uses %d\n", nfiles, hits);
    return 0;
}
