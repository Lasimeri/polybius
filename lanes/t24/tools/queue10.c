/* Lane t24, run 10, deliverable 1: the queue that sheets5.c wrote into RAW, with the
 * three files of crates/zc-rpc in its first rows, the commit in its first lines and
 * what changed against the queue of run 9. Writes OUT/PORT-QUEUE.tsv, OUT/PORT-QUEUE.md
 * and OUT/replacement-needs.tsv.
 *   tcc -Wall -Werror -run queue10.c ORIGINAL LEDGER JQ PORT RAW OLD_QUEUE WORK OUT COMMIT */
#define NO_SHEETS_MAIN
#include "sheets5.c"
#include "init10.h"

#define NC 24
typedef struct { char *c[NC]; } QR;
static QR *load_queue(const char *path, int *n) {
    static char line[65536];
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); exit(2); }
    QR *q = NULL; int cq = 0; *n = 0;
    int head = 1;
    while (fgets(line, sizeof line, f)) {
        if (line[0] == '#') continue;
        if (head) { head = 0; continue; }
        GROW(q, *n, cq);
        char *s = strdup(line);
        cut_tabs(s, q[*n].c, NC);
        /* rows of crates/zc-rpc carry no file layer: they are not service rows */
        if (strcmp(q[*n].c[5], "-")) (*n)++;
    }
    fclose(f);
    return q;
}
static const QR *by_path(const QR *q, int n, const char *p) {
    for (int i = 0; i < n; i++) if (!strcmp(q[i].c[2], p)) return &q[i];
    return NULL;
}
static int yes(const QR *r) { return !strcmp(r->c[17], "yes"); }
#define FOUNDATION "packages/rpc/src/foundation.ts"
static int only_foundation(const QR *r) {
    return !atoi(r->c[9]) && !atoi(r->c[13]) && !atoi(r->c[15]) && atoi(r->c[11]) == 1 && !strcmp(r->c[12], FOUNDATION);
}
/* "a; b; c" holds p as a whole element */
static int holds(const char *list, const char *p) {
    size_t n = strlen(p);
    for (const char *s = list; (s = strstr(s, p)); s += n)
        if ((s == list || s[-1] == ' ') && (!s[n] || s[n] == ';')) return 1;
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 10) { fprintf(stderr, "usage: ORIGINAL LEDGER JQ PORT RAW OLD_QUEUE WORK OUT COMMIT\n"); return 2; }
    const char *raw = argv[5], *out = argv[8], *commit = argv[9];
    char path[PATHN];
    init10(argv[1], argv[2], argv[3], argv[4], argv[7]);

    int n, no;
    snprintf(path, sizeof path, "%s/PORT-QUEUE.tsv", raw);
    QR *q = load_queue(path, &n);
    QR *old = load_queue(argv[6], &no);

    long lines = 0, rlines = 0, olines = 0, orlines = 0, ul = 0, fl = 0;
    int ready = 0, oready = 0, unl = 0, anyf = 0;
    for (int i = 0; i < n; i++) {
        long l = atol(q[i].c[4]);
        lines += l;
        if (yes(&q[i])) { ready++; rlines += l; }
        if (only_foundation(&q[i])) { unl++; ul += l; }
        if (holds(q[i].c[12], FOUNDATION)) { anyf++; fl += l; }
    }
    int gone = 0, gone_ready = 0, added = 0, added_ready = 0, became = 0, lost = 0;
    long gonel = 0, addedl = 0, becamel = 0, lostl = 0;
    for (int i = 0; i < no; i++) {
        long l = atol(old[i].c[4]);
        olines += l;
        if (yes(&old[i])) { oready++; orlines += l; }
        if (!by_path(q, n, old[i].c[2])) { gone++; gonel += l; gone_ready += yes(&old[i]); }
    }
    for (int i = 0; i < n; i++) {
        const QR *o = by_path(old, no, q[i].c[2]);
        long l = atol(q[i].c[4]);
        if (!o) { added++; addedl += l; added_ready += yes(&q[i]); }
        else if (yes(&q[i]) && !yes(o)) { became++; becamel += l; }
        else if (!yes(&q[i]) && yes(o)) { lost++; lostl += l; }
    }

    /* the three rows of zc-rpc */
    static const char *RPC[3] = { FOUNDATION, "packages/rpc/src/buffer.ts", "packages/rpc/src/serialization.ts" };
    FILE *o = out_open(out, "PORT-QUEUE.tsv");
    fprintf(o, "# made at commit %s by lanes/t24/tools/queue10.c; positions 1 to 3 are the files of crates/zc-rpc (importers = service rows below that wait on the file directly), the rest is the queue of crate zc-services\n", commit);
    fprintf(o, "pos\tid\tpath\trust_file\tlines\tfile_layer\timporters\tcomponent\tflag\tn_package\twaits_package\tn_other_crate\twaits_other_crate\tn_no_row\twaits_no_row\tn_outside\twaits_outside\tready\ttest_cases\texported_names\tfs\tnet\tchild\tdb\n");
    char rpcmd[3][600];
    for (int k = 0; k < 3; k++) {
        int f = find_file(RPC[k]);
        if (f < 0 || files[f].ledger < 0) { fprintf(stderr, "no row for %s\n", RPC[k]); return 2; }
        Row *r = &rows[files[f].ledger];
        long nl; char *s = slurp(files[f].path, &nl);
        long cnt = 0;
        for (long i = 0; i < nl; i++) cnt += s[i] == '\n';
        free(s);
        int waiters = 0; long wl = 0;
        for (int i = 0; i < n; i++) if (holds(q[i].c[12], RPC[k])) { waiters++; wl += atol(q[i].c[4]); }
        Deps D = { 0 };
        deps_of(f, &D);
        Set ot = { 0 }, nor = { 0 };
        for (int i = 0; i < D.n; i++) {
            int g = D.d[i].file;
            if (g == f) continue;
            if (files[g].ledger < 0) set_add(&nor, files[g].path, 1);
            else if (!strcmp(ledger_state(g), "skeleton")) set_add(&ot, files[g].path, 1);
        }
        const char *st = ledger_state(f);
        int skel = !strcmp(st, "skeleton");
        const char *rd = !skel ? "ported" : ot.n || nor.n ? "no" : "yes";
        fprintf(o, "%d\t%s\t%s\t%s\t%ld\t-\t%d\t-\t%s\t0\t", k + 1, r->f[0], RPC[k], r->f[12], cnt, waiters, *r->f[2] ? r->f[2] : "-");
        list_field(o, &ot); list_field(o, &nor);
        fprintf(o, "\t0\t\t%s\t-\t-\t-\t-\t-\t-\n", rd);
        snprintf(rpcmd[k], sizeof rpcmd[k], "| %d | %s | %ld | %s | %d | %ld |", k + 1, r->f[12], cnt, !skel ? "ported" : ot.n || nor.n ? "skeleton, waits" : "skeleton, READY", waiters, wl);
    }
    for (int i = 0; i < n; i++) {
        fprintf(o, "%d", i + 4);
        for (int c = 1; c < NC; c++) fprintf(o, "\t%s", q[i].c[c]);
        fprintf(o, "\n");
    }
    fclose(o);

    FILE *md = out_open(out, "PORT-QUEUE.md");
    fprintf(md, "# The port queue of the services\n\nMade at commit %s (two porting lanes at work in crates/). The queue: lanes/t24/PORT-QUEUE.tsv. Tools, in order: lanes/t24/tools/prep10.c, sheets5.c, queue10.c (commands in lanes/t24/STATUS.md).\n", commit);
    fprintf(md, "The tables lanes/t25/service-files.tsv and service-file-edges.tsv were made before the three credential files had a row: prep10.c adds them in a copy (lanes/t24/rerun-r10/). Module verdicts (wait kind 4) are still those of run 4, judged by names.\n\n");
    fprintf(md, "## Against the queue of run 9\n\n| measure | run 9 | now |\n|---|---|---|\n");
    fprintf(md, "| skeletons | %d | %d |\n| their lines | %ld | %ld |\n| READY files | %d | %d |\n| READY lines | %ld | %ld |\n\n", no, n, olines, lines, oready, ready, orlines, rlines);
    fprintf(md, "- Rows that left the queue (ported): %d, %ld lines, of them READY in run 9: %d.\n", gone, gonel, gone_ready);
    fprintf(md, "- Rows that are new: %d, %ld lines, of them READY: %d.\n", added, addedl, added_ready);
    fprintf(md, "- Old rows that became READY: %d, %ld lines. Old rows that lost READY: %d, %ld lines.\n\n", became, becamel, lost, lostl);
    fprintf(md, "## The files of crates/zc-rpc, first in the queue\n\n| pos | rust file | lines | state | service rows that wait on it directly | their lines |\n|---|---|---|---|---|---|\n");
    for (int k = 0; k < 3; k++) fprintf(md, "%s\n", rpcmd[k]);
    fprintf(md, "\n## What crates/zc-rpc/src/foundation.rs frees\n\nFILES THAT BECOME READY THE MOMENT IT IS PORTED: %d, %ld lines (their only wait is that file). Rows that wait on it at all: %d, %ld lines.\n\n", unl, ul, anyf, fl);
    if (unl) {
        fprintf(md, "| pos | file | lines |\n|---|---|---|\n");
        for (int i = 0; i < n; i++) if (only_foundation(&q[i])) fprintf(md, "| %d | %s | %s |\n", i + 4, q[i].c[2], q[i].c[4]);
    }

    /* the body of sheets5.c's page, without its title and first paragraph */
    static char line[65536];
    snprintf(path, sizeof path, "%s/PORT-QUEUE.md", raw);
    FILE *f = fopen(path, "r");
    if (!f) { perror(path); return 2; }
    int on = 0;
    while (fgets(line, sizeof line, f)) {
        if (!on && !strncmp(line, "- Ledger files", 14)) { on = 1; fprintf(md, "\n## The queue as sheets5.c states it (its positions are those of the .tsv less 3)\n\n"); }
        if (!on) continue;
        const char *dd = "lanes/t24/work/dep-diff.tsv";
        char *h = strstr(line, dd);
        if (h) fprintf(md, "%.*sdep-diff.tsv in the work directory of the run%s", (int)(h - line), line, h + strlen(dd));
        else fputs(line, md);
    }
    fclose(f);
    fclose(md);
    if (!on) { fprintf(stderr, "page body not found\n"); return 2; }

    FILE *rn = out_open(out, "replacement-needs.tsv");
    snprintf(path, sizeof path, "%s/replacement-needs.tsv", raw);
    f = fopen(path, "r");
    if (!f) { perror(path); return 2; }
    for (int c; (c = getc(f)) != EOF;) putc(c, rn);
    fclose(f); fclose(rn);

    printf("run 9: rows %d lines %ld ready %d lines %ld\n", no, olines, oready, orlines);
    printf("now:   rows %d lines %ld ready %d lines %ld\n", n, lines, ready, rlines);
    printf("left %d (ready %d), new %d (ready %d), became ready %d (%ld lines), lost ready %d\n", gone, gone_ready, added, added_ready, became, becamel, lost);
    printf("foundation frees %d files %ld lines; waited on by %d rows %ld lines\n", unl, ul, anyf, fl);
    for (int k = 0; k < 3; k++) printf("%s\n", rpcmd[k]);
    return 0;
}
