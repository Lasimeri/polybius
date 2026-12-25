/* Deliverable 4, the names: the 10 largest SCREEN files of four areas and the
 * files of the port's terminal interface, each with its exported names, and for
 * each screen the five terminal files that share the most words with it.
 *   tcc -Wall -Werror -run names.c ROOT PKG_JQ LEDGER_TSV GUI_TSV OUT_DIR
 * Writes OUT_DIR/overlap-screens.tsv and overlap-tui.tsv.
 * A word is a camel or dash part of the file name or of an exported name; a
 * shared word counts 1 / (number of terminal files that hold it). */
#include "census_lib.h"

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

#define TUI "apps/zcode-cli/packages/tui/"
typedef struct { char w[128][24]; int n; } Words;
typedef struct { int file, row; Words w; } T;
static T tu[256]; static int nt;

static void add_word(Words *s, const char *w, size_t n) {
    char b[24];
    if (n < 3 || n >= sizeof b) return;
    for (size_t i = 0; i < n; i++) b[i] = (char)tolower((unsigned char)w[i]);
    b[n] = 0;
    static const char *STOP[] = { "the", "use", "get", "props", "for", "tsx", "with", "from", "and", "component", "default", "app", "tui", "zcode", "type", "set" };
    for (int i = 0; i < 16; i++) if (!strcmp(b, STOP[i])) return;
    for (int i = 0; i < s->n; i++) if (!strcmp(s->w[i], b)) return;
    if (s->n < 128) strcpy(s->w[s->n++], b);
}
static void split_words(Words *s, const char *name, size_t len) {
    size_t st = 0;
    for (size_t i = 1; i <= len; i++) {
        int cut = i == len || name[i] == '-' || name[i] == '_' || name[i] == '.'
            || (isupper((unsigned char)name[i]) && islower((unsigned char)name[i - 1]));
        if (!cut) continue;
        add_word(s, name + st, i - st);
        st = i + (i < len && (name[i] == '-' || name[i] == '_' || name[i] == '.'));
    }
}
static void words_of(int f, Words *w, char *names, size_t cap) {
    const char *b = strrchr(files[f].path, '/');
    b = b ? b + 1 : files[f].path;
    w->n = 0;
    split_words(w, b, (size_t)(strrchr(b, '.') - b));
    size_t used = 0;
    names[0] = 0;
    for (int k = 0; k < syms[f].nx; k++) {
        const char *n = syms[f].x[k].name;
        if (!strcmp(n, "*") || !strcmp(n, "default")) continue;
        split_words(w, n, strlen(n));
        if (used + strlen(n) + 2 < cap) used += (size_t)snprintf(names + used, cap - used, "%s%s", used ? "," : "", n);
    }
    if (!used) snprintf(names, cap, "-");
}

typedef struct { char area[32]; int file; long lines; } S;
static S sc[4096]; static int ns;
static int cmps(const void *a, const void *b) {
    const S *x = a, *y = b;
    int c = strcmp(x->area, y->area);
    return c ? c : (int)(y->lines - x->lines);
}

int main(int argc, char **argv) {
    if (argc != 6) { fprintf(stderr, "usage: ROOT PKG_JQ LEDGER GUI OUT_DIR\n"); return 2; }
    root = argv[1];
    const char *out = argv[5];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[3]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    static char names[2000];
    FILE *o = out_open(out, "overlap-tui.tsv");
    fprintf(o, "ts_path\tlines\trust_path\texports\n");
    for (int i = 0; i < nrows; i++) {
        if (!starts(rows[i].f[11], TUI)) continue;
        int f = find_file(rows[i].f[11]);
        if (f < 0 || nt == 256) continue;
        tu[nt].file = f; tu[nt].row = i;
        words_of(f, &tu[nt].w, names, sizeof names);
        fprintf(o, "%s\t%s\t%s\t%s\n", files[f].path + strlen(TUI), rows[i].f[4], rows[i].f[12], names);
        nt++;
    }
    fclose(o);

    static char line[65536];
    FILE *g = fopen(argv[4], "r");
    if (!g) { perror(argv[4]); return 2; }
    for (int first = 1; fgets(line, sizeof line, g); first = 0) {
        if (first) continue;
        char *c[23] = { 0 }, *s = line;
        line[strcspn(line, "\n")] = 0;
        for (int i = 0; i < 23 && s; i++) { c[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!c[18] || strcmp(c[17], "SCREEN")) continue;
        if (strcmp(c[18], "Chat") && strcmp(c[18], "Composer") && strcmp(c[18], "Dialogs") && strcmp(c[18], "Tool calls")) continue;
        int f = find_file(c[1]);
        if (f < 0 || ns == 4096) continue;
        snprintf(sc[ns].area, 32, "%s", c[18]);
        sc[ns].file = f; sc[ns].lines = atol(c[2]);
        ns++;
    }
    fclose(g);
    qsort(sc, (size_t)ns, sizeof *sc, cmps);
    o = out_open(out, "overlap-screens.tsv");
    fprintf(o, "area\tfile\tlines\texports\tcandidates\n");
    int in = 0, total = 0;
    for (int i = 0; i < ns; i++) {
        in = i && !strcmp(sc[i].area, sc[i - 1].area) ? in + 1 : 0;
        if (in >= 10) continue;
        static Words w;
        words_of(sc[i].file, &w, names, sizeof names);
        double score[256] = { 0 };
        for (int a = 0; a < w.n; a++) {
            int df = 0;
            static int has[256];
            for (int t = 0; t < nt; t++) { has[t] = 0; for (int b = 0; b < tu[t].w.n; b++) if (!strcmp(tu[t].w.w[b], w.w[a])) has[t] = 1; df += has[t]; }
            for (int t = 0; t < nt; t++) if (has[t]) score[t] += 1.0 / df;
        }
        fprintf(o, "%s\t%s\t%ld\t%s\t", sc[i].area, files[sc[i].file].path, sc[i].lines, names);
        for (int k = 0; k < 5; k++) {
            int best = -1;
            for (int t = 0; t < nt; t++) if (score[t] > 0 && (best < 0 || score[t] > score[best])) best = t;
            if (best < 0) break;
            fprintf(o, "%s%s:%.2f", k ? "," : "", files[tu[best].file].path + strlen(TUI), score[best]);
            score[best] = 0;
        }
        fputc('\n', o);
        total++;
    }
    fclose(o);
    printf("terminal files %d, screen files of the four areas %d, rows written %d\n", nt, ns, total);
    return 0;
}
