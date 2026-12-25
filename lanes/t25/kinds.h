/* kinds.h (lane t25, run 8): THE KIND OF A SENTENCE, BY RULE. Words are compared without case
 * unless said, between characters that are no letter, digit or '_'.
 *
 * NAMED TARGETS of a sentence: a token ending .rs .ts .tsx .js .mjs .cjs (not a test file, not the
 * sentence's own original or Rust file, not a path under lanes/), `step N`, `stage N`, `batch N`,
 * `wave N`, a crate name written `zc-...` (not the file's own crate). A porting lane is no target.
 * WAIT CUE: waits on, wait on, waiting on, not yet, not ported, not here, unported, comes with,
 * come with, arrives with, lands with, follows with, ported with, ported by, with the port of,
 * skeleton, stand-in; `until` or `later` only beside `ported`, `comes` or `exists`.
 *
 * THE ORDER, the first rule that holds gives the kind:
 *  0. A row of kind-verdicts.tsv (a verdict of the lane, kind_by verdict).
 *     A sentence that heads a list (items below it carry it) and ends in `:`: OTHER (heads-a-list).
 *  1. WAITS_ON_FILE: a wait cue and a named target, and no BAN CUE and no SYSTEM CUE.
 *  2. WAITS_ON_OWNER (it RESTS ON a decision, a ban or a ruling; most are settled): BAN CUE: banned,
 *     ban, by the owner, the owner bans, owner decides, the owner decides, owner's order, by decision,
 *     decision O<digit>, ruling, ordered by the user, the user's order, coordinator's answer,
 *     coordinator's decision. A bare `owner` (of a lock, of a promise) is no cue.
 *  3. NOT_PORTED: not ported, not yet, not here, unported, not carried, not written, not built, not
 *     implemented, not wired, not kept, not taken, not done, left to, left for, skeleton, stub,
 *     stand-in, in part; in capitals NOT WHOLE, MISSING, TODO, LEFT OUT, Left out; and no SYSTEM CUE.
 *     Lower case `left out`, `missing`, `deferred`, `todo` describe behaviour (a field left out of
 *     JSON, a missing file, a Deferred, the Todo tools) and are no cue.
 *  4. READ_NOT_PROBED: NOT PROBED, READ (case).
 *  5. DEVIATION: deviation, deviations, DIFFERENCE (case), differences, differs, unlike, instead of,
 *     where the original, than the original, in place of; and no SYSTEM CUE.
 *  6. OTHER_SYSTEM: SYSTEM CUE: Windows, win32, macOS, darwin, PowerShell, cmd.exe, WSL.
 *  7. OTHER.
 * A list item or a block under a heading whose own sentence ends at rule 7 takes rules 1 to 6 of its
 * lead or heading (kind_by lead), unless that lead says `in part` (it heads what IS there).
 */

static int hw(const char *t, const char *w) { return has_word(t, w, 0, 0); }
static int hc(const char *t, const char *w) { return has_word(t, w, 1, 0); }
static int any(const char *t, const char *const *w) {
    for (; *w; w++) if (hw(t, *w)) return 1;
    return 0;
}

static int ban_cue(const char *t) {
    static const char *const W[] = { "banned", "ban", "by the owner", "the owner bans", "owner decides", "owner's order", "by decision",
                                     "ruling", "ordered by the user", "the user's order", "coordinator's answer", "coordinator's decision", 0 };
    if (any(t, W)) return 1;
    for (const char *p = t; (p = strstr(p, "decision O")); p++) if (isdigit((unsigned char)p[10])) return 1;
    return 0;
}

static int sys_cue(const char *t) {
    static const char *const W[] = { "Windows", "win32", "macOS", "darwin", "PowerShell", "cmd.exe", "WSL", 0 };
    return any(t, W);
}

static int wait_cue(const char *t) {
    static const char *const W[] = { "waits on", "wait on", "waiting on", "not yet", "not ported", "not here", "unported",
        "comes with", "come with", "arrives with", "lands with", "follows with", "ported with", "ported by",
        "with the port of", "skeleton", "stand-in", 0 };
    if (any(t, W)) return 1;
    return (hw(t, "until") || hw(t, "later")) && (hw(t, "ported") || hw(t, "comes") || hw(t, "exists"));
}

static const char *base_of(const char *p) { const char *s = strrchr(p, '/'); return s ? s + 1 : p; }

static int ends(const char *s, const char *x) {
    size_t a = strlen(s), b = strlen(x);
    return a >= b && !strcmp(s + a - b, x) && (a == b || s[a - b - 1] == '/' || *x == '.');
}

static void add_target(char *out, size_t cap, const char *t) {
    for (const char *p = out; (p = strstr(p, t)); p++)
        if ((p == out || p[-1] == ' ') && (p[strlen(t)] == ';' || !p[strlen(t)])) return;
    if (strlen(out) + strlen(t) + 3 < cap) { if (*out) strcat(out, "; "); strcat(out, t); }
}

static void targets_of(const char *t, const File *F, char *out, size_t cap) {
    *out = 0;
    static const char *const SUF[] = { ".rs", ".ts", ".tsx", ".js", ".mjs", ".cjs", 0 };
    for (const char *p = t; *p;) {
        if (!(isalnum((unsigned char)*p) || strchr("_./@-", *p))) { p++; continue; }
        const char *q = p;
        while (isalnum((unsigned char)*q) || (*q && strchr("_./@-", *q))) q++;
        char tk[256];
        size_t l = q - p;
        p = q;
        if (l >= sizeof tk) continue;
        memcpy(tk, q - l, l); tk[l] = 0;
        while (l && (tk[l - 1] == '.' || tk[l - 1] == '-' || tk[l - 1] == '/')) tk[--l] = 0;
        if (!strncmp(tk, "zc-", 3) && !strchr(tk, '/') && !strchr(tk, '.')) {
            if (strcmp(tk, F->crate)) add_target(out, cap, tk);
            continue;
        }
        int sf = 0;
        for (int i = 0; SUF[i]; i++) if (ends(tk, SUF[i])) sf = 1;
        if (!sf || strstr(tk, ".test.") || !strncmp(tk, "lanes/", 6)) continue;
        if (*base_of(tk) == '.') continue;
        /* the sentence's own original or Rust file, by the whole name or by its last parts */
        if (ends(F->ts, tk) || ends(F->rust, tk)) continue;
        if (!strcmp(tk, "Node.js") || !strcmp(tk, "node.js")) continue;
        add_target(out, cap, tk);
    }
    static const char *const NB[] = { "step", "stage", "batch", "wave", 0 };
    for (int i = 0; NB[i]; i++) {
        size_t l = strlen(NB[i]);
        for (const char *p = t; *p; p++) {
            size_t k = 0;
            while (k < l && tolower((unsigned char)p[k]) == NB[i][k]) k++;
            if (k < l || (p != t && wordc((unsigned char)p[-1])) || p[l] != ' ') continue;
            const char *d = p + l + 1;
            if (!isdigit((unsigned char)*d)) continue;
            const char *e = d;
            while (isdigit((unsigned char)*e) || (*e == '.' && isdigit((unsigned char)e[1]))) e++;
            char tk[32];
            snprintf(tk, sizeof tk, "%s %.*s", NB[i], (int)(e - d), d);
            add_target(out, cap, tk);
        }
    }
}

/* rules 1 to 6; 0 = none holds */
static const char *kind_rules(const char *t, const char *targets) {
    static const char *const NP[] = { "not ported", "not yet", "not here", "unported", "not carried", "not written",
        "not built", "not implemented", "not wired", "not kept", "not taken", "not done", "left to", "left for",
        "skeleton", "stub", "stand-in", "in part", 0 };
    static const char *const CP[] = { "NOT WHOLE", "MISSING", "TODO", "LEFT OUT", "Left out", 0 };
    static const char *const DV[] = { "deviation", "deviations", "differences", "differs", "unlike",
        "instead of", "where the original", "than the original", "in place of", 0 };
    if (*targets && wait_cue(t) && !ban_cue(t) && !sys_cue(t)) return "WAITS_ON_FILE";
    if (ban_cue(t)) return "WAITS_ON_OWNER";
    int np = any(t, NP);
    for (const char *const *w = CP; *w; w++) if (hc(t, *w)) np = 1;
    if (np && !sys_cue(t)) return "NOT_PORTED";
    if (hc(t, "NOT PROBED") || hc(t, "READ")) return "READ_NOT_PROBED";
    if ((any(t, DV) || hc(t, "DIFFERENCE")) && !sys_cue(t)) return "DEVIATION";
    if (sys_cue(t)) return "OTHER_SYSTEM";
    return 0;
}

/* kind-verdicts.tsv: rust file (its end), the sentence's beginning, kind, reason */
typedef struct { char *file, *start, *kind; int used; } Verdict;
static Verdict V[200];
static int nv;

static void load_verdicts(const char *path) {
    char *b = slurp(path, 0);
    if (!b) die("cannot read ", path);
    int line = 0;
    for (char *p = b; *p;) {
        char *e = strchr(p, '\n');
        if (e) *e = 0;
        if (line++) {
            char *a = strchr(p, '\t'), *c = a ? strchr(a + 1, '\t') : 0, *d = c ? strchr(c + 1, '\t') : 0;
            if (!d || nv == 200) die("bad verdict row: ", p);
            *a = *c = *d = 0;
            V[nv++] = (Verdict){ p, a + 1, c + 1, 0 };
        }
        p = e ? e + 1 : p + strlen(p);
    }
}

static const char *verdict_of(const char *rust, const char *text) {
    for (int i = 0; i < nv; i++)
        if (ends(rust, V[i].file) && !strncmp(text, V[i].start, strlen(V[i].start))) { V[i].used++; return V[i].kind; }
    return 0;
}
