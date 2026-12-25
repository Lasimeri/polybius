/* Run 7, deliverable 2, first pass: every function of the port whose name or doc
 * comment says it may stand for one of the node functions that are out of the
 * services' reach (or for a twin of one).
 *   tcc -Wall -Werror -run fnscan.c REPO LANE_DIR
 * Writes LANE_DIR/fn-candidates.tsv: family, how (name, doc or both), crate,
 * file, line, lines of the function, visibility, in_test (after the file's first
 * `#[cfg(test)]`), signature, first doc line. A candidate is NOT a verdict. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include <dirent.h>
#include <sys/stat.h>

typedef struct { const char *family, *names, *docs; } Fam;
/* names: space-framed function names; docs: |-separated needles of a doc block */
static const Fam fam[] = {
    { "path.join", " join join_paths path_join posix_join join_path ", "path.join|join(...paths)|posix.join|`join` of node|node's `join`|join(a, b)" },
    { "path.resolve", " resolve resolve_path path_resolve posix_resolve resolve_posix ", "path.resolve|resolve(...paths)|posix.resolve|node's `resolve`|`resolve` of node" },
    { "path.dirname", " dirname dir_name posix_dirname parent_dir node_dirname ", "dirname" },
    { "path.basename", " basename base_name posix_basename node_basename ", "basename" },
    { "path.extname", " extname posix_extname ext_name node_extname extension_of ", "extname" },
    { "path.relative", " relative relative_path posix_relative node_relative path_relative ", "path.relative|posix.relative|relative(from|`relative` of node|node's `relative`" },
    { "path.normalize", " normalize normalize_path posix_normalize node_normalize normalize_posix normalize_posix_path ", "path.normalize|posix.normalize|win32.normalize|node's `normalize`|`normalize` of node" },
    { "path.isAbsolute", " is_absolute posix_is_absolute is_absolute_path ", "isAbsolute" },
    { "fs.rm", " remove_path rm rm_recursive remove_recursive force_remove ", "rm(path|fs.rm|`rm` of node|rm(..|`rm(" },
    { "fs.mkdtemp", " make_temporary_directory mkdtemp make_temp_dir temp_directory make_temporary_dir ", "mkdtemp" },
    { "fs.cp", " copy_dir copy_recursive copy_tree copy_dir_recursive copy_directory ", "fs.cp|`cp` of node|cp(source|cp(src|`cp(" },
    { "os.homedir", " home_dir homedir user_home user_home_dir ", "homedir" },
    { "os.platform", " node_platform platform platform_name current_platform ", "process.platform|os.platform" },
    { "os.arch", " node_arch arch arch_name current_arch ", "process.arch|os.arch" },
    { "os.release", " os_release release kernel_release ", "os.release|`release()` of node|node:os `release`" },
};
#define NFAM (int)(sizeof fam / sizeof *fam)

static FILE *out;
static int nfiles, nhits;

static int idc(char c) { return isalnum((unsigned char)c) || c == '_'; }
static void clip(char *d, size_t cap, const char *s) {
    while (*s == ' ' || *s == '/') s++;
    size_t i = 0;
    for (; s[i] && i < cap - 1; i++) d[i] = (unsigned char)s[i] < 32 || (unsigned char)s[i] > 126 ? ' ' : s[i];
    d[i] = 0;
}
static void scan(const char *repo, const char *rel) {
    char p[2048];
    snprintf(p, sizeof p, "%s/%s", repo, rel);
    FILE *f = fopen(p, "rb");
    if (!f) { fprintf(stderr, "fnscan: cannot read %s\n", p); exit(2); }
    static char *l[60000];
    static char buf[8192];
    int n = 0;
    while (n < 60000 && fgets(buf, sizeof buf, f)) {
        buf[strcspn(buf, "\n")] = 0;
        l[n++] = strdup(buf);
    }
    fclose(f);
    nfiles++;
    char crate[64];
    snprintf(crate, sizeof crate, "%.*s", (int)strcspn(rel + 7, "/"), rel + 7);
    int test_from = n;
    for (int i = 0; i < n; i++) if (strstr(l[i], "#[cfg(test)]")) { test_from = i; break; }
    for (int i = 0; i < n; i++) {
        const char *s = l[i];
        while (*s == ' ') s++;
        if (*s == '/') continue;
        const char *k = strstr(s, "fn ");
        if (!k || (k > s && idc(k[-1]))) continue;
        int ok = 1;
        for (const char *c = s; c < k; c++) if (!idc(*c) && !strchr(" ()\"", *c)) ok = 0;
        if (!ok) continue;
        char name[120];
        int m = 0;
        for (const char *c = k + 3; idc(*c) && m < 119; c++) name[m++] = *c;
        name[m] = 0;
        if (!m) continue;
        static char doc[20000];
        char first[140] = "";
        doc[0] = 0;
        int j = i - 1;
        while (j >= 0) {
            const char *d = l[j];
            while (*d == ' ') d++;
            if (strncmp(d, "//", 2) && strncmp(d, "#[", 2)) break;
            j--;
        }
        size_t u = 0;
        for (int q = j + 1; q < i; q++) {
            const char *d = l[q];
            while (*d == ' ') d++;
            if (strncmp(d, "//", 2)) continue;
            if (!*first) clip(first, sizeof first, d);
            if (u + strlen(d) + 2 < sizeof doc) u += (size_t)snprintf(doc + u, sizeof doc - u, "%s ", d);
        }
        char key[130];
        snprintf(key, sizeof key, " %s ", name);
        for (int a = 0; a < NFAM; a++) {
            int byname = strstr(fam[a].names, key) != NULL, bydoc = 0;
            char needles[300];
            snprintf(needles, sizeof needles, "%s", fam[a].docs);
            for (char *t = strtok(needles, "|"); t; t = strtok(NULL, "|"))
                if (strstr(doc, t)) bydoc = 1;
            if (!byname && !bydoc) continue;
            /* length: to the closing brace at the indentation of the fn line */
            int ind = (int)(s - l[i]), end = i;
            if (!strchr(s, ';') || strchr(s, '{'))
                for (end = i; end < n - 1; end++) {
                    const char *e = l[end];
                    int c = 0;
                    while (e[c] == ' ') c++;
                    if (c == ind && e[c] == '}') break;
                    if (end == i && strchr(e, '{') && e[strlen(e) - 1] == '}') break;
                }
            const char *vis = !strncmp(s, "pub(crate)", 10) ? "crate" : !strncmp(s, "pub(super)", 10) ? "super" : !strncmp(s, "pub ", 4) ? "pub" : "private";
            char sig[200];
            clip(sig, sizeof sig, s);
            fprintf(out, "%s\t%s\t%s\t%s\t%d\t%d\t%s\t%s\t%s\t%s\n", fam[a].family, byname && bydoc ? "both" : byname ? "name" : "doc",
                    crate, rel, i + 1, end - i + 1, vis, i > test_from ? "test" : "-", sig, first);
            nhits++;
        }
    }
    for (int i = 0; i < n; i++) free(l[i]);
}
static int cmp(const void *a, const void *b) { return strcmp(*(char *const *)a, *(char *const *)b); }
static void walk(const char *repo, const char *rel) {
    char p[2048];
    snprintf(p, sizeof p, "%s/%s", repo, rel);
    DIR *d = opendir(p);
    if (!d) return;
    char **e = NULL;
    int n = 0, cap = 0;
    struct dirent *x;
    while ((x = readdir(d))) {
        if (x->d_name[0] == '.' || !strcmp(x->d_name, "target")) continue;
        if (n == cap) { cap = cap ? cap * 2 : 64; e = realloc(e, (size_t)cap * sizeof *e); }
        e[n++] = strdup(x->d_name);
    }
    closedir(d);
    qsort(e, (size_t)n, sizeof *e, cmp);
    for (int i = 0; i < n; i++) {
        char r[2048], full[4200];
        snprintf(r, sizeof r, "%s/%s", rel, e[i]);
        snprintf(full, sizeof full, "%s/%s", repo, r);
        struct stat st;
        if (stat(full, &st)) continue;
        if (S_ISDIR(st.st_mode)) walk(repo, r);
        else if (strlen(r) > 3 && !strcmp(r + strlen(r) - 3, ".rs") && strstr(r, "/src/")) scan(repo, r);
        free(e[i]);
    }
    free(e);
}
int main(int argc, char **argv) {
    if (argc != 3) return 2;
    char p[2048];
    snprintf(p, sizeof p, "%s/fn-candidates.tsv", argv[2]);
    out = fopen(p, "wb");
    if (!out) return 2;
    fprintf(out, "family\thow\tcrate\tfile\tline\tfn_lines\tvis\tin_test\tsignature\tdoc\n");
    walk(argv[1], "crates");
    fclose(out);
    printf("files %d candidates %d\n", nfiles, nhits);
    return 0;
}
