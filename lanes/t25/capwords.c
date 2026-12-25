/* capwords.c (lane t25, run 8): the most frequent words written in capitals in the headers.
 * Run: tcc -Wall -Werror -run capwords.c REPO OUT.tsv
 * Header: the lines `//!` that stand first in the file, blank lines, `//` lines and `#![` lines
 * before the first `//!` skipped; the block ends at the first other line.
 * A word in capitals: two or more of A-Z, not preceded or followed by a letter, digit or '_'.
 * Output: word, occurrences, files; by files falling, then word. Prints the first 300 as word:files. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <ctype.h>
#include "common.h"

typedef struct { char w[48]; long occ, files; int last; } W;
static W ws[20000];
static int nw;

static int cmp(const void *a, const void *b) {
    const W *x = a, *y = b;
    if (x->files != y->files) return x->files < y->files ? 1 : -1;
    return strcmp(x->w, y->w);
}

int main(int argc, char **argv) {
    if (argc != 3) { fprintf(stderr, "usage: capwords REPO OUT\n"); return 2; }
    load_files(argv[1]);
    long withh = 0;
    for (int f = 0; f < nfiles; f++) {
        File *F = &files[f];
        if (F->lines < 2) continue;
        if (F->nh) withh++;
        for (int l = 0; l < F->nh; l++) {
            const char *s = F->h[l];
            for (int i = 0; s[i];) {
                if (!isalnum((unsigned char)s[i]) && s[i] != '_') { i++; continue; }
                int j = i, up = 1;
                while (isalnum((unsigned char)s[j]) || s[j] == '_') { if (s[j] < 'A' || s[j] > 'Z') up = 0; j++; }
                if (up && j - i >= 2 && j - i < 48) {
                    char w[48];
                    memcpy(w, s + i, j - i); w[j - i] = 0;
                    int k = 0;
                    while (k < nw && strcmp(ws[k].w, w)) k++;
                    if (k == nw) { if (nw >= 20000) die("too many words", ""); strcpy(ws[nw].w, w); ws[nw].last = -1; nw++; }
                    ws[k].occ++;
                    if (ws[k].last != f) { ws[k].files++; ws[k].last = f; }
                }
                i = j;
            }
        }
    }
    qsort(ws, nw, sizeof ws[0], cmp);
    FILE *o = fopen(argv[2], "w");
    if (!o) die("cannot write ", argv[2]);
    fprintf(o, "word\toccurrences\tfiles\n");
    for (int k = 0; k < nw; k++) fprintf(o, "%s\t%ld\t%ld\n", ws[k].w, ws[k].occ, ws[k].files);
    fclose(o);
    printf("ledger rust files %d, on disk %d, more than one line %d, with a header %ld, distinct capital words %d\n", nfiles, ndisk, nmulti, withh, nw);
    for (int k = 0; k < nw && k < 300; k++) printf("%s:%ld%s", ws[k].w, ws[k].files, (k % 10 == 9) ? "\n" : " ");
    printf("\n");
    return 0;
}
