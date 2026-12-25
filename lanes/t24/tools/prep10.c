/* Lane t24, run 10: the two tables of lanes/t25 that the queue tool reads, with the
 * zc-services ledger files that got their row after those tables were made. The copies
 * are written to OUT; nothing under lanes/t25 is changed. Also keeps the queue of run 9
 * (OUT/old-queue.tsv, written once, never again).
 *   tcc -Wall -Werror -run prep10.c ORIGINAL LEDGER JQ PORT SERVICE_FILES SERVICE_EDGES OLD_QUEUE OUT */
#define NO_SHEETS_MAIN
#include "sheets5.c"
#include "init10.h"

static void copy_file(const char *from, FILE *o) {
    FILE *f = fopen(from, "r");
    if (!f) { perror(from); exit(2); }
    int c, last = '\n';
    while ((c = getc(f)) != EOF) { putc(c, o); last = c; }
    if (last != '\n') putc('\n', o);
    fclose(f);
}

int main(int argc, char **argv) {
    if (argc != 9) { fprintf(stderr, "usage: ORIGINAL LEDGER JQ PORT SERVICE_FILES SERVICE_EDGES OLD_QUEUE OUT\n"); return 2; }
    const char *out = argv[8];
    char work[PATHN], path[PATHN];
    ensure_dir(out);
    snprintf(work, sizeof work, "%s/work-prep", out);
    init10(argv[1], argv[2], argv[3], argv[4], work);

    snprintf(path, sizeof path, "%s/old-queue.tsv", out);
    FILE *have = fopen(path, "r");
    if (have) fclose(have);
    else { FILE *o = out_open(out, "old-queue.tsv"); copy_file(argv[7], o); fclose(o); }

    load_service_files(argv[5], argv[6]);
    int *isnew = calloc((size_t)nfiles, sizeof *isnew), nnew = 0, nedge = 0, nraised = 0;
    for (int f = 0; f < nfiles; f++) if (is_svc_row(f) && !sf[f].in_svc) { isnew[f] = 1; nnew++; }

    FILE *eo = out_open(out, "service-file-edges.tsv");
    copy_file(argv[6], eo);
    for (int a = 0; a < nfiles; a++) {
        if (!is_svc_row(a)) continue;
        Deps D = { 0 };
        deps_of(a, &D);
        for (int k = 0; k < D.n; k++) {
            int b = D.d[k].file;
            if (b == a || !is_svc_row(b) || !(isnew[a] || isnew[b])) continue;
            int j;
            for (j = 0; j < sf[a].n; j++) if (sf[a].dep[j] == b) break;
            if (j < sf[a].n) continue;
            GROW(sf[a].dep, sf[a].n, sf[a].c);
            sf[a].dep[sf[a].n++] = b;
            fprintf(eo, "%s\t%s\tresolver\t0\t-\t0\t0\n", files[a].path, files[b].path);
            nedge++;
        }
    }
    fclose(eo);

    /* file layer: a new file stands above what it imports; importers of a new or raised file follow */
    int *moved = calloc((size_t)nfiles, sizeof *moved);
    for (int f = 0; f < nfiles; f++) moved[f] = isnew[f];
    int rounds = 0, changed = 1;
    while (changed && rounds++ < 64) {
        changed = 0;
        for (int a = 0; a < nfiles; a++) for (int j = 0; j < sf[a].n; j++) {
            int b = sf[a].dep[j];
            if (!(isnew[a] || moved[b])) continue;
            if (!isnew[a] && !isnew[b] && sf[a].comp == sf[b].comp) continue;
            if (sf[a].layer < sf[b].layer + 1) { sf[a].layer = sf[b].layer + 1; moved[a] = 1; changed = 1; }
        }
    }
    if (changed) { fprintf(stderr, "layers do not settle\n"); return 2; }

    FILE *fo = out_open(out, "service-files.tsv");
    static char line[65536];
    FILE *fi = fopen(argv[5], "r");
    if (!fi) { perror(argv[5]); return 2; }
    for (int first = 1; fgets(line, sizeof line, fi); first = 0) {
        if (first) { fputs(line, fo); continue; }
        static char copy[65536];
        snprintf(copy, sizeof copy, "%s", line);
        char *c[SVC_N];
        cut_tabs(copy, c, SVC_N);
        int x = find_file(c[1]);
        if (x >= 0 && moved[x]) {
            nraised++;
            fprintf(fo, "%s\t%s\t%s\t%s\t%s\t%d\n", c[0], c[1], c[2], c[3], c[4], sf[x].layer);
        } else fputs(line, fo);
    }
    fclose(fi);
    for (int f = 0; f < nfiles; f++) {
        if (!isnew[f]) continue;
        const char *id = rows[files[f].ledger].f[0];
        fprintf(fo, "%s\t%s\t%ld\t%s\t1\t%d\n", id, files[f].path, (long)files[f].lines, id, sf[f].layer);
        printf("new service file %s layer %d\n", files[f].path, sf[f].layer);
    }
    fclose(fo);
    printf("new files %d; edges added %d; old files whose layer rose %d\n", nnew, nedge, nraised);
    return 0;
}
