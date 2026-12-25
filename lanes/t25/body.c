/* body.c (lane t25, run 8): what is said OUTSIDE the header.
 * Run: tcc -Wall -Werror -run body.c REPO LANE_DIR
 * Writes LANE_DIR/OPEN-BODY.tsv: in every Rust file of a ledger row with more than one line, every line
 * behind the header whose `//` or `///` comment (not `//!` of the file's top block) holds OPEN (case),
 * NOT PORTED, not ported (any case), TODO (case), stand-in (any case), or WAITS ON / WAIT ON (case;
 * the lane's addition: the marker above code gated until another file stands). `text` is that comment line with
 * the following comment lines of the same block, to the first sentence end or 400 characters.
 * `function` is the name behind the last `fn ` that stands above the line in code; for a doc comment
 * (`///`) the next `fn` below, if it comes before any other code but attributes; `-` if none.
 * `//` inside a string literal is taken as a comment only if no `"` stands before it on the line. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include "common.h"
#include "sentences.h"

static const char *comment_of(const char *l) {
    const char *p = strstr(l, "//");
    if (!p) return 0;
    for (const char *q = l; q < p; q++) if (*q == '"') return 0;
    return p;
}

static int fn_name(const char *l, char *out, size_t cap) {
    const char *c = comment_of(l);
    for (const char *p = l; (p = strstr(p, "fn ")) && (!c || p < c); p += 3) {
        if (p != l && wordc((unsigned char)p[-1])) continue;
        const char *s = p + 3, *e = s;
        while (wordc((unsigned char)*e)) e++;
        if (e == s) continue;
        snprintf(out, cap, "%.*s", (int)(e - s), s);
        return 1;
    }
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 3) { fprintf(stderr, "usage: body REPO LANE_DIR\n"); return 2; }
    load_files(argv[1]);
    char path[1024];
    snprintf(path, sizeof path, "%s/OPEN-BODY.tsv", argv[2]);
    FILE *o = fopen(path, "w");
    if (!o) die("cannot write ", path);
    fprintf(o, "crate\trust_file\tline\tfunction\ttext\twords\n");
    static char *L[60000];
    int rows = 0, withrows = 0;
    for (int f = 0; f < nfiles; f++) {
        File *F = &files[f];
        if (F->lines < 2) continue;
        snprintf(path, sizeof path, "%s/%s", argv[1], F->rust);
        char *b = slurp(path, 0);
        if (!b) continue;
        int n = 0;
        for (char *p = b; p && *p && n < 60000;) {
            L[n++] = p;
            char *e = strchr(p, '\n');
            if (e) *e = 0;
            p = e ? e + 1 : 0;
        }
        char last[128] = "-";
        int start = F->nh ? F->hfirst - 1 + F->nh : 0, before = rows;
        for (int i = 0; i < n; i++) {
            char name[128];
            if (fn_name(L[i], name, sizeof name)) strcpy(last, name);
            if (i < start) continue;
            const char *c = comment_of(L[i]);
            if (!c) continue;
            if (!(has_word(c, "OPEN", 1, 0) || has_word(c, "not ported", 0, 0) || has_word(c, "TODO", 1, 0) || has_word(c, "stand-in", 0, 1) || has_word(c, "WAITS ON", 1, 0) || has_word(c, "WAIT ON", 1, 0))) continue;
            char text[2048];
            snprintf(text, sizeof text, "%s", c);
            for (int j = i + 1; j < n && !strstr(text, ". ") && text[strlen(text) - 1] != '.'; j++) {
                const char *t = L[j];
                while (*t == ' ') t++;
                if (strncmp(t, "//", 2)) break;
                while (*t == '/' || *t == '!') t++;
                if (strlen(text) + strlen(t) + 2 >= sizeof text) break;
                strcat(text, t);
            }
            char fn[128];
            strcpy(fn, last);
            const char *t = L[i];
            while (*t == ' ') t++;
            if (!strncmp(t, "///", 3)) {
                strcpy(fn, "-");
                for (int j = i + 1; j < n; j++) {
                    const char *u = L[j];
                    while (*u == ' ') u++;
                    if (fn_name(L[j], name, sizeof name)) { strcpy(fn, name); break; }
                    if (*u && strncmp(u, "//", 2) && *u != '#') break;
                }
            }
            fprintf(o, "%s\t%s\t%d\t%s\t", F->crate, F->rust, i + 1, fn);
            put_text(o, text, 400);
            fputc('\t', o);
            put_words(o, words_of(c), 0);
            fputc('\n', o);
            rows++;
        }
        withrows += rows > before;
        free(b);
    }
    fclose(o);
    printf("rows %d, files %d\n", rows, withrows);
    return 0;
}
