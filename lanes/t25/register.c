/* register.c (lane t25, run 8): THE REGISTER of what the port's headers say is open.
 * Run: tcc -Wall -Werror -run register.c REPO LANE_DIR LANE_LISTS COMMIT
 * Writes LANE_DIR/OPEN-REGISTER.tsv, LANE_DIR/OPEN-REGISTER.md and LANE_DIR/open-words.tsv.
 * Reads LANE_DIR/kind-verdicts.tsv; LANE_LISTS is the directory of the lane lists (grep only).
 * Population: every Rust file of a ledger row (column 13 of ledger/port.tsv) with more than one line;
 * its header as common.h says; the words and the cutting as sentences.h says; the kinds as kinds.h
 * says; the page as md.h says. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include "common.h"
#include "sentences.h"
#include "kinds.h"
#include "md.h"

static const char *kind_of(const Sent *s, char *targets, size_t cap, const char **by) {
    const File *F = &files[s->f];
    targets_of(s->text, F, targets, cap);
    const char *v = verdict_of(F->rust, s->text);
    if (v) { *by = "verdict"; if (strcmp(v, "WAITS_ON_FILE")) *targets = 0; return v; }
    if (s->heads && s->text[strlen(s->text) - 1] == ':') { *by = "heads-a-list"; *targets = 0; return "OTHER"; }
    const char *k = kind_rules(s->text, targets);
    *by = "own";
    if (!k && s->under && !hw(s->under, "in part")) {
        char ut[1024];
        targets_of(s->under, F, ut, sizeof ut);
        for (char *t = strtok(ut, ";"); t; t = strtok(0, ";")) add_target(targets, cap, *t == ' ' ? t + 1 : t);
        k = kind_rules(s->under, targets);
        if (k) *by = "lead";
    }
    if (!k) k = "OTHER";
    if (strcmp(k, "WAITS_ON_FILE")) *targets = 0;
    return k;
}

static FILE *out_open(const char *dir, const char *name) {
    char path[1024];
    snprintf(path, sizeof path, "%s/%s", dir, name);
    FILE *o = fopen(path, "w");
    if (!o) die("cannot write ", path);
    return o;
}

int main(int argc, char **argv) {
    if (argc != 5) { fprintf(stderr, "usage: register REPO LANE_DIR LANE_LISTS COMMIT\n"); return 2; }
    load_files(argv[1]);
    char vpath[1024];
    snprintf(vpath, sizeof vpath, "%s/kind-verdicts.tsv", argv[2]);
    load_verdicts(vpath);
    for (int f = 0; f < nfiles; f++)
        if (files[f].lines >= 2 && files[f].nh) cut_header(f);

    char **kinds = calloc(ns, sizeof *kinds), **targets = calloc(ns, sizeof *targets);
    FILE *o = out_open(argv[2], "OPEN-REGISTER.tsv");
    fprintf(o, "crate\trust_file\tid\toriginal\tline\tsentence\twords\tunder\tkind\tkind_by\twaits_on\n");
    for (int i = 0; i < ns; i++) {
        Sent *s = &S[i];
        File *F = &files[s->f];
        fprintf(o, "%s\t%s\t%d\t%s\t%d\t", F->crate, F->rust, F->id, F->ts, s->line);
        put_text(o, s->text, 400);
        fputc('\t', o);
        put_words(o, s->w, s->uw);
        fputc('\t', o);
        if (s->under) put_text(o, s->under, 120);
        char tg[2048];
        const char *by, *k = kind_of(s, tg, sizeof tg, &by);
        kinds[i] = strdup(k);
        targets[i] = strdup(tg);
        fprintf(o, "\t%s\t%s\t", k, by);
        put_text(o, tg, 0);
        fputc('\n', o);
    }
    fclose(o);

    o = out_open(argv[2], "open-words.tsv");
    fprintf(o, "word\tcase\tfiles\tsentences\tsentences_under\n");
    for (int w = 0; w < NWORDS; w++) {
        int fl = 0, sn = 0, un = 0, last = -1;
        for (int i = 0; i < ns; i++) {
            int own = S[i].w >> w & 1, inh = (S[i].uw & ~S[i].w) >> w & 1;
            if (!own && !inh) continue;
            sn += own; un += inh;
            if (S[i].f != last) { fl++; last = S[i].f; }
        }
        fprintf(o, "%s\t%d\t%d\t%d\t%d\n", WORDS[w].w, WORDS[w].cs, fl, sn, un);
    }
    fclose(o);

    write_md(argv[2], argv[3], argv[4], kinds, targets);

    /* the counts for standard output */
    int withrows = 0, last = -1, shortf = 0, shortw = 0, audit = 0, cut400 = 0, noh = 0;
    static const char *AU[] = { "OPEN", "NOT WHOLE", "NOT HERE", "not ported", "stand-in", "not yet", "skeleton", "not this run", "partial", "missing", "later", "in part" };
    char *has = calloc(nfiles, 1), *au = calloc(nfiles, 1);
    for (int i = 0; i < ns; i++) {
        if (S[i].f != last) { withrows++; last = S[i].f; }
        has[S[i].f] = 1;
        if (strlen(S[i].text) > 400) cut400++;
        for (int w = 0; w < NWORDS; w++)
            if (S[i].w >> w & 1)
                for (int a = 0; a < 12; a++) if (!strcmp(AU[a], WORDS[w].w)) au[S[i].f] = 1;
    }
    for (int f = 0; f < nfiles; f++) {
        if (files[f].lines >= 2 && !files[f].nh) noh++;
        if (files[f].lines >= 2 && files[f].lines <= 10) { shortf++; shortw += has[f]; }
        audit += au[f];
    }
    printf("files %d, more than one line %d, without a header %d, with a row %d, rows %d, sentences over 400 bytes %d\n", nfiles, nmulti, noh, withrows, ns, cut400);
    printf("files with one of the audit's words (own words) %d; files of 2 to 10 lines %d, of them with a row %d\n", audit, shortf, shortw);
    int unused = 0;
    for (int i = 0; i < nv; i++) if (!V[i].used) { printf("verdict not used: %s\n", V[i].file); unused++; }
    printf("verdicts %d, not used %d\n", nv, unused);
    return 0;
}
