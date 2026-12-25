/* Lane t24, run 10, deliverable 2: for every file of the original without a ledger row that
 * a service skeleton imports, what it holds up. Writes OUT/NOROW-HOLDS.tsv and .md.
 * The tool states facts of paths and flags; it judges nothing.
 *   tcc -Wall -Werror -run norow10.c ORIGINAL LEDGER JQ PORT PROPOSED WORK OUT COMMIT */
#include <ctype.h>
#define NO_SHEETS_MAIN
#include "sheets5.c"
#include "init10.h"

static const char *WORDS[] = { "bigmodel", "zai", "feishu", "lark", "weixin", "codingPlan", "coding-plan",
                               "conversation-share", "oauth", "official-mcp" };
#define NW ((int)(sizeof WORDS / sizeof *WORDS))
/* substring of the path, letter case ignored */
static void words_of(const char *path, char *out, size_t cap) {
    char low[PATHN], w[64];
    size_t i;
    for (i = 0; path[i] && i < sizeof low - 1; i++) low[i] = (char)tolower((unsigned char)path[i]);
    low[i] = 0;
    out[0] = 0;
    for (int k = 0; k < NW; k++) {
        for (i = 0; WORDS[k][i]; i++) w[i] = (char)tolower((unsigned char)WORDS[k][i]);
        w[i] = 0;
        if (!strstr(low, w)) continue;
        size_t u = strlen(out);
        snprintf(out + u, cap - u, "%s%s", u ? "+" : "", WORDS[k]);
    }
    if (!out[0]) snprintf(out, cap, "-");
}

typedef struct {
    int f, direct, indirect, sole, proposed, zai_importers, importers;
    long direct_l, indirect_l, sole_l;
    char words[96];
    Set own;
} NR;
static int cmpnr(const void *a, const void *b) {
    const NR *x = a, *y = b;
    int bx = strcmp(x->words, "-") != 0, by = strcmp(y->words, "-") != 0;
    if (bx != by) return bx - by;
    long p = x->direct_l + x->indirect_l, q = y->direct_l + y->indirect_l;
    if (p != q) return p < q ? 1 : -1;
    if (x->sole_l != y->sole_l) return x->sole_l < y->sole_l ? 1 : -1;
    return strcmp(files[x->f].path, files[y->f].path);
}

int main(int argc, char **argv) {
    if (argc != 9) { fprintf(stderr, "usage: ORIGINAL LEDGER JQ PORT PROPOSED WORK OUT COMMIT\n"); return 2; }
    const char *out = argv[7], *commit = argv[8];
    init10(argv[1], argv[2], argv[3], argv[4], argv[6]);

    int *skel = calloc((size_t)nfiles, sizeof *skel), *svc = calloc((size_t)nfiles, sizeof *svc), nsvc = 0;
    Deps *D = calloc((size_t)nfiles, sizeof *D);
    long svc_l = 0;
    for (int f = 0; f < nfiles; f++) {
        if (files[f].ledger < 0) continue;
        deps_of(f, &D[f]);
        skel[f] = !strcmp(ledger_state(f), "skeleton");
        svc[f] = skel[f] && is_svc_row(f);
        if (svc[f]) { nsvc++; svc_l += files[f].lines; }
    }

    /* the no-row files that a service skeleton imports */
    int *at = malloc((size_t)nfiles * sizeof *at);
    for (int f = 0; f < nfiles; f++) at[f] = -1;
    NR *nr = NULL; int n = 0, c = 0;
    for (int s = 0; s < nfiles; s++) {
        if (!svc[s]) continue;
        for (int k = 0; k < D[s].n; k++) {
            int g = D[s].d[k].file;
            if (g == s || files[g].ledger >= 0 || at[g] >= 0) continue;
            GROW(nr, n, c);
            memset(&nr[n], 0, sizeof *nr);
            nr[n].f = g; at[g] = n++;
        }
    }

    /* per no-row file: the skeletons that reach it through skeletons */
    char *reach = calloc((size_t)n * (size_t)nfiles + 1, 1), *direct = calloc((size_t)n * (size_t)nfiles + 1, 1);
    int *cnt = calloc((size_t)nfiles, sizeof *cnt);
    for (int i = 0; i < n; i++) {
        char *R = reach + (size_t)i * (size_t)nfiles, *Dr = direct + (size_t)i * (size_t)nfiles;
        for (int s = 0; s < nfiles; s++) if (skel[s])
            for (int k = 0; k < D[s].n; k++) if (D[s].d[k].file == nr[i].f) { R[s] = Dr[s] = 1; break; }
        for (int again = 1; again;) {
            again = 0;
            for (int s = 0; s < nfiles; s++) {
                if (!skel[s] || R[s]) continue;
                for (int k = 0; k < D[s].n; k++) {
                    int g = D[s].d[k].file;
                    if (g != s && skel[g] && R[g]) { R[s] = 1; again = 1; break; }
                }
            }
        }
        for (int s = 0; s < nfiles; s++) if (svc[s] && R[s]) {
            cnt[s]++;
            if (Dr[s]) { nr[i].direct++; nr[i].direct_l += files[s].lines; }
            else { nr[i].indirect++; nr[i].indirect_l += files[s].lines; }
        }
    }
    int any = 0; long any_l = 0;
    for (int s = 0; s < nfiles; s++) if (svc[s] && cnt[s]) { any++; any_l += files[s].lines; }

    /* proposed rows of the other measuring lane */
    char *prop = calloc((size_t)nfiles, 1);
    FILE *pf_ = fopen(argv[5], "r");
    if (!pf_) { perror(argv[5]); return 2; }
    static char line[65536];
    int nprop = 0, nprop_row = 0, nprop_other = 0;
    while (fgets(line, sizeof line, pf_)) {
        char *col[32];
        int m = cut_tabs(line, col, 32);
        for (int k = 0; k < m; k++) {
            int f = find_file(col[k]);
            if (f < 0) continue;
            prop[f] = 1; nprop++;
            if (files[f].ledger >= 0) nprop_row++;
            else if (at[f] < 0) nprop_other++;
            break;
        }
    }
    fclose(pf_);

    for (int i = 0; i < n; i++) {
        NR *x = &nr[i];
        char *R = reach + (size_t)i * (size_t)nfiles;
        x->proposed = prop[x->f];
        words_of(files[x->f].path, x->words, sizeof x->words);
        for (int s = 0; s < nfiles; s++) if (svc[s] && R[s] && cnt[s] == 1) { x->sole++; x->sole_l += files[s].lines; }
        for (int s = 0; s < nfiles; s++) {
            if (files[s].ledger < 0 || s == x->f) continue;
            for (int k = 0; k < D[s].n; k++) if (D[s].d[k].file == x->f) {
                x->importers++;
                if (strstr(rows[files[s].ledger].f[2], "zai?")) x->zai_importers++;
                break;
            }
        }
        Deps own = { 0 };
        deps_of(x->f, &own);
        for (int k = 0; k < own.n; k++) {
            int g = own.d[k].file;
            if (g != x->f && files[g].ledger < 0) set_add(&x->own, files[g].path, 1);
        }
        set_sort(&x->own);
    }
    qsort(nr, (size_t)n, sizeof *nr, cmpnr);

    FILE *o = out_open(out, "NOROW-HOLDS.tsv");
    fprintf(o, "# made at commit %s by lanes/t24/tools/norow10.c\n", commit);
    fprintf(o, "rank\tpath\tlines\tdirect_svc\tdirect_svc_lines\tindirect_svc\tindirect_svc_lines\theld_svc\theld_svc_lines\tsole_svc\tsole_svc_lines\tban_word_in_path\tledger_importers\timporters_flagged_zai\tin_t25_proposed\tn_own_no_row\town_no_row\n");
    int nban = 0, nzai = 0, nprop_in = 0;
    for (int i = 0; i < n; i++) {
        NR *x = &nr[i];
        fprintf(o, "%d\t%s\t%ld\t%d\t%ld\t%d\t%ld\t%d\t%ld\t%d\t%ld\t%s\t%d\t%d\t%s\t%d\t", i + 1, files[x->f].path, (long)files[x->f].lines,
                x->direct, x->direct_l, x->indirect, x->indirect_l, x->direct + x->indirect, x->direct_l + x->indirect_l,
                x->sole, x->sole_l, x->words, x->importers, x->zai_importers, x->proposed ? "yes" : "no", x->own.n);
        for (int k = 0; k < x->own.n; k++) fprintf(o, "%s%s", k ? "; " : "", x->own.e[k].s);
        fprintf(o, "\n");
        nban += strcmp(x->words, "-") != 0; nzai += x->zai_importers > 0; nprop_in += x->proposed;
    }
    fclose(o);

    FILE *md = out_open(out, "NOROW-HOLDS.md");
    fprintf(md, "# Files of the original without a ledger row, and what each holds up\n\nMade at commit %s by lanes/t24/tools/norow10.c (command in lanes/t24/STATUS.md). The table: lanes/t24/NOROW-HOLDS.tsv. This page judges nothing: it gives numbers for a decision.\n\n", commit);
    /* the three that free the most (sole lines), among paths without a ban word */
    int used[3] = { -1, -1, -1 };
    for (int t = 0; t < 3; t++) {
        int best = -1;
        for (int i = 0; i < n; i++) {
            if (strcmp(nr[i].words, "-") || i == used[0] || i == used[1]) continue;
            if (best < 0 || nr[i].sole_l > nr[best].sole_l) best = i;
        }
        used[t] = best;
    }
    if (used[2] < 0 || n < 3) { fprintf(stderr, "fewer than three files without a ban word\n"); return 2; }
    fprintf(md, "MOST LINES FREED by one row alone (paths without a ban word): ");
    for (int t = 0; t < 3; t++) fprintf(md, "%s%s (%ld lines)", t ? ", " : "", files[nr[used[t]].f].path, nr[used[t]].sole_l);
    fprintf(md, ".\nMOST LINES HELD UP (waiting on it, not freed by it alone): ");
    for (int t = 0; t < 3; t++) fprintf(md, "%s%s (%ld lines)", t ? ", " : "", files[nr[t].f].path, nr[t].direct_l + nr[t].indirect_l);
    fprintf(md, ".\n\n## The three rows that would free the most lines (paths without a ban word)\n\n\"Free\" here: service skeletons whose ONLY file without a row, direct or through other skeletons, is this one; its row removes their last wait of this kind (they may still wait on skeletons or modules).\n\n| file | own lines | files freed | lines freed | files held up | lines held up |\n|---|---|---|---|---|---|\n");
    for (int t = 0; t < 3; t++) {
        NR *x = &nr[used[t]];
        fprintf(md, "| %s | %ld | %d | %ld | %d | %ld |\n", files[x->f].path, (long)files[x->f].lines, x->sole, x->sole_l, x->direct + x->indirect, x->direct_l + x->indirect_l);
    }
    fprintf(md, "\n## Sums\n\n- Files without a row that a service skeleton imports: %d; with a ban word in the path: %d; imported by a ledger file flagged zai?: %d.\n", n, nban, nzai);
    fprintf(md, "- Service skeletons: %d, %ld lines. Of them %d, %ld lines, reach at least one of these files (direct or through skeletons).\n", nsvc, svc_l, any, any_l);
    fprintf(md, "- lanes/t25/proposed-rows-norow.tsv: %d paths found in it, %d of them have a row now, %d are not imported by any service skeleton, %d are in this table; %d files of this table are not in it.\n", nprop, nprop_row, nprop_other, nprop_in, n - nprop_in);
    fprintf(md, "- Held up = direct + indirect service skeletons. One skeleton that reaches several files counts in each row, so the columns do not add up.\n\n");
    fprintf(md, "## All, by lines held up, files without a ban word first\n\n| rank | file | lines | direct | indirect | held lines | freed lines | ban word | zai? importers | own no-row imports |\n|---|---|---|---|---|---|---|---|---|---|\n");
    for (int i = 0; i < n; i++) {
        NR *x = &nr[i];
        fprintf(md, "| %d | %s | %ld | %d | %d | %ld | %ld | %s | %d | %d |\n", i + 1, files[x->f].path, (long)files[x->f].lines, x->direct, x->indirect,
                x->direct_l + x->indirect_l, x->sole_l, x->words, x->zai_importers, x->own.n);
    }
    fprintf(md, "\n## Rules of the tool\n\n- Imports: the tool's own resolver, followed through re-exports to the file that declares the name; type imports count. An index file that only re-exports therefore does not appear.\n- Indirect: a service skeleton that reaches the file over a chain of skeletons of any crate; a ported file ends a chain.\n- Ban word: substring of the path, letter case ignored, of: ");
    for (int k = 0; k < NW; k++) fprintf(md, "%s%s", k ? ", " : "", WORDS[k]);
    fprintf(md, ". It is a fact of the path and no statement that the file is banned.\n- zai? importers: ledger files of any crate that import the file and carry the flag zai? in the ledger.\n");
    fclose(md);
    printf("no-row files %d; ban word %d; zai-flagged importers %d; svc skeletons %d; reaching %d (%ld lines); proposed %d (row now %d, not imported %d, here %d)\n",
           n, nban, nzai, nsvc, any, any_l, nprop, nprop_row, nprop_other, nprop_in);
    return 0;
}
