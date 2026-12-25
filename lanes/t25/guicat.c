/* guicat: measure and classify the GUI sources of the original (lane t25).
 * usage: tcc -Wall -Werror -run guicat.c ROOT OUT.tsv IMPORTS.tsv packages/NAME...
 * ROOT is the original's root; every path written is relative to it. */
#include <ctype.h>
#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

static const char *root;
static char **files;
static size_t nfiles, capfiles;
static long skipped_dirs, skipped_dts, skipped_mts;

static void die(const char *m, const char *a)
{
    fprintf(stderr, "guicat: %s: %s\n", m, a);
    exit(1);
}

static int ends(const char *s, const char *suf)
{
    size_t a = strlen(s), b = strlen(suf);
    return a >= b && strcmp(s + a - b, suf) == 0;
}

static int has(const char *s, const char *sub) { return strstr(s, sub) != NULL; }

/* list is a '|' separated set of substrings */
static int any(const char *s, const char *list)
{
    char one[96];
    while (*list) {
        const char *e = strchr(list, '|');
        size_t n = e ? (size_t)(e - list) : strlen(list);
        if (n && n < sizeof one) {
            memcpy(one, list, n);
            one[n] = 0;
            if (strstr(s, one))
                return 1;
        }
        list += n + (e != NULL);
    }
    return 0;
}

static int source_ext(const char *n)
{
    static const char *x[] = {".ts", ".tsx", ".js", ".jsx", ".mjs",
                              ".cjs", ".css", ".scss", ".html"};
    for (size_t i = 0; i < sizeof x / sizeof *x; i++)
        if (ends(n, x[i]))
            return 1;
    return 0;
}

static void walk(const char *rel)
{
    char p[4096];
    snprintf(p, sizeof p, "%s/%s", root, rel);
    DIR *d = opendir(p);
    if (!d)
        die("cannot open directory", rel);
    struct dirent *e;
    while ((e = readdir(d))) {
        const char *n = e->d_name;
        if (!strcmp(n, ".") || !strcmp(n, ".."))
            continue;
        char r[4096], full[8192];
        struct stat st;
        snprintf(r, sizeof r, "%s/%s", rel, n);
        snprintf(full, sizeof full, "%s/%s", root, r);
        if (lstat(full, &st))
            die("cannot stat", r);
        if (S_ISDIR(st.st_mode)) {
            if (!strcmp(n, "node_modules") || !strcmp(n, "dist") ||
                !strcmp(n, "build") || !strcmp(n, "out") ||
                !strcmp(n, "coverage") || !strcmp(n, ".git")) {
                skipped_dirs++;
                continue;
            }
            walk(r);
        } else if (S_ISREG(st.st_mode)) {
            if (ends(n, ".d.ts")) {
                skipped_dts++;
                continue;
            }
            if (ends(n, ".mts") || ends(n, ".cts")) {
                skipped_mts++;
                continue;
            }
            if (!source_ext(n))
                continue;
            if (nfiles == capfiles) {
                capfiles = capfiles ? capfiles * 2 : 4096;
                files = realloc(files, capfiles * sizeof *files);
                if (!files)
                    die("out of memory", "list");
            }
            files[nfiles++] = strdup(r);
        }
    }
    closedir(d);
}

static int cmpstr(const void *a, const void *b)
{
    return strcmp(*(char *const *)a, *(char *const *)b);
}

static int idc(int c) { return isalnum(c) || c == '_' || c == '$'; }

/* nc: comments blanked, strings kept.  bl: comments and string bodies blanked.
 * A quote that does not close on its line is ordinary text (JSX apostrophes). */
static void strip(const char *s, size_t n, char *nc, char *bl)
{
    int tstack[64], depth = 0, brace = 0, intemp = 0;
    memcpy(nc, s, n + 1);
    memcpy(bl, s, n + 1);
    size_t i = 0;
    while (i < n) {
        char c = s[i];
        if (intemp) {
            if (c == '\\' && i + 1 < n) {
                bl[i] = ' ';
                if (s[i + 1] != '\n')
                    bl[i + 1] = ' ';
                i += 2;
                continue;
            }
            if (c == '`') {
                intemp = 0;
                i++;
                continue;
            }
            if (c == '$' && s[i + 1] == '{' && depth < 63) {
                tstack[depth++] = brace;
                brace = 0;
                intemp = 0;
                i += 2;
                continue;
            }
            if (c != '\n')
                bl[i] = ' ';
            i++;
            continue;
        }
        if (c == '/' && s[i + 1] == '/' && (i == 0 || s[i - 1] != ':')) {
            while (i < n && s[i] != '\n') {
                nc[i] = bl[i] = ' ';
                i++;
            }
            continue;
        }
        if (c == '/' && s[i + 1] == '*') {
            const char *e = strstr(s + i + 2, "*/");
            size_t end = e ? (size_t)(e - s) + 2 : n;
            for (; i < end; i++)
                if (s[i] != '\n')
                    nc[i] = bl[i] = ' ';
            continue;
        }
        if (c == '/') { /* regular expression literal */
            size_t k = i;
            while (k > 0 && (s[k - 1] == ' ' || s[k - 1] == '\t'))
                k--;
            char p = k ? s[k - 1] : '\n';
            if (strchr("(,=:[!&|?;\n", p) || (k >= 6 && !strncmp(s + k - 6, "return", 6))) {
                size_t j = i + 1;
                int cls = 0;
                for (; j < n && s[j] != '\n'; j++) {
                    if (s[j] == '\\')
                        j++;
                    else if (s[j] == '[')
                        cls = 1;
                    else if (s[j] == ']')
                        cls = 0;
                    else if (s[j] == '/' && !cls)
                        break;
                }
                if (j < n && s[j] == '/') {
                    for (size_t q = i + 1; q < j; q++)
                        bl[q] = ' ';
                    i = j + 1;
                    continue;
                }
            }
            i++;
            continue;
        }
        if (c == '"' || c == '\'') {
            size_t j = i + 1;
            while (j < n && s[j] != c && s[j] != '\n') {
                if (s[j] == '\\' && j + 1 < n)
                    j++;
                j++;
            }
            if (j < n && s[j] == c) {
                for (size_t q = i + 1; q < j; q++)
                    bl[q] = ' ';
                i = j + 1;
            } else {
                i++;
            }
            continue;
        }
        if (c == '`') {
            intemp = 1;
            i++;
            continue;
        }
        if (c == '{')
            brace++;
        if (c == '}') {
            if (brace == 0 && depth > 0) {
                brace = tstack[--depth];
                intemp = 1;
            } else {
                brace--;
            }
        }
        i++;
    }
}

struct m {
    long lines, jsx, clsattr, hooks, state, expfn, expcls, electron, strtab;
    long handlers, svc, tcalls, html, fns;
    char zc[512];
    long vhits;       /* vendor names in the text, comments removed */
    char *specs;      /* module specifiers, one per line */
    long data;        /* element children of the form {name.property */
};

struct cnt {
    char name[40];
    long n;
};

static FILE *imps;

static const char *skipws(const char *p)
{
    while (*p && isspace((unsigned char)*p))
        p++;
    return p;
}

/* count JSX element openings and the media / web view tags among them */
static void jsx_scan(const char *b, size_t n, struct m *m)
{
    for (size_t i = 0; i < n; i++) {
        if (b[i] != '<')
            continue;
        char prev = i ? b[i - 1] : '\n';
        if (idc((unsigned char)prev) || prev == ')' || prev == ']' || prev == '.' || prev == '<')
            continue;
        if (b[i + 1] == '>') { /* fragment */
            m->jsx++;
            continue;
        }
        if (!isalpha((unsigned char)b[i + 1]))
            continue;
        size_t j = i + 1;
        while (idc((unsigned char)b[j]) || b[j] == '.' || b[j] == '-' || b[j] == ':')
            j++;
        if (!(isspace((unsigned char)b[j]) || b[j] == '/' || b[j] == '>'))
            continue;
        size_t len = j - i - 1;
        if (b[j] == '>' && b[j + 1] == '(' && len <= 2 && isupper((unsigned char)b[i + 1]))
            continue; /* generic signature <T>( */
        const char *nx = skipws(b + j);
        if (!strncmp(nx, "extends ", 8) || *nx == ',' || *nx == '=')
            continue;
        m->jsx++;
        static const char *tag[] = {"webview", "iframe", "canvas", "video", "audio"};
        for (int t = 0; t < 5; t++)
            if (len == strlen(tag[t]) && !strncmp(b + i + 1, tag[t], len))
                m->html++;
    }
}

static void word_scan(const char *b, size_t n, struct m *m, const char *rel)
{
    static char seen[64][64];
    int nseen = 0;
    for (size_t i = 0; i < n;) {
        if (!idc((unsigned char)b[i])) {
            if (b[i] == '=' && b[i + 1] == '>')
                m->fns++;
            i++;
            continue;
        }
        size_t j = i;
        while (idc((unsigned char)b[j]))
            j++;
        size_t len = j - i;
        const char *w = b + i;
        const char *after = b + j;
        int call = *after == '(' || (*after == '<' && len > 3);
        if (len > 3 && !strncmp(w, "use", 3) && isupper((unsigned char)w[3]) && call) {
            const char *q = w;
            while (q > b && (q[-1] == ' ' || q[-1] == '\t'))
                q--;
            int def = q - b >= 8 && !strncmp(q - 8, "function", 8);
            if (!def) {
                m->hooks++;
                /* state, effect, callback, or a store / service / platform hook */
                if ((len == 8 && !strncmp(w, "useState", 8)) ||
                    (len == 9 && !strncmp(w, "useEffect", 9)) ||
                    (len == 10 && !strncmp(w, "useReducer", 10)) ||
                    (len == 11 && !strncmp(w, "useCallback", 11)) ||
                    (len > 5 && !strncmp(w + len - 5, "Store", 5)) ||
                    (len == 11 && !strncmp(w, "useServices", 11)) ||
                    (len == 11 && !strncmp(w, "usePlatform", 11)))
                    m->state++;
            }
        }
        if (len == 8 && !strncmp(w, "function", 8))
            m->fns++;
        if (len == 5 && !strncmp(w, "class", 5) && isspace((unsigned char)*after))
            m->fns++;
        if (len > 2 && !strncmp(w, "on", 2) && isupper((unsigned char)w[2]) && after[0] == '=' &&
            after[1] != '=' && (after[1] == '{' || after[1] == '"'))
            m->handlers++;
        if (((len == 9 && !strncmp(w, "className", 9)) || (len == 5 && !strncmp(w, "style", 5))) &&
            after[0] == '=' && (after[1] == '{' || after[1] == '"' || after[1] == '\''))
            m->clsattr++;
        if (((len == 1 && *w == 't') || (len == 13 && !strncmp(w, "formatMessage", 13))) && *after == '(' &&
            strchr("'\"`{", *skipws(after + 1)))
            m->tcalls++;
        if (len > 7 && len < 60 && !strncmp(w + len - 7, "Service", 7) && islower((unsigned char)*w) &&
            (after[0] == '.' || (after[0] == '?' && after[1] == '.'))) {
            m->svc++;
            char nm[64];
            memcpy(nm, w, len);
            nm[len] = 0;
            int k = 0;
            while (k < nseen && strcmp(seen[k], nm))
                k++;
            if (k == nseen && nseen < 64) {
                strcpy(seen[nseen++], nm);
                fprintf(imps, "%s\tSERVICE\t%s\n", rel, nm);
            }
        }
        if (len == 6 && !strncmp(w, "export", 6) && (i == 0 || b[i - 1] == '\n')) {
            const char *q = skipws(after);
            if (!strncmp(q, "default ", 8))
                q = skipws(q + 8);
            if (!strncmp(q, "async ", 6))
                q = skipws(q + 6);
            if (!strncmp(q, "function", 8))
                m->expfn++;
            else if (!strncmp(q, "class ", 6) || !strncmp(q, "abstract class ", 15))
                m->expcls++;
            else if (!strncmp(q, "const ", 6)) {
                const char *eq = q + 6;
                while (*eq && *eq != ';' && !(*eq == '=' && eq[1] != '>' && eq[-1] != '<'))
                    eq++;
                if (*eq == '=') {
                    const char *v = skipws(eq + 1);
                    if (*v == '(' || *v == '<' || !strncmp(v, "async", 5) || !strncmp(v, "function", 8) ||
                        !strncmp(v, "memo(", 5) || !strncmp(v, "forwardRef", 10) || !strncmp(v, "React.memo", 10) ||
                        !strncmp(v, "React.forwardRef", 16))
                        m->expfn++;
                }
            }
        }
        i = j;
    }
}

static void add_zc(struct cnt *c, int *nc, const char *pkg)
{
    for (int k = 0; k < *nc; k++)
        if (!strcmp(c[k].name, pkg)) {
            c[k].n++;
            return;
        }
    if (*nc < 16) {
        snprintf(c[*nc].name, sizeof c[0].name, "%s", pkg);
        c[(*nc)++].n = 1;
    }
}

/* module specifiers: from '..', import '..', import('..'), require('..') */
static void import_scan(const char *s, const char *b, size_t n, struct m *m, const char *rel)
{
    struct cnt z[16];
    int nz = 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] != '\'' && s[i] != '"')
            continue;
        if (b[i] != s[i])
            continue;
        size_t j = i + 1;
        while (j < n && s[j] != s[i] && s[j] != '\n')
            j++;
        if (j >= n || s[j] != s[i])
            continue;
        size_t k = i;
        while (k > 0 && isspace((unsigned char)s[k - 1]))
            k--;
        if (k > 0 && s[k - 1] == '(')
            k--;
        int imp = (k >= 4 && !strncmp(s + k - 4, "from", 4)) ||
                  (k >= 6 && !strncmp(s + k - 6, "import", 6)) ||
                  (k >= 7 && !strncmp(s + k - 7, "require", 7));
        if (imp) {
            char spec[512];
            size_t len = j - i - 1;
            if (len >= sizeof spec)
                len = sizeof spec - 1;
            memcpy(spec, s + i + 1, len);
            spec[len] = 0;
            if (!strcmp(spec, "electron") || !strncmp(spec, "electron/", 9))
                m->electron++;
            if (!strncmp(spec, "@zcode/", 7)) {
                char pkg[40];
                size_t q = 0;
                for (const char *p = spec + 7; *p && *p != '/' && q < sizeof pkg - 1; p++)
                    pkg[q++] = *p;
                pkg[q] = 0;
                add_zc(z, &nz, pkg);
            }
            /* imported names: the clause back to the import / export word */
            char names[2048];
            size_t nn = 0, st = k;
            while (st > 0 && k - st < 1800) {
                st--;
                if ((st == 0 || s[st - 1] == '\n') &&
                    (!strncmp(s + st, "import", 6) || !strncmp(s + st, "export", 6)))
                    break;
            }
            for (size_t q = st; q < k && nn < sizeof names - 1; q++)
                names[nn++] = isspace((unsigned char)s[q]) ? ' ' : s[q];
            names[nn] = 0;
            fprintf(imps, "%s\t%s\t%s\n", rel, spec, names);
            size_t have = m->specs ? strlen(m->specs) : 0;
            m->specs = realloc(m->specs, have + strlen(spec) + 2);
            if (!m->specs)
                die("out of memory", rel);
            sprintf(m->specs + have, "%s\n", spec);
        }
        i = j;
    }
    size_t o = 0;
    m->zc[0] = 0;
    for (int k = 0; k < nz; k++)
        o += snprintf(m->zc + o, sizeof m->zc - o, "%s%s:%ld", k ? "," : "", z[k].name, z[k].n);
    if (!nz)
        strcpy(m->zc, "-");
}

/* lines of a string table:  key: "text",   or a lone "text",  */
static long strtab_lines(const char *s)
{
    long c = 0;
    while (*s) {
        const char *e = strchr(s, '\n');
        if (!e)
            e = s + strlen(s);
        const char *p = s, *q = e;
        while (p < q && isspace((unsigned char)*p))
            p++;
        while (q > p && isspace((unsigned char)q[-1]))
            q--;
        if (q > p && q[-1] == ',')
            q--;
        if (q - p > 2 && (q[-1] == '"' || q[-1] == '\'' || q[-1] == '`')) {
            const char *k = p;
            if (*k == '"' || *k == '\'') {
                char qc = *k++;
                while (k < q && *k != qc)
                    k++;
                k++;
            } else {
                while (k < q && (idc((unsigned char)*k) || *k == '.' || *k == '-'))
                    k++;
            }
            if (k >= q) {
                if (*p == q[-1])
                    c++;
            } else if (k > p && *k == ':') {
                k++;
                while (k < q && isspace((unsigned char)*k))
                    k++;
                if (k < q && *k == q[-1])
                    c++;
            }
        }
        s = *e ? e + 1 : e;
    }
    return c;
}

/* runtime functions outside interface / type / declare blocks */
static long runtime_fns(const char *b, size_t n)
{
    char *t = malloc(n + 1);
    memcpy(t, b, n + 1);
    for (size_t i = 0; i < n; i++) {
        if (i && t[i - 1] != '\n')
            continue;
        const char *p = t + i;
        while (*p == ' ' || *p == '\t')
            p++;
        if (!strncmp(p, "export ", 7))
            p += 7;
        if (!strncmp(p, "declare ", 8))
            p += 8;
        if (strncmp(p, "interface ", 10) && strncmp(p, "type ", 5))
            continue;
        int br = 0;
        size_t j = (size_t)(p - t);
        for (; j < n; j++) {
            if (strchr("{([", t[j]))
                br++;
            else if (strchr("})]", t[j])) {
                br--;
                if (br == 0 && t[j] == '}' && strncmp(p, "type ", 5))
                    break;
            } else if (br == 0 && t[j] == ';') {
                break;
            } else if (br == 0 && t[j] == '\n') {
                const char *nx = skipws(t + j + 1);
                size_t q = j;
                while (q > i && isspace((unsigned char)t[q - 1]))
                    q--;
                if (*nx != '|' && *nx != '&' && !strchr("=|&,<", t[q - 1]))
                    break;
            }
        }
        for (size_t q = i; q < j && q < n; q++)
            if (t[q] != '\n')
                t[q] = ' ';
        i = j;
    }
    long c = 0;
    for (size_t i = 0; i < n; i++) {
        if (t[i] == '=' && t[i + 1] == '>')
            c++;
        if (!strncmp(t + i, "function", 8) && (i == 0 || !idc((unsigned char)t[i - 1])) && !idc((unsigned char)t[i + 8]))
            c++;
        if (!strncmp(t + i, "class ", 6) && (i == 0 || isspace((unsigned char)t[i - 1])))
            c++;
        if (t[i] == ')') { /* method or constructor body: ) {  or  ): Type { */
            const char *q = t + i + 1;
            while (*q == ' ')
                q++;
            if (*q == ':')
                while (*q && *q != '{' && *q != ';' && *q != '=' && *q != '\n')
                    q++;
            if (*q == '{')
                c++;
        }
    }
    free(t);
    return c;
}

/* ---- areas ---- */
static const char *area_of(const char *p, const char *base)
{
    /* p: lower-cased path, base: lower-cased file name */
    if (!strncmp(p, "packages/zcode-server-cli/", 26))
        return "Server";
    if (!strncmp(p, "packages/server/", 16))
        return any(p, "/remote|source-server|ssh|wsl|docker") ? "Remote" : "Server";
    if (!strncmp(p, "packages/client/", 16))
        return any(base, "webremotecontrol|relay") ? "Remote" : "Server";
    int desk = !strncmp(p, "packages/desktop/", 17);
    if (any(p, "workflow"))
        return "Workflows";
    if (any(p, "automation|cron|/scheduler"))
        return "Automations";
    if (any(p, "pluginstore|plugin-store|pluginmarketplace"))
        return "Plugin store";
    if (any(base, "bots|botsdialog|botsbridge|feishu|weixin|astrbot") || any(p, "botsdialog/|/bots/"))
        return "Bots";
    if (any(p, "remote|sourceserver|source-server|ssh|wsl|docker"))
        return "Remote";
    if (any(base, "permission|elicitation|confirmdialog|alertdialog|directorybrowser|searchdialog") &&
        !any(p, "embeddedbrowser|embedded-browser|cua|sitepermission|/settings/"))
        return "Dialogs";
    if (desk) {
        if (any(p, "datarootdecision|data-root|databasestartup|database-startup|storageprepar|hoststartup"))
            return "Boot";
        if (any(p, "resourcemanager|resource-manager|processresource|datasize|storagescan"))
            return "Resources";
        if (any(p, "plugin"))
            return "Plugin store";
        if (any(p, "mcp|settings|shortcut"))
            return "Settings";
        if (any(p, "browser"))
            return "Side panes";
        if (any(p, "window|tray|menu|notification|badge|theme|zoom|deeplink|deep-link|updat|icon|/preload/|/renderer/"))
            return "Shell";
        return "Unknown";
    }
    if (any(p, "/toolcallblocks/|/plugin-ui/|/gen-ui/"))
        return "Tool calls";
    if (any(p, "/resource-manager/"))
        return "Resources";
    if (any(p, "/v4/composer/|/prompt-editor/|/mentions/|/chat-input-toolbar/") ||
        any(base, "composer|lexicalchat|slashcommand|modelconfigselect|chatinput|thoughtlevel|attachment"))
        return "Composer";
    if (any(p, "/root/|/data-root-decision/|/onboarding/|/login/|/settings-sync/") ||
        any(base, "welcomescreen|root.tsx|startup|onboarding"))
        return "Boot";
    if (any(p, "/project-sidebar/|/workspacesidebar/|/workspace-file-tree/|/workspace-grouped-tasks/|/sidebar-activity/|/project-presentation/|/workspace-file-search/") ||
        any(base, "sidebar|tasklist|taskssection|tasklistitem|projecteditor|archive"))
        return "Sidebar";
    if (any(p, "/workspaceheadersections/|/git-action-menu/|/git-branch-switcher/|/file-menu/") ||
        any(base, "workspaceheader|gitaction|gitbranch|opensplitbutton|workspaceeditorbutton"))
        return "Header";
    if (any(p, "/terminal/|/gitpane/|/git-graph/|/side-pane-full-view/|/browser-use/|/presentation/|/image-preview-editor/") ||
        any(base, "sidepane|previewpane|gitpane|gitgraph|treemap|whiteboard|developertools|modeltrajectory|terminal|codeviewer|code-viewer|diff-viewer|pdf-viewer"))
        return "Side panes";
    if (any(p, "/settings/") || any(base, "settingspage|settingscodepreview"))
        return "Settings";
    if (any(p, "/command-center/|/quickpick/"))
        return "Dialogs";
    if (any(p, "/app-shell/|/shortcuts/|/global-notice/") || any(base, "app.tsx|windowchrome|windowcaption|errorboundary|updatestatus"))
        return "Shell";
    if (any(p, "/v4/") || any(base, "conversation|chat|message|timeline"))
        return "Chat";
    if (any(p, "/components/|/lib/|/hooks/|/store/|/types/|/i18n/|/assets/|/fonts/|/workers/|/workspace-config-catalog/|/test/|/tests/|/vite/") ||
        any(base, "index.ts|logger|usetheme|styles.css"))
        return "Shared";
    return "Unknown";
}

/* ---- the class rules and the two passes ---- */
#include <strings.h>
#include "classify.h"
#include "main.h"
