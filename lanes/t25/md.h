/* md.h (lane t25, run 8): OPEN-REGISTER.md.
 * A NAMED FILE is resolved to a ledger row: a .rs name against the Rust path, any other against the
 * original's path, by whole last parts (`a/b.ts` matches `.../a/b.ts`). Several rows: the one whose
 * path shares the longest beginning with the waiting file's, if it is one alone, else `several rows`.
 * A step, stage, batch, wave or crate name stands as written.
 * A SKELETON is a Rust file of one line. THE LANE LIST: the first of t26, t23, t18 (newest first) whose
 * list holds the Rust file as a whole line (asked with grep -qxF for that one path), else `no lane`.
 * THE OWNER GROUP of a sentence: its first ruling or decision id (R-X-n, Dn.n, `decision On`,
 * `BRIEF-n`), else `ban` (ban, banned), else `by decision`, else `coordinator, no id`, else `owner`. */

typedef struct { char key[200]; int f; int nfile, nsent; int last; int *waiter; int nw, cw; } Grp;
static Grp G[600];
static int ng;

static int common_len(const char *a, const char *b) { int n = 0; while (a[n] && a[n] == b[n]) n++; return n; }

/* index of the ledger file a name stands for; -1 no row, -2 several */
static int resolve(const char *name, const File *from) {
    size_t l = strlen(name);
    int rs = l > 3 && !strcmp(name + l - 3, ".rs");
    int ts = 0;
    static const char *const T[] = { ".ts", ".tsx", ".js", ".mjs", ".cjs", 0 };
    for (int i = 0; T[i]; i++) if (l > strlen(T[i]) && !strcmp(name + l - strlen(T[i]), T[i])) ts = 1;
    if (!rs && !ts) return -1;
    int best = -1, bl = -1, ties = 0;
    for (int k = 0; k < nfiles; k++) {
        const char *p = rs ? files[k].rust : files[k].ts;
        size_t pl = strlen(p);
        if (pl < l || strcmp(p + pl - l, name) || (pl > l && p[pl - l - 1] != '/')) continue;
        int c = common_len(p, rs ? from->rust : from->ts);
        if (c > bl) { best = k; bl = c; ties = 0; } else if (c == bl) ties++;
    }
    return ties ? -2 : best;
}

static const char *lane_of(const char *lists, const char *rust) {
    static const char *const L[] = { "t26", "t23", "t18" };
    for (int i = 0; i < 3; i++) {
        char cmd[1024];
        if (strchr(rust, '\'')) die("quote in a path: ", rust);
        snprintf(cmd, sizeof cmd, "grep -qxF -- '%s' '%s/%s.files'", rust, lists, L[i]);
        int r = system(cmd);
        if (r == 0) return L[i];
        if (r != 256) die("grep failed: ", cmd);
    }
    return "no lane";
}

static void owner_key(const char *t, char *out, size_t cap) {
    for (const char *p = t; *p; p++) {
        const char *s = 0, *q = p;
        if (p != t && wordc((unsigned char)p[-1])) continue;
        if (!strncmp(p, "R-", 2) && isupper((unsigned char)p[2])) {
            q = p + 2;
            while (isupper((unsigned char)*q) || isdigit((unsigned char)*q) || (*q == '-' && isalnum((unsigned char)q[1]))) q++;
            if (isdigit((unsigned char)q[-1])) s = p;
        } else if (*p == 'D' && isdigit((unsigned char)p[1])) {
            q = p + 1;
            while (isdigit((unsigned char)*q) || (*q == '.' && isdigit((unsigned char)q[1]))) q++;
            if (memchr(p, '.', q - p)) s = p;
        } else if (!strncmp(p, "decision O", 10) && isdigit((unsigned char)p[10])) {
            q = p + 10;
            while (isdigit((unsigned char)*q)) q++;
            s = p;
        } else if (!strncmp(p, "BRIEF-", 6) && isdigit((unsigned char)p[6])) {
            q = p + 6;
            while (isdigit((unsigned char)*q)) q++;
            s = p;
        }
        if (s) { snprintf(out, cap, "%.*s", (int)(q - s), s); return; }
    }
    const char *k = hw(t, "banned") || hw(t, "ban") || hw(t, "the owner bans") ? "ban" : hw(t, "by decision") ? "by decision"
        : has_word(t, "coordinator's", 0, 0) ? "coordinator, no id" : "owner";
    snprintf(out, cap, "%s", k);
}

static Grp *group(const char *key, int f) {
    int i = 0;
    while (i < ng && strcmp(G[i].key, key)) i++;
    if (i == ng) {
        if (ng == 600) die("too many groups", "");
        snprintf(G[ng].key, sizeof G[ng].key, "%s", key);
        G[ng].f = f; G[ng].last = -1; ng++;
    }
    return &G[i];
}

static void group_add(Grp *g, int sent) {
    if (g->nw == g->cw) { g->cw = g->cw * 2 + 8; g->waiter = realloc(g->waiter, g->cw * sizeof(int)); }
    g->waiter[g->nw++] = sent;
    g->nsent++;
    if (g->last != S[sent].f) { g->nfile++; g->last = S[sent].f; }
}

static int by_waiting(const void *a, const void *b) {
    const Grp *x = a, *y = b;
    if (x->nfile != y->nfile) return y->nfile - x->nfile;
    if (x->nsent != y->nsent) return y->nsent - x->nsent;
    return strcmp(x->key, y->key);
}

static const char *const KN[] = { "WAITS_ON_FILE", "WAITS_ON_OWNER", "NOT_PORTED", "READ_NOT_PROBED", "DEVIATION", "OTHER_SYSTEM", "OTHER" };
#define NK 7

static void cell_line(FILE *o, const Sent *s, int full) {
    fputs("- ", o);
    put_text(o, files[s->f].rust, 0);
    fprintf(o, ":%d: ", s->line);
    put_text(o, s->text, full ? 0 : 160);
    fputc('\n', o);
}

static void write_md(const char *dir, const char *lists, const char *commit, char **kinds, char **targets) {
    char path[1024];
    snprintf(path, sizeof path, "%s/OPEN-REGISTER.md", dir);
    FILE *o = fopen(path, "w");
    if (!o) die("cannot write ", path);
    fprintf(o, "# THE REGISTER: what the port's own file headers say is open\n\n");
    fprintf(o, "Written by lanes/t25/register.c (rules: heads of sentences.h, kinds.h, md.h); state of crates/ at %s.\n", commit);
    fprintf(o, "Table with every sentence: lanes/t25/OPEN-REGISTER.tsv. Kinds are assigned BY RULE; the check of 30 rows\n");
    fprintf(o, "(open-check.tsv) found the sentence cut right in 30 and the kind right in 28, before the rule was repaired.\n");
    fprintf(o, "A module path with two colons is written with a slash in its place. A character above U+007E is written \\u{X}.\n");
    fprintf(o, "A header sentence is what a lane wrote at some time: it can be out of date.\n");

    int *kk = calloc(ns, sizeof(int));
    char **crate = calloc(64, sizeof *crate);
    int nc = 0, *fc = calloc(nfiles, sizeof(int));
    for (int i = 0; i < ns; i++) {
        for (kk[i] = 0; kk[i] < NK && strcmp(KN[kk[i]], kinds[i]); kk[i]++) ;
        if (kk[i] == NK) die("unknown kind ", kinds[i]);
        int c = 0;
        while (c < nc && strcmp(crate[c], files[S[i].f].crate)) c++;
        if (c == nc) crate[nc++] = files[S[i].f].crate;
        fc[S[i].f] |= 1 << kk[i];
    }
    for (int i = 1; i < nc; i++)
        for (int j = i; j && strcmp(crate[j - 1], crate[j]) > 0; j--) { char *t = crate[j]; crate[j] = crate[j - 1]; crate[j - 1] = t; }

    for (int files_table = 0; files_table < 2; files_table++) {
        fprintf(o, "\n## Sums by crate and kind: %s\n\n| crate |", files_table ? "files (a file stands under each kind it has; `all` counts it once)" : "sentences");
        for (int k = 0; k < NK; k++) fprintf(o, " %s |", KN[k]);
        fprintf(o, " all |\n|---|");
        for (int k = 0; k <= NK; k++) fprintf(o, "---|");
        fputc('\n', o);
        for (int c = 0; c <= nc; c++) {
            int n[NK + 1] = { 0 };
            if (files_table) {
                for (int f = 0; f < nfiles; f++) {
                    if (!fc[f] || (c < nc && strcmp(files[f].crate, crate[c]))) continue;
                    for (int k = 0; k < NK; k++) n[k] += fc[f] >> k & 1;
                    n[NK]++;
                }
            } else {
                for (int i = 0; i < ns; i++)
                    if (c == nc || !strcmp(files[S[i].f].crate, crate[c])) { n[kk[i]]++; n[NK]++; }
            }
            fprintf(o, "| %s |", c < nc ? crate[c] : "ALL");
            for (int k = 0; k <= NK; k++) fprintf(o, " %d |", n[k]);
            fputc('\n', o);
        }
    }

    /* waiting */
    ng = 0;
    int unnamed = 0;
    for (int i = 0; i < ns; i++) {
        if (kk[i] != 0) continue;
        char tg[2048];
        snprintf(tg, sizeof tg, "%s", targets[i]);
        int any_ = 0;
        for (char *p = tg; p && *p;) {
            char *e = strstr(p, "; ");
            if (e) *e = 0;
            int k = resolve(p, &files[S[i].f]);
            char key[200];
            if (k >= 0) snprintf(key, sizeof key, "%s", files[k].rust);
            else snprintf(key, sizeof key, "%s%s", p, k == -2 ? " (several rows)" : "");
            if (k < 0 || k != S[i].f) { group_add(group(key, k), i); any_ = 1; }
            p = e ? e + 2 : 0;
        }
        if (!any_) unnamed++;
    }
    qsort(G, ng, sizeof G[0], by_waiting);
    int skel = 0, ported = 0, other = 0;
    for (int g = 0; g < ng; g++) { if (G[g].f < 0) other++; else if (files[G[g].f].lines <= 1) skel++; else ported++; }
    fprintf(o, "\n## Files that wait, by what they wait on\n\n");
    fprintf(o, "%d names: %d resolve to a skeleton, %d to a Rust file of more than one line (there the sentence may be out of date,\n", ng, skel, ported);
    fprintf(o, "or names a part that file still lacks), %d to no one ledger row. %d waiting sentences named only themselves.\n", other, unnamed);
    fprintf(o, "A sentence that names several files stands under each. The last column counts the sentences of kind NOT_PORTED or\n");
    fprintf(o, "WAITS_ON_FILE in the named file's OWN header: 0 beside a file of many lines is a hint that the waiting sentence is stale\n");
    fprintf(o, "(a hint only: nothing is read or probed).\n\n| waiting files | sentences | waits on | Rust lines today | lane list | open in its own header |\n|---|---|---|---|---|---|\n");
    for (int g = 0; g < ng; g++) {
        fprintf(o, "| %d | %d | ", G[g].nfile, G[g].nsent);
        put_text(o, G[g].key, 0);
        int own = 0;
        for (int i = 0; i < ns; i++) own += S[i].f == G[g].f && (kk[i] == 0 || kk[i] == 2);
        if (G[g].f < 0) fprintf(o, " | - | - | - |\n");
        else fprintf(o, " | %d%s | %s | %d |\n", files[G[g].f].lines, files[G[g].f].lines <= 1 ? " (skeleton)" : "", lane_of(lists, files[G[g].f].rust), own);
    }
    fprintf(o, "\n### The waiting sentences (cut at 160 characters)\n");
    for (int g = 0; g < ng; g++) {
        fprintf(o, "\n**");
        put_text(o, G[g].key, 0);
        fprintf(o, "**\n");
        for (int j = 0; j < G[g].nw; j++) cell_line(o, &S[G[g].waiter[j]], 0);
    }

    fprintf(o, "\n## Sentences of kind NOT_PORTED, in full, by crate\n");
    for (int c = 0; c < nc; c++) {
        int n = 0;
        for (int i = 0; i < ns; i++) {
            if (kk[i] != 2 || strcmp(files[S[i].f].crate, crate[c])) continue;
            if (!n++) fprintf(o, "\n### %s\n\n", crate[c]);
            cell_line(o, &S[i], 1);
        }
    }

    ng = 0;
    for (int i = 0; i < ns; i++) {
        if (kk[i] != 1) continue;
        char key[64];
        owner_key(S[i].text, key, sizeof key);
        group_add(group(key, -1), i);
    }
    qsort(G, ng, sizeof G[0], by_waiting);
    fprintf(o, "\n## Sentences of kind WAITS_ON_OWNER, by what they name\n\n");
    fprintf(o, "The kind says the sentence RESTS ON a decision, a ban or a ruling. Most are settled and nothing waits.\n");
    for (int g = 0; g < ng; g++) {
        fprintf(o, "\n### %s (%d sentences, %d files)\n\n", G[g].key, G[g].nsent, G[g].nfile);
        for (int j = 0; j < G[g].nw; j++) cell_line(o, &S[G[g].waiter[j]], 0);
    }

    int n = 0;
    for (int f = 0; f < nfiles; f++) n += files[f].lines >= 2 && files[f].lines <= 10;
    fprintf(o, "\n## The %d Rust files of 2 to 10 lines, each with its whole header\n\n", n);
    fprintf(o, "The audit (lanes/t24/PORT-AUDIT.md) lists 28: it leaves out the rows of class JS.\n");
    for (int f = 0; f < nfiles; f++) {
        File *F = &files[f];
        if (F->lines < 2 || F->lines > 10) continue;
        fprintf(o, "\n### ");
        put_text(o, F->rust, 0);
        fprintf(o, "\n\n%d lines, ledger class %s, original %s. Kinds: ", F->lines, F->cls, F->ts);
        int m = 0;
        for (int k = 0; k < NK; k++) if (fc[f] >> k & 1) fprintf(o, "%s%s", m++ ? ", " : "", KN[k]);
        if (!m) fprintf(o, "none (no sentence holds a word of the list)");
        fprintf(o, ".\n\n");
        for (int l = 0; l < F->nh; l++) { fputs("    ", o); put_text(o, F->h[l], 0); fputc('\n', o); }
    }
    fclose(o);
}
