/* Lane t4: summarize an strace -f file-syscall log by path.
 * Usage: tcc -run lanes/t4/stracesum.c <strace.txt> <prefix> [<mask-as>]
 * Prints one line per distinct path that starts with <prefix> (after masking it as <mask-as>,
 * default "<S>"): the path, then each distinct syscall:result pair (result "ok" or the errno
 * name). Paths with a ".bun" directory (bun's own transpile cache) are counted, not listed;
 * paths below "plugins/cache/<market>/<plugin>" are collapsed to that directory plus "/...". The last
 * lines are the controls: lines read, lines with a quoted path, paths kept, paths collapsed,
 * bun cache paths skipped, lines that could not be parsed (unfinished/resumed calls). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAXP 4096
#define MAXL 65536

struct ent { char path[1024]; char res[512]; };
static struct ent ents[MAXP];
static int nents;

static struct ent *find(const char *p) {
    for (int i = 0; i < nents; i++) if (strcmp(ents[i].path, p) == 0) return &ents[i];
    if (nents == MAXP) return NULL;
    snprintf(ents[nents].path, sizeof ents[nents].path, "%s", p);
    ents[nents].res[0] = 0;
    return &ents[nents++];
}

static int cmp(const void *a, const void *b) {
    return strcmp(((const struct ent *)a)->path, ((const struct ent *)b)->path);
}

int main(int argc, char **argv) {
    if (argc < 3) { fprintf(stderr, "usage: %s strace.txt prefix [mask]\n", argv[0]); return 64; }
    const char *mask = argc > 3 ? argv[3] : "<S>";
    FILE *f = fopen(argv[1], "r");
    if (!f) { perror(argv[1]); return 66; }
    static char line[MAXL];
    long lines = 0, quoted = 0, unparsed = 0, buncache = 0, collapsed = 0, overflow = 0;
    size_t plen = strlen(argv[2]);
    while (fgets(line, sizeof line, f)) {
        lines++;
        char *q1 = strchr(line, '"');
        if (!q1) continue;
        quoted++;
        char *q2 = strchr(q1 + 1, '"');
        char *eq = strstr(line, ") = ");
        if (!q2) { unparsed++; continue; }
        if (!eq) unparsed++; /* "<unfinished ...>": path kept, result "?" */
        /* syscall name: first token after the pid */
        char *s = line;
        while (*s >= '0' && *s <= '9') s++;
        while (*s == ' ') s++;
        char sys[32]; int k = 0;
        while (s[k] && s[k] != '(' && k < 31) { sys[k] = s[k]; k++; }
        sys[k] = 0;
        if (strncmp(sys, "openat", 6) == 0) strcpy(sys, "open");
        if (strncmp(sys, "newfstatat", 10) == 0 || strcmp(sys, "statx") == 0 ||
            strcmp(sys, "lstat") == 0) strcpy(sys, "stat");
        if (strncmp(sys, "faccessat", 9) == 0) strcpy(sys, "access");
        if (strncmp(sys, "mkdirat", 7) == 0) strcpy(sys, "mkdir");
        if (strncmp(sys, "unlinkat", 8) == 0) strcpy(sys, "unlink");
        if (strncmp(sys, "renameat", 8) == 0) strcpy(sys, "rename");
        if (strncmp(sys, "readlinkat", 10) == 0) strcpy(sys, "readlink");
        *q2 = 0;
        const char *path = q1 + 1;
        if (strncmp(path, argv[2], plen) != 0) continue;
        char masked[1024];
        snprintf(masked, sizeof masked, "%s%s", mask, path + plen);
        if (strstr(masked, "/.bun/")) { buncache++; continue; }
        char *pc = strstr(masked, "/plugins/cache/");
        if (pc) {
            char *a = strchr(pc + 15, '/');
            char *b = a ? strchr(a + 1, '/') : NULL;
            if (b) { strcpy(b, "/..."); collapsed++; }
        }
        const char *r = eq ? eq + 4 : "?";
        char res[64];
        const char *e = strstr(r, " E");
        if (!eq) strcpy(res, "?");
        else if (r[0] == '-' && e) {
            int j = 0; e++;
            while (e[j] && e[j] != ' ' && e[j] != '\n' && j < 63) { res[j] = e[j]; j++; }
            res[j] = 0;
        } else strcpy(res, "ok");
        char pair[128];
        snprintf(pair, sizeof pair, "%s:%s", sys, res);
        struct ent *en = find(masked);
        if (!en) { overflow++; continue; }
        if (!strstr(en->res, pair) && strlen(en->res) + strlen(pair) + 2 < sizeof en->res) {
            if (en->res[0]) strcat(en->res, ",");
            strcat(en->res, pair);
        }
    }
    fclose(f);
    qsort(ents, nents, sizeof ents[0], cmp);
    for (int i = 0; i < nents; i++) printf("%s\t%s\n", ents[i].path, ents[i].res);
    printf("# lines %ld, quoted %ld, paths %d, collapsed %ld, bun-cache skipped %ld, unparsed %ld, overflow %ld\n",
           lines, quoted, nents, collapsed, buncache, unparsed, overflow);
    return 0;
}
