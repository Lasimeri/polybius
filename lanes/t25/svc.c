/* Which services the GUI files use and how large their directories are.
 * A file USES a service when its code (comments and strings left out by the
 * lexer of census_lib.h) holds: a field name of IServiceAccessor
 * (services.gitService, const { gitService } = ...), the contract type of such a
 * field, a hook use<Field>[View], or an imported I...Service type of
 * packages/services.
 *   tcc -Wall -Werror -run svc.c ROOT PKG_JQ GUI_TSV CENSUS_TSV LEDGER_TSV OUT_DIR
 * Writes OUT_DIR/service-use.tsv and service-dirs.tsv (one row per directory of
 * packages/services/src) and service-names.tsv. */
#include "census_lib.h"
#include <strings.h>

static void rec_call(int from, const char *spec, char kind, int t) { (void)from; (void)spec; (void)kind; (void)t; }

#define ACC "packages/services/src/accessor.ts"
#define SRC "packages/services/src/"

typedef struct { char name[96], field[96], dir[96]; int in_acc; } Svc;
static Svc sv[256]; static int nsv;

static void dir_of(const char *p, char *out) {
    out[0] = 0;
    if (!starts(p, SRC)) return;
    const char *r = p + strlen(SRC), *s = strchr(r, '/');
    if (s) snprintf(out, 96, "%.*s", (int)(s - r), r);
    else snprintf(out, 96, "(root)");
}

static int by_type(const char *n) { for (int i = 0; i < nsv; i++) if (!strcmp(sv[i].name, n)) return i; return -1; }

/* the file that declares name, seen from file f's imports */
static int declared(int f, const char *local) {
    for (int j = 0; j < syms[f].ni; j++) {
        Imp *m = &syms[f].i[j];
        if (strcmp(m->local, local)) continue;
        int hops[64], nh = 0;
        Found r;
        if (!strcmp(m->name, "*") || !find_name(m->target, m->name, 0, hops, &nh, &r)) return -1;
        return r.file;
    }
    return -1;
}

static int new_svc(const char *name, const char *field, int file, int in_acc) {
    if (nsv == 256) { fprintf(stderr, "too many services\n"); exit(2); }
    Svc *s = &sv[nsv];
    snprintf(s->name, sizeof s->name, "%s", name);
    snprintf(s->field, sizeof s->field, "%s", field);
    s->dir[0] = 0;
    if (file >= 0) dir_of(files[file].path, s->dir);
    s->in_acc = in_acc;
    return nsv++;
}

int main(int argc, char **argv) {
    if (argc != 7) { fprintf(stderr, "usage: ROOT PKG_JQ GUI CENSUS LEDGER OUT_DIR\n"); return 2; }
    root = argv[1];
    const char *out = argv[6];
    excluded_f = out_open(out, "needs-excluded.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    load_packages(argv[2]);
    load_ledger(argv[5]);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    unres = out_open(out, "needs-unres.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);

    /* the accessor's fields: readonly NAME?: Type; */
    int acc = find_file(ACC);
    if (acc < 0) { fprintf(stderr, "no accessor\n"); return 2; }
    char *src = slurp(ACC, NULL);
    lex(src);
    free(src);
    for (int i = 0; i + 3 < ntk; i++) {
        if (!is(i, "readonly")) continue;
        int j = i + 2;
        if (is(j, "?")) j++;
        if (!is(j, ":")) continue;
        const char *type = tk[j + 1].s;
        new_svc(type, tk[i + 1].s, declared(acc, type), 1);
    }
    int nfields = nsv;

    static char line[65536];
    FILE *g = fopen(argv[3], "r");
    if (!g) { perror(argv[3]); return 2; }
    FILE *u = out_open(out, "service-use.tsv");
    fprintf(u, "area\tclass\tfile\tservice\tfield\thow\n");
    long nfile = 0, nuse = 0, nmiss = 0;
    int first = 1;
    while (fgets(line, sizeof line, g)) {
        if (first) { first = 0; continue; }
        line[strcspn(line, "\n")] = 0;
        char *c[23] = { 0 }, *s = line;
        for (int i = 0; i < 23 && s; i++) { c[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!c[18] || (strcmp(c[17], "SCREEN") && strcmp(c[17], "LOGIC") && strcmp(c[17], "ACCOUNT-TIED"))) continue;
        int f = find_file(c[1]);
        if (f < 0) continue;
        nfile++;
        static int how[256];
        memset(how, 0, sizeof how);
        src = slurp(files[f].path, NULL);
        lex(src);
        for (int i = 0; i < ntk; i++) {
            if (tk[i].t != 'i') continue;
            const char *n = tk[i].s;
            for (int k = 0; k < nsv; k++) {
                if (sv[k].in_acc && !strcmp(n, sv[k].field)) how[k] |= 1;
                if (!strcmp(n, sv[k].name)) how[k] |= 2;
            }
            if (starts(n, "use") && isupper((unsigned char)n[3]) && strstr(n, "Service")) {
                char h[96];
                snprintf(h, sizeof h, "%s", n + 3);
                if (ends(h, "View")) h[strlen(h) - 4] = 0;
                for (int k = 0; k < nfields; k++) if (!strcasecmp(h, sv[k].field)) how[k] |= 4;
            }
        }
        /* contracts that are not fields of the accessor */
        for (int j = 0; j < syms[f].ni; j++) {
            const char *n = syms[f].i[j].name;
            if (n[0] != 'I' || !isupper((unsigned char)n[1]) || !ends(n, "Service") || by_type(n) >= 0) continue;
            int t = declared(f, syms[f].i[j].local);
            if (t < 0 || !starts(files[t].path, SRC)) continue;
            how[new_svc(n, "-", t, 0)] |= 2;
        }
        /* control: the raw text holds .field and the lexer saw no use of it */
        for (int k = 0; k < nfields; k++) {
            if (how[k]) continue;
            char pat[100];
            snprintf(pat, sizeof pat, ".%s", sv[k].field);
            for (const char *p = src; (p = strstr(p, pat)); p++) {
                char a = p[strlen(pat)];
                if (!isalnum((unsigned char)a) && a != '_' && a != '.') { nmiss++; fprintf(stderr, "raw only\t%s\t%s\n", files[f].path, sv[k].field); break; }
            }
        }
        free(src);
        for (int k = 0; k < nsv; k++) if (how[k]) {
            fprintf(u, "%s\t%s\t%s\t%s\t%s\t%s%s%s\n", c[18], c[17], files[f].path, sv[k].name, sv[k].field,
                    how[k] & 1 ? "field " : "", how[k] & 2 ? "type " : "", how[k] & 4 ? "hook" : "");
            nuse++;
        }
    }
    fclose(g);
    fclose(u);

    FILE *nm = out_open(out, "service-names.tsv");
    fprintf(nm, "service\tfield\tdirectory\n");
    long nodir = 0;
    for (int k = 0; k < nsv; k++) {
        fprintf(nm, "%s\t%s\t%s\n", sv[k].name, sv[k].field, sv[k].dir[0] ? sv[k].dir : "-");
        if (!sv[k].dir[0]) nodir++;
    }
    fclose(nm);

    /* the census per directory of packages/services/src */
    typedef struct { char d[96]; long files, lines, led, ledl, ban, banl; } Dir;
    static Dir d[256]; int nd = 0;
    g = fopen(argv[4], "r");
    if (!g) { perror(argv[4]); return 2; }
    first = 1;
    while (fgets(line, sizeof line, g)) {
        if (first) { first = 0; continue; }
        line[strcspn(line, "\n")] = 0;
        char *c[7] = { 0 }, *s = line;
        for (int i = 0; i < 7 && s; i++) { c[i] = s; s = strchr(s, '\t'); if (s) *s++ = 0; }
        if (!c[5] || !starts(c[1], SRC) || !strcmp(c[3], "test") || !strcmp(c[3], "fixture")) continue;
        char dn[96];
        dir_of(c[1], dn);
        int k;
        for (k = 0; k < nd; k++) if (!strcmp(d[k].d, dn)) break;
        if (k == nd) { if (nd == 256) return 2; snprintf(d[nd].d, 96, "%s", dn); nd++; }
        long l = atol(c[2]);
        d[k].files++; d[k].lines += l;
        if (*c[5]) { d[k].led++; d[k].ledl += l; }
        if (path_banned(c[1])) { d[k].ban++; d[k].banl += l; }
    }
    fclose(g);
    FILE *df = out_open(out, "service-dirs.tsv");
    fprintf(df, "directory\tfiles\tlines\tledger_files\tledger_lines\tbanned_files\tbanned_lines\n");
    for (int k = 0; k < nd; k++) fprintf(df, "%s\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\n", d[k].d, d[k].files, d[k].lines, d[k].led, d[k].ledl, d[k].ban, d[k].banl);
    fclose(df);
    printf("accessor fields %d, contracts outside the accessor %d, GUI files scanned %ld, uses %ld\n", nfields, nsv - nfields, nfile, nuse);
    printf("service names with no directory %ld of %d; directories %d; files with .field in raw text and no lexed use %ld\n", nodir, nsv, nd, nmiss);
    return 0;
}
