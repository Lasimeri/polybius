/* sentences.h (lane t25, run 8): the word list and the cutting of a header into sentences.
 *
 * BLOCKS. A header line is the text after `//!` and one blank. A block is: a paragraph (lines up to an
 * empty line, a list item, a heading or a table row); a list item (`- `, `* `, `+ `, `1. `, `1) ` with its
 * following lines up to an empty line or the next mark); a heading (`#`); a table row (`|`). The lines of
 * a ``` fence are code and are not cut into sentences.
 * SENTENCES. The lines of a block are joined with one blank. A sentence ends at `.`, `!` or `?` (with a
 * closing `)`, `]`, `"`, `*` behind it), then a blank, then a capital, a digit, a backquote, `(`, `[`, `*`
 * or `"`, outside a backquoted span, and not after `e.g`, `i.e`, `vs`, `cf`.
 * UNDER. A list item carries the lead sentence: the last sentence of the block before the list, if it
 * ends with `:`, else the heading of its section. A block under a heading carries the heading.
 * ROWS. A sentence is a row if it holds a word of the list. The FIRST sentence of a list item is also a
 * row if its lead holds one (words column: `under:` and the lead's words).
 *
 * FILES EACH WORD CATCHES in the headers at commit d8b8d1d (the tool's open-words.tsv has them again):
 * OPEN 1, not ported 113, not yet 7, stand-in 2, partial 25, skeleton 10, missing 37, later 29,
 * not this run 0, NOT WHOLE 2, NOT HERE 3, READ 13, NOT PROBED 13, RECORDED DEVIATION 11, NAMED 4,
 * waits on 21, until 36, deviation 42, DIFFERENCE 6, differences 646, wait on 7, waiting on 1,
 * left out 34, is left 31, are left 5, unported 2, deferred 21, not carried 16, not written 7,
 * not built 1, not implemented 0, not wired 0, not kept 3, not taken 1, not done 0, not exist yet 1,
 * todo 7, stub 1, no caller 2, for now 1, GATED 1, in part 3, partially 1.
 * NOT TAKEN from the capital words: PORTING, BRIEF, STATUS (names of documents), PORTED, STAYS
 * (`STAYS JAVASCRIPT` is the plan), WHOLE, HERE, LEFT, YET, WITHOUT, ONE (parts of a listed phrase or
 * plain emphasis), the names of errors, formats and protocols. From the phrases: `dropped`,
 * `does not exist` (they describe behaviour).
 */

/* 1 = compared with case. A word stands between characters that are no letter, digit or '_';
 * where `s` is set a plural 's' may follow. */
static const struct { const char *w; int cs, s; } WORDS[] = {
    /* the brief's */
    { "OPEN", 1, 0 }, { "not ported", 0, 0 }, { "not yet", 0, 0 }, { "stand-in", 0, 1 }, { "partial", 0, 0 },
    { "skeleton", 0, 1 }, { "missing", 0, 0 }, { "later", 0, 0 }, { "not this run", 0, 0 }, { "NOT WHOLE", 1, 0 },
    { "NOT HERE", 1, 0 }, { "READ", 1, 0 }, { "NOT PROBED", 1, 0 }, { "RECORDED DEVIATION", 0, 1 },
    { "NAMED", 1, 0 }, { "waits on", 0, 0 }, { "until", 0, 0 },
    /* added after reading the capital words (open-capwords.tsv) and the phrases of the headers */
    { "deviation", 0, 1 }, { "DIFFERENCE", 1, 0 }, { "differences", 0, 0 }, { "wait on", 0, 0 },
    { "waiting on", 0, 0 }, { "left out", 0, 0 }, { "is left", 0, 0 }, { "are left", 0, 0 },
    { "unported", 0, 0 }, { "deferred", 0, 0 }, { "not carried", 0, 0 }, { "not written", 0, 0 },
    { "not built", 0, 0 }, { "not implemented", 0, 0 }, { "not wired", 0, 0 }, { "not kept", 0, 0 },
    { "not taken", 0, 0 }, { "not done", 0, 0 }, { "not exist yet", 0, 0 }, { "todo", 0, 0 }, { "stub", 0, 1 },
    { "no caller", 0, 0 }, { "for now", 0, 0 }, { "GATED", 1, 0 },
    /* the audit's word (lanes/t24/tools/audit.c) */
    { "in part", 0, 0 }, { "partially", 0, 0 },
};
#define NWORDS ((int)(sizeof WORDS / sizeof *WORDS))

static int wordc(int c) { return isalnum(c) || c == '_'; }

/* does text hold word w */
static int has_word(const char *t, const char *w, int cs, int pl) {
    size_t l = strlen(w), n = strlen(t);
    if (n < l) return 0;
    for (size_t i = 0; i + l <= n; i++) {
        if (i && wordc((unsigned char)t[i - 1])) continue;
        size_t k = 0;
        while (k < l && (cs ? t[i + k] == w[k] : tolower((unsigned char)t[i + k]) == tolower((unsigned char)w[k]))) k++;
        if (k < l) continue;
        size_t e = i + l;
        if (pl && (t[e] == 's' || t[e] == 'S')) e++;
        if (!wordc((unsigned char)t[e])) return 1;
    }
    return 0;
}

/* bit i set = WORDS[i] stands in t */
static unsigned long long words_of(const char *t) {
    unsigned long long m = 0;
    for (int i = 0; i < NWORDS; i++)
        if (has_word(t, WORDS[i].w, WORDS[i].cs, WORDS[i].s)) m |= 1ULL << i;
    return m;
}

typedef struct {
    int f, line;
    char *text, *under;
    unsigned long long w, uw; /* own words; inherited words (0 unless inherited) */
    int item_first;
    int heads; /* set where a list item or a block under it carries this sentence */
} Sent;

static Sent *S;
static int ns, cs_;

typedef struct { char *t; int *at, *ln; int n, cap, nl, lcap; } Buf;

static void buf_add(Buf *b, const char *s, int line) {
    while (*s == ' ' || *s == '\t') s++;
    if (!*s) return;
    size_t l = strlen(s);
    if (b->n + l + 2 > (size_t)b->cap) { b->cap = (b->n + l + 2) * 2; b->t = realloc(b->t, b->cap); }
    if (b->n) b->t[b->n++] = ' ';
    if (b->nl == b->lcap) { b->lcap = b->lcap * 2 + 16; b->at = realloc(b->at, b->lcap * sizeof(int)); b->ln = realloc(b->ln, b->lcap * sizeof(int)); }
    b->at[b->nl] = b->n;
    b->ln[b->nl++] = line;
    for (const char *p = s; *p; p++) {
        char c = *p == '\t' ? ' ' : *p;
        if (c == ' ' && b->n && b->t[b->n - 1] == ' ') continue;
        b->t[b->n++] = c;
    }
    while (b->n && b->t[b->n - 1] == ' ') b->n--;
    b->t[b->n] = 0;
}

static int list_mark(const char *t) {
    while (*t == ' ') t++;
    if ((*t == '-' || *t == '*' || *t == '+') && t[1] == ' ') return 2;
    int d = 0;
    while (isdigit((unsigned char)t[d])) d++;
    if (d && d < 3 && (t[d] == '.' || t[d] == ')') && t[d + 1] == ' ') return d + 2;
    return 0;
}

enum { B_NONE, B_PARA, B_ITEM, B_HEAD, B_ROW };

typedef struct { char *lead, *head; unsigned long long leadw, headw; int after_list, leadi, headi; } Ctx;
/* leadi, headi: index in S plus one of the lead's or heading's row, 0 = it is no row */

static void flush(int f, int type, Buf *b, Ctx *c) {
    if (!b->n) return;
    const char *under = 0;
    unsigned long long uw = 0;
    if (type == B_ITEM) {
        if (c->lead) { under = c->lead; uw = c->leadw; c->after_list = 1; if (c->leadi) S[c->leadi - 1].heads = 1; }
        else if (c->head) { under = c->head; uw = c->headw; if (c->headi) S[c->headi - 1].heads = 1; }
    } else if (type != B_HEAD && c->head) {
        under = c->head;
        if (c->headi) S[c->headi - 1].heads = 1;
    }
    int start = 0, nth = 0, tick = 0, lasti = 0;
    char *last = 0;
    for (int i = 0; i < b->n; i++) {
        char ch = b->t[i];
        if (ch == '`') tick ^= 1;
        int end = i == b->n - 1;
        if (!end && !tick && (ch == '.' || ch == '!' || ch == '?')) {
            int j = i + 1;
            while (j < b->n && strchr(")]\"*", b->t[j])) j++;
            if (j + 1 < b->n && b->t[j] == ' ') {
                int nx = (unsigned char)b->t[j + 1];
                if (isupper(nx) || isdigit(nx) || strchr("`([*\"", nx)) {
                    int k = i;
                    while (k > start && (isalpha((unsigned char)b->t[k - 1]) || b->t[k - 1] == '.')) k--;
                    char ab[8] = "";
                    if (i - k < 7) { memcpy(ab, b->t + k, i - k); ab[i - k] = 0; }
                    if (strcmp(ab, "e.g") && strcmp(ab, "i.e") && strcmp(ab, "vs") && strcmp(ab, "cf")) { end = 1; i = j - 1; }
                }
            }
        }
        if (!end) continue;
        char *s = strndup(b->t + start, i + 1 - start);
        int line = 0;
        for (int l = 0; l < b->nl; l++) if (b->at[l] <= start) line = b->ln[l];
        unsigned long long w = words_of(s);
        int inh = type == B_ITEM && nth == 0 && uw;
        lasti = 0;
        if (w || inh) {
            if (ns == cs_) { cs_ = cs_ * 2 + 1024; S = realloc(S, cs_ * sizeof *S); }
            S[ns++] = (Sent){ f, line, s, under ? strdup(under) : 0, w, inh ? uw : 0, type == B_ITEM && nth == 0, 0 };
            lasti = ns;
        }
        last = s;
        nth++;
        start = i + 1;
        while (start < b->n && b->t[start] == ' ') start++;
        i = start - 1;
        tick = 0;
    }
    if (type == B_HEAD) {
        c->head = strdup(b->t); c->headw = words_of(b->t); c->lead = 0; c->leadw = 0; c->after_list = 0;
        c->headi = lasti; c->leadi = 0;
    } else if (type == B_PARA) {
        c->after_list = 0;
        if (last && *last && last[strlen(last) - 1] == ':') { c->lead = strdup(last); c->leadw = words_of(last); c->leadi = lasti; }
        else { c->lead = 0; c->leadw = 0; c->leadi = 0; }
    } else if (type == B_ITEM && b->t[b->n - 1] == ':') {
        /* an item that opens a sub-list is its lead */
        c->lead = strdup(b->t); c->leadw = words_of(b->t); c->leadi = lasti;
    }
    b->n = 0;
    b->nl = 0;
}

static void cut_header(int f) {
    File *F = &files[f];
    Buf b = { 0 };
    Ctx c = { 0 };
    int type = B_NONE, fence = 0;
    for (int l = 0; l < F->nh; l++) {
        const char *s = F->h[l], *t = s;
        int line = F->hfirst + l;
        while (*t == ' ' || *t == '\t') t++;
        if (!strncmp(t, "```", 3)) { flush(f, type, &b, &c); type = B_NONE; fence ^= 1; continue; }
        if (fence) continue;
        if (!*t) { flush(f, type, &b, &c); type = B_NONE; continue; }
        int m = list_mark(t);
        if (*t == '#') { flush(f, type, &b, &c); type = B_HEAD; buf_add(&b, t, line); flush(f, type, &b, &c); type = B_NONE; continue; }
        if (*t == '|') { flush(f, type, &b, &c); type = B_ROW; buf_add(&b, t, line); flush(f, type, &b, &c); type = B_NONE; continue; }
        if (m) { flush(f, type, &b, &c); type = B_ITEM; buf_add(&b, t + m, line); continue; }
        if (type == B_NONE) type = (c.after_list && s[0] == ' ') ? B_ITEM : B_PARA;
        buf_add(&b, t, line);
    }
    flush(f, type, &b, &c);
    free(b.t); free(b.at); free(b.ln);
}

/* plain ASCII out: a character above U+007E as \u{X}; two colons as a slash; at most `max` characters
 * of the source (0 = all) */
static void put_text(FILE *o, const char *s, int max) {
    int n = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p && (!max || n < max); n++) {
        if (p[0] == ':' && p[1] == ':') { fputc('/', o); while (*p == ':') p++; continue; }
        if (*p < 127) { fputc(*p < 32 ? ' ' : *p, o); p++; continue; }
        unsigned cp = *p;
        int more = 0;
        if (cp >= 0xf0) { cp &= 7; more = 3; } else if (cp >= 0xe0) { cp &= 15; more = 2; } else if (cp >= 0xc0) { cp &= 31; more = 1; }
        p++;
        while (more-- && (*p & 0xc0) == 0x80) cp = cp << 6 | (*p++ & 63);
        fprintf(o, "\\u{%X}", cp);
    }
}

static void put_words(FILE *o, unsigned long long w, unsigned long long uw) {
    int first = 1;
    for (int i = 0; i < NWORDS; i++)
        if (w >> i & 1) { fprintf(o, "%s%s", first ? "" : ",", WORDS[i].w); first = 0; }
    for (int i = 0; i < NWORDS; i++)
        if ((uw & ~w) >> i & 1) { fprintf(o, "%sunder:%s", first ? "" : ",", WORDS[i].w); first = 0; }
}
