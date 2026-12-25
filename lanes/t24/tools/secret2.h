/* second half of secret.c: the words, the classes, the holder graph, the candidate lines, the page */

/* ---------------------------------------------------------------- words */
/* S: substring of the name without '_'; T: a '_' segment equals (or one of the two forms);
 * L: the last segment equals; E: the whole name equals. The reasons are in the head of secret.c. */
typedef struct { const char *w, *w2; char rule; int types; } Word;
static Word words[] = {
    { "password", 0, 'S', 0 }, { "passphrase", 0, 'S', 0 }, { "secret", 0, 'S', 0 }, { "token", 0, 'S', 0 },
    { "apikey", 0, 'S', 0 }, { "credential", 0, 'S', 0 }, { "authorization", 0, 'S', 0 }, { "cookie", 0, 'S', 0 },
    { "privatekey", 0, 'S', 0 }, { "headers", 0, 'S', 0 }, { "appkey", 0, 'S', 0 }, { "passhash", 0, 'S', 0 },
    { "env", "envs", 'T', 0 }, { "environment", 0, 'T', 0 }, { "header", 0, 'T', 0 },
    { "auth", "oauth", 'T', 0 }, { "url", "urls", 'T', 0 }, { "uri", "uris", 'T', 0 },
    { "endpoint", "endpoints", 'T', 0 }, { "proxy", 0, 'T', 0 }, { "host", "hostname", 'E', 0 },
    { "args", 0, 'L', 0 }, { "arguments", 0, 'L', 0 }, { "argv", 0, 'L', 0 }, { "input", 0, 'L', 0 },
    { "params", 0, 'L', 0 }, { "command", "commands", 'E', 0 },
};
#define NW ((int)(sizeof words / sizeof *words))

static void snake(const char *s, char *out, size_t cap) { /* CamelCase and r# names to snake_case */
    size_t n = 0;
    for (int i = 0; s[i] && n + 2 < cap; i++) {
        unsigned char c = (unsigned char)s[i];
        if (isupper(c) && i && (islower((unsigned char)s[i - 1]) || (islower((unsigned char)s[i + 1]) && isupper((unsigned char)s[i - 1])))) out[n++] = '_';
        out[n++] = (char)tolower(c);
    }
    out[n] = 0;
}
static int seg_is(const char *s, const char *w, int last_only) {
    size_t l = strlen(w);
    for (const char *p = s; p && *p;) {
        const char *e = strchr(p, '_');
        size_t n = e ? (size_t)(e - p) : strlen(p);
        if ((!last_only || !e) && n == l && !memcmp(p, w, l)) return 1;
        p = e ? e + 1 : 0;
    }
    return 0;
}
static int word_hit(int k, const char *name) {
    char s[256], j[256];
    snake(name, s, sizeof s);
    const Word *w = &words[k];
    if (w->rule == 'S') {
        int n = 0;
        for (int i = 0; s[i]; i++) if (s[i] != '_') j[n++] = s[i];
        j[n] = 0;
        return strstr(j, w->w) != 0;
    }
    if (w->rule == 'E') return !strcmp(s, w->w) || (w->w2 && !strcmp(s, w->w2));
    int last = w->rule == 'L';
    return seg_is(s, w->w, last) || (w->w2 && seg_is(s, w->w2, last));
}
/* a doc comment: the long words only (S), as written */
static int doc_hit(const File *f, int from, int to) {
    for (int i = from; i >= 0 && i < to; i++) {
        if (!isk(f, i, DOC)) continue;
        char *d = txt(f, i);
        for (char *p = d; *p; p++) *p = (char)tolower((unsigned char)*p);
        for (int k = 0; k < NW; k++)
            if (words[k].rule == 'S' && strstr(d, words[k].w)) return k;
        if (strstr(d, "api key")) return 4;
        free(d);
    }
    return -1;
}

/* ---------------------------------------------------------------- name resolution */
static int *tidx; /* type indices sorted by name */
static int by_tname(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b, r = strcmp(types[x].name, types[y].name);
    return r ? r : x - y;
}
static int first_named(const char *name) {
    int lo = 0, hi = ntypes;
    while (lo < hi) {
        int m = (lo + hi) / 2;
        if (strcmp(types[tidx[m]].name, name) < 0) lo = m + 1; else hi = m;
    }
    return lo < ntypes && !strcmp(types[tidx[lo]].name, name) ? lo : -1;
}
#define MAXC 24
typedef struct { int n, id[MAXC]; } Cands;
static void named_in(const char *name, const char *crate, int file, Cands *c) {
    c->n = 0;
    for (int k = first_named(name); k >= 0 && k < ntypes && !strcmp(types[tidx[k]].name, name); k++) {
        int t = tidx[k];
        if (crate && strcmp(types[t].crate, crate)) continue;
        if (file >= 0 && types[t].file != file) continue;
        /* a type of test code is not what code outside tests means */
        if (c->n < MAXC) c->id[c->n++] = t;
    }
}
static const Use *use_of(const File *f, const char *local) {
    for (int i = 0; i < f->nu; i++) if (!strcmp(f->u[i].local, local)) return &f->u[i];
    return 0;
}
static int has_module(const char *crate, const char *mod) {
    char *a = fmts("/%s.rs", mod), *b = fmts("/%s/", mod);
    int r = 0;
    for (int i = 0; i < nfiles && !r; i++)
        if (!strcmp(files[i].crate, crate))
            r = strstr(files[i].path, b) || (strlen(files[i].path) > strlen(a) && !strcmp(files[i].path + strlen(files[i].path) - strlen(a), a));
    free(a); free(b);
    return r;
}
static void narrow(Cands *c, const char *mod) { /* keep the candidates whose file is in module `mod` */
    if (!mod || !*mod || c->n < 2) return;
    char *a = fmts("/%s.rs", mod), *b = fmts("/%s/", mod);
    Cands k = { 0, { 0 } };
    for (int i = 0; i < c->n; i++) {
        const char *p = files[types[c->id[i]].file].path;
        if (strstr(p, a) || strstr(p, b)) k.id[k.n++] = c->id[i];
    }
    if (k.n) *c = k;
    free(a); free(b);
}
/* the types the identifier at token i of file fi can mean (none: not a type of the port) */
static void resolve(int fi, int i, Cands *c) {
    const File *f = &files[fi];
    char name[256];
    c->n = 0;
    snprintf(name, sizeof name, "%.*s", f->t[i].len, f->src + f->t[i].at);
    if (first_named(name) < 0) {
        const Use *u = use_of(f, name);
        if (!u || !strcmp(u->crate, "-") || !strcmp(u->orig, name)) return;
        named_in(u->orig, u->crate, -1, c);
        narrow(c, u->mod);
        return;
    }
    if (is(f, i - 1, "::") && isk(f, i - 2, ID)) { /* a written path: a::b::Name */
        int j = i - 2;
        char *mod = txt(f, j);
        while (is(f, j - 1, "::") && isk(f, j - 2, ID)) j -= 2;
        char *first = txt(f, j);
        const char *cr = crate_of_seg(first, f->crate);
        if (!cr) {
            const Use *u = use_of(f, first);
            if (u) cr = strcmp(u->crate, "-") ? u->crate : 0;
            else if (has_module(f->crate, first)) cr = f->crate;
        }
        if (!cr) return;                        /* an outside crate, or Type::Assoc */
        named_in(name, cr, -1, c);
        narrow(c, mod);
        if (!c->n) named_in(name, 0, -1, c);    /* re-export */
        return;
    }
    named_in(name, 0, fi, c);
    if (c->n) return;
    const Use *u = use_of(f, name);
    if (u) {
        if (!strcmp(u->crate, "-")) return;
        named_in(u->orig, u->crate, -1, c);
        narrow(c, u->mod);
        if (!c->n) named_in(u->orig, 0, -1, c);
        return;
    }
    named_in(name, f->crate, -1, c);
    if (c->n) return;
    for (int g = 0; g < f->ng && !c->n; g++) named_in(name, f->glob[g], -1, c);
}

/* ---------------------------------------------------------------- fields: class and dependencies */
enum { V_NONE, V_DYN, V_TYPE, V_TEXT };
static const char *VNAME[] = { "none", "dyn", "type", "text" };
static int in_list(const char *s, const char *const *l) {
    for (; *l; l++) if (!strcmp(s, *l)) return 1;
    return 0;
}
static const char *const NUMS[] = { "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "f32", "f64", "bool",
    "Duration", "Instant", "SystemTime", "AtomicBool", "AtomicU32", "AtomicU64", "AtomicUsize", "AtomicI64", "NonZeroU32", "NonZeroU64",
    "NonZeroUsize", "CancellationToken", "AbortSignal", "PhantomData", 0 };
static const char *const WRAP[] = { "Option", "Vec", "Box", "Arc", "Rc", "Mutex", "RwLock", "RefCell", "Cell", "OnceLock", "OnceCell", "VecDeque",
    "HashSet", "BTreeSet", "Result", "Cow", "Pin", "Weak", "mut", "const", "static", "std", "core", "alloc", "sync", "collections", "time",
    "atomic", "borrow", "boxed", "vec", "option", "tokio", "cell", "rc", "pin", 0 };
static const char *const TEXTS[] = { "String", "str", "PathBuf", "Path", "OsString", "OsStr", "Value", "Map", "HashMap", "BTreeMap", "IndexMap",
    "Url", "Bytes", "BytesMut", "char", "JsonValue", "CString", "SecretString", 0 };
static int *holds_text; /* per type: 0 unknown, 1 no, 2 yes */

/* calls fn for every type identifier of a field type; returns the value class */
typedef void (*Ref)(int target, int ambiguous, void *arg);
static int type_text(int t, int depth);
static int scan_type(int fi, int from, int to, Ref fn, void *arg, int depth, int classify) {
    const File *f = &files[fi];
    int cls = V_NONE, u8 = 0, coll = 0;
#define UP(v) do { if ((v) > cls) cls = (v); } while (0)
    for (int i = from; i < to; i++) {
        if (is(f, i, "PhantomData") && is(f, i + 1, "<")) { i = skip_angles(f, i + 1) - 1; continue; }
        if (is(f, i, "fn") && is(f, i + 1, "(") && f->t[i + 1].m > 0) { i = f->t[i + 1].m; if (is(f, i + 1, "->")) i = to; continue; }
        if (is(f, i, "dyn")) {
            UP(V_DYN);
            while (i + 1 < to && (isk(f, i + 1, ID) || is(f, i + 1, "::"))) i++;
            if (is(f, i + 1, "<")) i = skip_angles(f, i + 1) - 1;
            if (is(f, i + 1, "(") && f->t[i + 1].m > 0) i = f->t[i + 1].m;
            continue;
        }
        if (is(f, i, "[")) coll = 1;
        if (!isk(f, i, ID) || is(f, i + 1, "::")) continue;
        char name[128];
        snprintf(name, sizeof name, "%.*s", f->t[i].len, f->src + f->t[i].at);
        if (!strcmp(name, "u8")) { u8 = 1; continue; }
        if (!strcmp(name, "Vec") || !strcmp(name, "VecDeque")) coll = 1;
        Cands c;
        resolve(fi, i, &c);
        if (c.n) {
            for (int k = 0; k < c.n; k++) {
                Type *t = &types[c.id[k]];
                if (t->kind == 'A') {
                    if (depth < 6) { int v = scan_type(t->file, t->from, t->to, fn, arg, depth + 1, classify); UP(v); }
                } else {
                    if (fn) fn(c.id[k], c.n > 1, arg);
                    if (classify && type_text(c.id[k], depth + 1) == 2) UP(V_TYPE);
                }
            }
            continue;
        }
        if (in_list(name, NUMS) || in_list(name, WRAP)) continue;
        if (in_list(name, TEXTS)) UP(V_TEXT);
        else UP(V_TYPE); /* a generic parameter or an outside type: may hold anything */
    }
    if (u8 && coll) UP(V_TEXT);
    return cls;
#undef UP
}
static int *ffirst, *fcount; /* the fields of a type: a contiguous run is not given, so an index */
static int *forder;
static int type_text(int t, int depth) {
    if (holds_text[t]) return holds_text[t];
    if (depth > 12) return 2;
    holds_text[t] = 1; /* a cycle adds nothing */
    int r = 1;
    for (int k = 0; k < fcount[t] && r == 1; k++) {
        const Field *x = &fields[forder[ffirst[t] + k]];
        int v = scan_type(types[t].file, x->from, x->to, 0, 0, depth, 1);
        if (v == V_TEXT || v == V_TYPE) r = 2;
    }
    holds_text[t] = r;
    return r;
}
static int by_field_type(const void *a, const void *b) {
    int x = *(const int *)a, y = *(const int *)b;
    return fields[x].type != fields[y].type ? fields[x].type - fields[y].type : x - y;
}

/* holders: edges target <- holder */
typedef struct { int *h; int n, c, amb; } Holders;
static Holders *held;
typedef struct { int holder; } Edge;
static void add_edge(int target, int amb, void *arg) {
    int h = ((Edge *)arg)->holder;
    if (h == target) return;
    Holders *x = &held[target];
    for (int i = 0; i < x->n; i++) if (x->h[i] == h) return;
    *PUSH(x->h, x->n, x->c) = h;
    x->amb += amb;
}
static int debug_kind(int t) { return types[t].derived ? 2 : types[t].hand_file >= 0 ? 1 : 0; }
static const char *DNAME[] = { "none", "hand", "derived" };

/* ---------------------------------------------------------------- carrier types (by what a field IS) */
typedef struct { const char *name; int types; } Carrier;
static Carrier carriers[] = {
    { "Headers", 0 }, { "HeaderRecord", 0 }, { "HeaderList", 0 }, { "SourceHeaders", 0 }, { "EnvRecord", 0 }, { "PluginEnv", 0 }, { "CliEnv", 0 },
    { "ExecutionEnvOverlay", 0 }, { "Url", 0 }, { "ProxyEndpoint", 0 }, { "ProxyConfig", 0 }, { "ModelRequestAuth", 0 }, { "ModelExecutionRequestAuth", 0 },
    { "HelloAuth", 0 }, { "HighspeedRequestAuth", 0 }, { "ZCodeProviderRequestAuth", 0 }, { "McpAuthorizationCodeOAuthConfig", 0 },
    { "McpClientCredentialsOAuthConfig", 0 }, { "McpOAuthConfig", 0 }, { "McpOAuthCanonicalCredentials", 0 }, { "ZCodeProtocolMcpOAuth", 0 },
    { "McpServerAuthorization", 0 }, { "ZCodeMcpServerAuthorization", 0 }, { "ZCodeOfficialMcpAuthConfig", 0 }, { "ZCodeOfficialMcpAuthHeadersGranted", 0 },
    { "ZCodeProviderRuntimeHeadersApplied", 0 }, { "CredentialSnapshot", 0 }, { "StoredCredentialPair", 0 }, { "ProviderProvisioningCredentialEntry", 0 },
    { "OAuthTokens", 0 }, { "OAuthClientInformationMixed", 0 }, { "ApiKeyAccessConfig", 0 }, { "ApiKeyAccessConfigObject", 0 }, { "RewardsAuth", 0 },
    { "WebRemoteControlRelayAuthInit", 0 }, { "WebRemoteControlRelayAuthResponse", 0 }, { "ProviderOptions", 0 }, { "PluginOptionValues", 0 },
    /* shapes */
    { "string-map", 0 }, { "string-pairs", 0 }, { "free-JSON", 0 },
};
#define NC ((int)(sizeof carriers / sizeof *carriers))
static int strish(const File *f, int i) { /* String, &str, Option<String> at token i */
    while (is(f, i, "&") || isk(f, i, LIFE) || is(f, i, "Option") || is(f, i, "<")) i++;
    return is(f, i, "String") || is(f, i, "str");
}
static int carrier_of(int fi, int from, int to, const char *subject, int depth) {
    const File *f = &files[fi];
    char s[256];
    snake(subject, s, sizeof s);
    int free_name = seg_is(s, "arguments", 1) || seg_is(s, "args", 1) || seg_is(s, "options", 1) || seg_is(s, "payload", 1) || seg_is(s, "body", 1) || seg_is(s, "params", 1) || seg_is(s, "input", 1);
    for (int i = from; i < to; i++) {
        if (is(f, i, "PhantomData") || is(f, i, "fn") || is(f, i, "dyn")) return -1;
        if (!isk(f, i, ID) || is(f, i + 1, "::")) continue;
        for (int k = 0; k < NC - 3; k++) {
            if (!is(f, i, carriers[k].name)) continue;
            Cands c;
            resolve(fi, i, &c);
            for (int q = 0; q < c.n; q++) if (types[c.id[q]].kind == 'A' || type_text(c.id[q], 0) == 2) return k;
        }
        if ((is(f, i, "HashMap") || is(f, i, "BTreeMap") || is(f, i, "IndexMap") || is(f, i, "Map")) && is(f, i + 1, "<") && strish(f, i + 2)) {
            int e = type_end(f, i + 2, skip_angles(f, i + 1) - 1);
            if (strish(f, e + 1)) return NC - 3;
        }
        if (is(f, i, "Vec") && is(f, i + 1, "<") && is(f, i + 2, "(") && strish(f, i + 3)) {
            int e = type_end(f, i + 3, f->t[i + 2].m);
            if (strish(f, e + 1)) return NC - 2;
        }
        if (free_name && (is(f, i, "Value") || is(f, i, "JsonValue") || is(f, i, "JsValue") || is(f, i, "JsonObject") || is(f, i, "JsonRecord"))) return NC - 1;
        Cands c;
        resolve(fi, i, &c);
        for (int q = 0; q < c.n && depth < 5; q++) {
            const Type *t = &types[c.id[q]];
            if (t->kind != 'A') continue;
            int k = carrier_of(t->file, t->from, t->to, subject, depth + 1);
            if (k >= 0) return k;
        }
    }
    return -1;
}
static int is_carrier_type(int t) {
    for (int k = 0; k < NC - 3; k++)
        if (!strcmp(types[t].name, carriers[k].name) && type_text(t, 0) == 2) return k;
    return -1;
}

/* ---------------------------------------------------------------- rows */
typedef struct {
    int t, cls, doc_only, typed;
    char by[24], via[160];
    char field[900], match[24], wordsm[160];
    int h1, hall, hand, amb, lines_main, lines_test, ncr_main, mine;
    char cert[96]; /* the first text field whose name alone says it is a secret */
    char h3[400], needs[120];
    const char *lane;
} Row;
static Row *rows; static int nrows, crows;
static int *rowof; /* type -> row, or -1 */

static void field_text(int fi, int from, int to, char *out, size_t cap) {
    const File *f = &files[fi];
    size_t n = 0;
    if (to <= from) { out[0] = 0; return; }
    const char *a = f->src + f->t[from].at, *b = f->src + f->t[to - 1].at + f->t[to - 1].len;
    for (; a < b && n + 1 < cap && n < 70; a++) {
        char c = *a == '\n' || *a == '\t' || *a == '\r' ? ' ' : *a;
        if (c == ' ' && n && out[n - 1] == ' ') continue;
        if ((unsigned char)c > 126) c = '?';
        if (c == ':' && a[1] == ':') { c = '/'; a++; } /* a path is written with slashes */
        out[n++] = c;
    }
    if (a < b) { out[n++] = '.'; out[n++] = '.'; }
    out[n] = 0;
}
static void add_word(Row *r, int k) {
    char t[24];
    snprintf(t, sizeof t, "%s", words[k].w);
    if (!strstr(r->wordsm, t)) snprintf(r->wordsm + strlen(r->wordsm), sizeof r->wordsm - strlen(r->wordsm), "%s%s", r->wordsm[0] ? "," : "", t);
}
/* CERTAIN BY NAME: password, passphrase, secret, api key, authorization, cookie, private key, or a
 * singular token (access_token, login_token, token). Not a name that only points at one (suffix
 * id, path, name, ref, type, mode, kind, url, var, env, status, at, ms, count, limit, key_env, or a
 * credential_key, which names a store entry). */
static int certain_name(const char *name) {
    static const char *const POINTS[] = { "id", "ids", "path", "name", "ref", "type", "mode", "kind", "url", "var", "env", "status", "at", "ms", "count", "limit", "source", "method", "family", 0 };
    char s[256];
    snake(name, s, sizeof s);
    const char *last = strrchr(s, '_');
    last = last ? last + 1 : s;
    if (in_list(last, POINTS) || strstr(s, "credential_key")) return 0;
    if (strstr(s, "password") || strstr(s, "passphrase") || strstr(s, "secret") || strstr(s, "api_key") || strstr(s, "apikey") || strstr(s, "private_key") || strstr(s, "pass_hash")) return 1;
    return !strcmp(last, "token") || !strcmp(last, "authorization") || !strcmp(last, "cookie") || !strcmp(last, "cookies");
}
static void make_rows(void) {
    rowof = malloc(sizeof(int) * (size_t)ntypes);
    for (int t = 0; t < ntypes; t++) {
        rowof[t] = -1;
        if (types[t].kind == 'A') continue;
        Row r;
        memset(&r, 0, sizeof r);
        r.t = t;
        int matched = 0, named = 0, extra = 0, seen[NW], cseen[NC];
        memset(seen, 0, sizeof seen);
        memset(cseen, 0, sizeof cseen);
        int self = is_carrier_type(t);
        if (self >= 0) { r.typed = 1; cseen[self] = 1; matched = 0; }
        for (int q = 0; q < fcount[t]; q++) {
            const Field *x = &fields[forder[ffirst[t] + q]];
            const File *f = &files[types[t].file];
            const char *how = 0;
            int hit[NW], nh = 0, tuple = isdigit((unsigned char)x->name[0]);
            const char *subject = !tuple ? x->name : x->variant[0] ? x->variant : types[t].name;
            for (int k = 0; k < NW; k++) if (word_hit(k, subject)) hit[nh++] = k;
            if (nh) how = !tuple ? "field" : x->variant[0] ? "variant-name" : "type-name";
            else {
                int k = doc_hit(f, x->doc_from, x->doc_to);
                if (k >= 0) { hit[nh++] = k; how = "doc"; }
            }
            int car = carrier_of(types[t].file, x->from, x->to, subject, 0);
            if (car >= 0) { r.typed = 1; cseen[car] = 1; }
            if (!nh && car < 0) continue;
            int cls = scan_type(types[t].file, x->from, x->to, 0, 0, 0, 1);
            if (!nh) { /* by field type only */
                char ty0[96], one0[240];
                field_text(types[t].file, x->from, x->to, ty0, sizeof ty0);
                snprintf(one0, sizeof one0, "%s%s%s: %s [type %s, l.%d]", x->variant, x->variant[0] ? "." : "", x->name, ty0, carriers[car].name, x->line);
                if (strlen(r.field) + strlen(one0) + 8 < 600) snprintf(r.field + strlen(r.field), sizeof r.field - strlen(r.field), "%s%s", r.field[0] ? "; " : "", one0);
                else extra++;
                continue;
            }
            int isdoc = !strcmp(how, "doc");
            if (!isdoc && (!named || cls > r.cls)) { r.cls = cls; snprintf(r.match, sizeof r.match, "%s", how); }
            if (!isdoc && cls == V_TEXT && !r.cert[0] && certain_name(subject)) snprintf(r.cert, sizeof r.cert, "%s l.%d", subject, x->line);
            if (isdoc && !named && (!matched || cls > r.cls)) { r.cls = cls; snprintf(r.match, sizeof r.match, "doc"); }
            if (!isdoc) named = 1;
            matched = 1;
            for (int k = 0; k < nh; k++) { add_word(&r, hit[k]); seen[hit[k]] = 1; }
            char ty[96], one[220];
            field_text(types[t].file, x->from, x->to, ty, sizeof ty);
            snprintf(one, sizeof one, "%s%s%s: %s [%s%s l.%d]", x->variant, x->variant[0] ? "." : "", x->name, ty, VNAME[cls], isdoc ? ",doc" : "", x->line);
            if (strlen(r.field) + strlen(one) + 8 < 600) snprintf(r.field + strlen(r.field), sizeof r.field - strlen(r.field), "%s%s", r.field[0] ? "; " : "", one);
            else extra++;
        }
        if (!matched && !r.typed) continue;
        for (int k = 0; k < NW; k++) words[k].types += seen[k];
        for (int k = 0; k < NC; k++) {
            if (!cseen[k]) continue;
            carriers[k].types++;
            if (strlen(r.via) + strlen(carriers[k].name) + 2 < sizeof r.via) snprintf(r.via + strlen(r.via), sizeof r.via - strlen(r.via), "%s%s%s", r.via[0] ? "," : "", k == self ? "IS " : "", carriers[k].name);
        }
        snprintf(r.by, sizeof r.by, "%s", r.typed ? (named ? "by name and type" : "by field type") : "by field name");
        if (!matched) { r.cls = V_TEXT; snprintf(r.match, sizeof r.match, "%s", self >= 0 ? "carrier" : "type"); }
        if (extra) snprintf(r.field + strlen(r.field), sizeof r.field - strlen(r.field), "; +%d more", extra);
        r.doc_only = matched && !named && !r.typed;
        rowof[t] = nrows;
        *PUSH(rows, nrows, crows) = r;
    }
}
/* a row whose matched field can hold text */
static int can_hold(const Row *r) { return r->typed || (!r->doc_only && r->cls >= V_TYPE); }

static void chain(Row *r) {
    int t = r->t;
    char *seen = calloc((size_t)ntypes, 1);
    int *q = malloc(sizeof(int) * (size_t)(ntypes + 1)), qn = 0;
    q[qn++] = t; seen[t] = 1;
    for (int a = 0; a < qn; a++) {
        Holders *x = &held[q[a]];
        for (int i = 0; i < x->n; i++) {
            int h = x->h[i];
            if (seen[h]) continue;
            seen[h] = 1;
            if (types[h].derived) {
                q[qn++] = h;
                r->hall++;
                if (q[a] == t) {
                    r->h1++;
                    if (r->h1 <= 3) snprintf(r->h3 + strlen(r->h3), sizeof r->h3 - strlen(r->h3), "%s%s (%s)", r->h3[0] ? ", " : "", types[h].name, types[h].crate);
                }
            } else if (types[h].hand_file >= 0) r->hand++;
        }
        if (types[q[a]].needs && !r->needs[0])
            snprintf(r->needs, sizeof r->needs, "%s needs Debug (on %s)", types[q[a]].needs, q[a] == t ? "itself" : types[q[a]].name);
        r->amb += x->amb ? 1 : 0;
    }
    free(seen); free(q);
}

/* ---------------------------------------------------------------- lanes */
static const char *lane_of(const char *path) {
    static const char *L[] = { "t26", "t23", "t18" };
    static char **p; static const char **l; static int n, c, cl;
    for (int i = 0; i < n; i++) if (!strcmp(p[i], path)) return l[i];
    const char *r = "no lane";
    for (const char *s = path; *s; s++) if (!(isalnum((unsigned char)*s) || strchr("/_-.", *s))) die("unsafe path", path);
    for (int k = 0; k < 3; k++) {
        char *cmd = fmts("grep -qxF -- '%s' '%s/../guard-manifest/lanes/%s.files'", path, port_root, L[k]);
        int st = system(cmd);
        free(cmd);
        if (st == 0) { r = L[k]; break; }
        if (st != 256) die("grep failed for", path);
    }
    int m = n;
    p = grow(p, m, &c, sizeof *p); l = grow(l, m, &cl, sizeof *l);
    p[n] = (char *)path; l[n] = r; n++;
    return r;
}

/* ---------------------------------------------------------------- naming lines */
typedef struct { int *file; int n, c; } Files_;
static Files_ *namers; /* per type: files that name it */
static void naming(void) {
    int *last_file = malloc(sizeof(int) * (size_t)ntypes), *last_line = malloc(sizeof(int) * (size_t)ntypes);
    namers = calloc((size_t)ntypes, sizeof *namers);
    for (int i = 0; i < ntypes; i++) last_file[i] = last_line[i] = -1;
    for (int fi = 0; fi < nfiles; fi++) {
        File *f = &files[fi];
        for (int i = 0; i < f->n; i++) {
            if (!isk(f, i, ID) || !isupper((unsigned char)f->src[f->t[i].at])) continue;
            Cands c;
            resolve(fi, i, &c);
            for (int k = 0; k < c.n; k++) {
                int t = c.id[k];
                if (rowof[t] < 0) continue;
                if (last_file[t] == fi && last_line[t] == f->t[i].line) continue;
                if (last_file[t] != fi) *PUSH(namers[t].file, namers[t].n, namers[t].c) = fi;
                last_file[t] = fi; last_line[t] = f->t[i].line;
                if (f->test[i] || f->test_file) rows[rowof[t]].lines_test++; else rows[rowof[t]].lines_main++;
            }
        }
    }
    free(last_file); free(last_line);
}
static int users_of(int t) { /* other crates that name it */
    const char *s[64];
    int n = 0;
    for (int i = 0; i < namers[t].n; i++) {
        const char *c = files[namers[t].file[i]].crate;
        int k = 0;
        while (k < n && strcmp(s[k], c)) k++;
        if (k == n && n < 64 && strcmp(c, types[t].crate)) s[n++] = c;
    }
    return n;
}

/* ---------------------------------------------------------------- candidate lines */
typedef struct {
    int file, line, hit, score, own;
    char forms[8], hitn[120], carriers[300];
} Cand;
static Cand *cands; static int ncands, ccands;
static int test_cand, unnamed_cand; /* lines in test code; candidates in files that name no holding type */
static char *carrier; /* per type: 1 secret by name, 2 holds one */
static char *errs;    /* per type: used as an error */
static int *root_of;  /* per carrier: the secret type it comes from */

static void mark_carriers(void) {
    carrier = calloc((size_t)ntypes, 1);
    root_of = malloc(sizeof(int) * (size_t)ntypes);
    int *q = malloc(sizeof(int) * (size_t)(ntypes + 1)), qn = 0;
    for (int i = 0; i < nrows; i++) {
        int t = rows[i].t;
        if (can_hold(&rows[i]) && debug_kind(t) && !types[t].test) { carrier[t] = 1; root_of[t] = t; q[qn++] = t; }
    }
    for (int a = 0; a < qn; a++) {
        Holders *x = &held[q[a]];
        for (int i = 0; i < x->n; i++) {
            int h = x->h[i];
            if (!carrier[h] && debug_kind(h) && !types[h].test) { carrier[h] = 2; root_of[h] = root_of[q[a]]; q[qn++] = h; }
        }
    }
    free(q);
    errs = calloc((size_t)ntypes, 1);
    for (int i = 0; i < nimpls; i++) {
        if (strcmp(impls[i].trait, "Error")) continue;
        Cands c;
        named_in(impls[i].type, files[impls[i].file].crate, impls[i].file, &c);
        if (!c.n) named_in(impls[i].type, files[impls[i].file].crate, -1, &c);
        for (int k = 0; k < c.n; k++) errs[c.id[k]] = 1;
    }
    for (int t = 0; t < ntypes; t++) if (types[t].derives_error) errs[t] = 1;
    /* the second argument of Result<_, X>, and the argument of Err(X... */
    for (int fi = 0; fi < nfiles; fi++) {
        File *f = &files[fi];
        for (int i = 0; i + 1 < f->n; i++) {
            int at = -1;
            if (is(f, i, "Result") && is(f, i + 1, "<")) {
                int end = skip_angles(f, i + 1) - 1, e = type_end(f, i + 2, end);
                if (e < end) at = e + 1;
            } else if (is(f, i, "Err") && is(f, i + 1, "(")) at = i + 2;
            if (at < 0) continue;
            while (isk(f, at, ID) && is(f, at + 1, "::") && isk(f, at + 2, ID) && isupper((unsigned char)f->src[f->t[at + 2].at]) && !isupper((unsigned char)f->src[f->t[at].at])) at += 2;
            if (!isk(f, at, ID)) continue;
            Cands c;
            resolve(fi, at, &c);
            for (int k = 0; k < c.n; k++) errs[c.id[k]] = 1;
        }
    }
}
static int fmt_capture(const char *s, int n) { /* a "{..:?}" or "{..:#?}" in a literal */
    for (int i = 0; i < n; i++) {
        if (s[i] != '{') continue;
        if (i + 1 < n && s[i + 1] == '{') { i++; continue; }
        int j = i + 1;
        while (j < n && s[j] != '}' && s[j] != '{') j++;
        if (j < n && s[j] == '}' && s[j - 1] == '?' && memchr(s + i, ':', (size_t)(j - i))) return 1;
    }
    return 0;
}
static int enclosing_open(const File *f, int i) { /* the nearest '(' '[' '{' around token i */
    for (int k = i - 1; k >= 0; k--) {
        if (f->t[k].m > i && f->t[k].m > k) return k;
        if (f->t[k].m >= 0 && f->t[k].m < k) k = f->t[k].m;
    }
    return -1;
}
typedef struct { char **s; int n, c; } Names;
static void add_name(Names *a, const char *s, int n) {
    if (n <= 0) return;
    for (int i = 0; i < a->n; i++) if ((int)strlen(a->s[i]) == n && !memcmp(a->s[i], s, (size_t)n)) return;
    *PUSH(a->s, a->n, a->c) = dupn(s, n);
}
static int has_name(const Names *a, const char *s) {
    for (int i = 0; i < a->n; i++) if (!strcmp(a->s[i], s)) return 1;
    return 0;
}
static int range_carrier(int fi, int from, int to) { /* a carrier named in tokens [from,to), or -1 */
    for (int i = from; i < to; i++) {
        if (!isk(&files[fi], i, ID)) continue;
        Cands c;
        resolve(fi, i, &c);
        for (int k = 0; k < c.n; k++) if (carrier[c.id[k]]) return c.id[k];
    }
    return -1;
}
static void candidates(void) {
    Names gfields = { 0, 0, 0 }; /* field names whose type names a carrier, the whole port */
    for (int i = 0; i < nfields; i++) {
        const Field *x = &fields[i];
        if (isdigit((unsigned char)x->name[0]) || types[x->type].test) continue;
        if (range_carrier(types[x->type].file, x->from, x->to) >= 0) add_name(&gfields, x->name, (int)strlen(x->name));
    }
    for (int fi = 0; fi < nfiles; fi++) {
        File *f = &files[fi];
        /* carriers this file names, and the names it declares with a carrier type */
        int *inf = 0; int ni = 0, ci = 0, has_err = 0;
        Names loc = { 0, 0, 0 };
        for (int i = 0; i < f->n; i++) {
            if (isk(f, i, ID) && isupper((unsigned char)f->src[f->t[i].at])) {
                Cands c;
                resolve(fi, i, &c);
                for (int k = 0; k < c.n; k++) {
                    if (!carrier[c.id[k]]) continue;
                    int m = 0;
                    while (m < ni && inf[m] != c.id[k]) m++;
                    if (m == ni) { *PUSH(inf, ni, ci) = c.id[k]; if (errs[c.id[k]]) has_err = 1; }
                }
            }
            if (isk(f, i, ID) && is(f, i + 1, ":")) {
                int e = i + 2, d = 0;
                for (; e < f->n; e++) {
                    if (is(f, e, "<")) d++;
                    else if (is(f, e, ">")) d--;
                    else if (d <= 0 && (is(f, e, ",") || is(f, e, ")") || is(f, e, "=") || is(f, e, ";") || is(f, e, "{") || is(f, e, "}"))) break;
                }
                if (range_carrier(fi, i + 2, e) >= 0) add_name(&loc, f->src + f->t[i].at, f->t[i].len);
            }
            if (is(f, i, "let")) {
                int j = i + 1 + is(f, i + 1, "mut");
                if (isk(f, j, ID) && is(f, j + 1, "=")) {
                    int e = j + 2;
                    while (e < f->n && e < j + 8 && !is(f, e, "(") && !is(f, e, "{") && !is(f, e, ";")) e++;
                    if (range_carrier(fi, j + 2, e) >= 0) add_name(&loc, f->src + f->t[j].at, f->t[j].len);
                }
            }
        }
        int last = -1; /* index of this file's last candidate */
        for (int i = 0; i < f->n; i++) {
            char form = 0;
            int lo = -1, hi = -1; /* the tokens of the call */
            if (isk(f, i, STR) && fmt_capture(f->src + f->t[i].at, f->t[i].len)) {
                form = 'F';
                lo = enclosing_open(f, i);
                if (lo >= 0) hi = f->t[lo].m;
            } else if (is(f, i + 1, "!") && (is(f, i, "dbg") || is(f, i, "assert_eq") || is(f, i, "assert_ne") || is(f, i, "debug_assert_eq") || is(f, i, "debug_assert_ne"))) {
                form = is(f, i, "dbg") ? 'D' : 'A';
                if (i + 2 < f->n) { lo = i + 2; hi = f->t[lo].m; }
            } else if (is(f, i, ".") && is(f, i + 2, "(") && (is(f, i + 1, "unwrap") || is(f, i + 1, "expect") || is(f, i + 1, "unwrap_err") || is(f, i + 1, "expect_err"))) {
                form = is(f, i + 1, "unwrap_err") || is(f, i + 1, "expect_err") ? 'V' : 'U';
                lo = i > 40 ? i - 40 : 0; hi = i;
                for (int k = i - 1; k >= lo; k--) if (is(f, k, ";") || is(f, k, "{")) { lo = k + 1; break; }
            } else if (is(f, i + 1, "!") && is(f, i + 2, "(") && (is(f, i, "trace") || is(f, i, "debug") || is(f, i, "info") || is(f, i, "warn") || is(f, i, "error") || is(f, i, "event") || is(f, i, "span"))) {
                for (int k = i + 3; k < f->t[i + 2].m; k++)
                    if (is(f, k, "?") && isk(f, k + 1, ID) && (is(f, k - 1, "(") || is(f, k - 1, ",") || is(f, k - 1, "="))) form = 'T';
                if (form) { lo = i + 2; hi = f->t[lo].m; }
            } else if (is(f, i, "#") && is(f, i + 1, "[") && (is(f, i + 2, "instrument") || is(f, i + 4, "instrument"))) form = 'T';
            else if (is(f, i, "Debug") && is(f, i + 1, "::") && is(f, i + 2, "fmt")) form = 'G';
            if (!form) continue;
            if (f->test[i] || f->test_file) { test_cand++; continue; }
            Cand *c;
            int fresh = !(last >= 0 && cands[last].line == f->t[i].line);
            if (fresh) {
                c = PUSH(cands, ncands, ccands);
                memset(c, 0, sizeof *c);
                c->file = fi; c->line = f->t[i].line;
                last = ncands - 1;
            }
            c = &cands[last];
            if (!strchr(c->forms, form) && strlen(c->forms) < 6) c->forms[strlen(c->forms)] = form;
            /* the names on the line that are a carrier's */
            for (int k = lo; k >= 0 && k < hi && k < f->n; k++) {
                char nm[128] = "";
                if (isk(f, k, ID)) snprintf(nm, sizeof nm, "%.*s", f->t[k].len, f->src + f->t[k].at);
                else if (isk(f, k, STR)) {
                    const char *s = f->src + f->t[k].at, *e = s + f->t[k].len;
                    for (const char *p = s; p < e; p++) {
                        if (*p != '{' || (p + 1 < e && p[1] == '{')) continue;
                        const char *q = p + 1;
                        while (q < e && (isalnum((unsigned char)*q) || *q == '_')) q++;
                        if (q < e && *q == ':' && q > p + 1) {
                            snprintf(nm, sizeof nm, "%.*s", (int)(q - p - 1), p + 1);
                            if (has_name(&loc, nm) || has_name(&gfields, nm) || (has_err && (!strcmp(nm, "err") || !strcmp(nm, "error") || !strcmp(nm, "e")))) {
                                c->hit++;
                                if (!strstr(c->hitn, nm) && strlen(c->hitn) + strlen(nm) + 2 < sizeof c->hitn) snprintf(c->hitn + strlen(c->hitn), sizeof c->hitn - strlen(c->hitn), "%s%s", c->hitn[0] ? "," : "", nm);
                            }
                        }
                    }
                    continue;
                } else continue;
                int self = !strcmp(nm, "self") && is(f, k + 1, ".") == 0;
                if (has_name(&loc, nm) || has_name(&gfields, nm) || self || (has_err && (!strcmp(nm, "err") || !strcmp(nm, "error") || !strcmp(nm, "e")))) {
                    c->hit++;
                    if (!strstr(c->hitn, nm) && strlen(c->hitn) + strlen(nm) + 2 < sizeof c->hitn) snprintf(c->hitn + strlen(c->hitn), sizeof c->hitn - strlen(c->hitn), "%s%s", c->hitn[0] ? "," : "", nm);
                }
            }
        }
        /* the carriers of each candidate of this file, secret types first */
        for (int a = ncands - 1; a >= 0 && cands[a].file == fi; a--) {
            Cand *c = &cands[a];
            int shown = 0;
            for (int pass = 1; pass <= 2; pass++)
                for (int m = 0; m < ni; m++) {
                    if (carrier[inf[m]] != pass || shown >= 4) continue;
                    int r = root_of[inf[m]];
                    snprintf(c->carriers + strlen(c->carriers), sizeof c->carriers - strlen(c->carriers), "%s%s%s%s", c->carriers[0] ? ", " : "", types[inf[m]].name, pass == 2 ? " holds " : "", pass == 2 ? types[r].name : "");
                    shown++;
                }
            if (ni > shown) snprintf(c->carriers + strlen(c->carriers), sizeof c->carriers - strlen(c->carriers), " +%d", ni - shown);
            for (int m = 0; m < ni; m++) {
                int u = users_of(root_of[inf[m]]);
                if (u > c->score) c->score = u;
                if (carrier[inf[m]] == 1) c->own = 1;
            }
        }
        for (int a = ncands - 1; !ni && a >= 0 && cands[a].file == fi; a--) unnamed_cand++;
        free(inf);
    }
}
static int by_exposure(const void *a, const void *b) {
    const Cand *x = a, *y = b;
    if (!!x->hit != !!y->hit) return !!y->hit - !!x->hit;
    if (x->own != y->own) return y->own - x->own;
    if (x->score != y->score) return y->score - x->score;
    return x->file != y->file ? x->file - y->file : x->line - y->line;
}

/* ---------------------------------------------------------------- Display of a secret-named value */
/* Debug is not the only way out: a string literal that interpolates, with Display, a variable named
 * like an address or a secret. BY NAME ONLY, both the inline `{name}` and a plain argument. */
typedef struct { int file, line; char names[120]; } Disp;
static Disp *disp; static int ndisp, cdisp;
static int secret_name(const char *s) {
    static const char *const SEG[] = { "url", "uri", "endpoint", "proxy", "token", "secret", "password", "passphrase", "authorization", "cookie", "header", "credential", "credentials", "apikey", 0 };
    char k[128];
    snake(s, k, sizeof k);
    if (strstr(k, "api_key") && !strstr(k, "api_key_id")) return 1;
    const char *last = strrchr(k, '_');
    last = last ? last + 1 : k;
    return in_list(last, SEG);
}
static void add_disp(int fi, int line, const char *nm) {
    Disp *d;
    if (ndisp && disp[ndisp - 1].file == fi && disp[ndisp - 1].line == line) d = &disp[ndisp - 1];
    else { d = PUSH(disp, ndisp, cdisp); memset(d, 0, sizeof *d); d->file = fi; d->line = line; }
    if (!strstr(d->names, nm) && strlen(d->names) + strlen(nm) + 2 < sizeof d->names)
        snprintf(d->names + strlen(d->names), sizeof d->names - strlen(d->names), "%s%s", d->names[0] ? "," : "", nm);
}
static void display_sites(void) {
    for (int fi = 0; fi < nfiles; fi++) {
        File *f = &files[fi];
        if (f->test_file) continue;
        for (int i = 0; i < f->n; i++) {
            if (!isk(f, i, STR) || f->test[i]) continue;
            const char *s = f->src + f->t[i].at, *e = s + f->t[i].len;
            int plain = 0;
            for (const char *p = s; p < e; p++) {
                if (*p != '{') continue;
                if (p + 1 < e && p[1] == '{') { p++; continue; }
                const char *q = p + 1;
                while (q < e && (isalnum((unsigned char)*q) || *q == '_')) q++;
                if (q < e && *q == '}' && q == p + 1) plain = 1;
                if (q < e && *q == '}' && q > p + 1) {
                    char nm[128];
                    snprintf(nm, sizeof nm, "%.*s", (int)(q - p - 1), p + 1);
                    if (secret_name(nm)) add_disp(fi, f->t[i].line, nm);
                }
            }
            if (!plain) continue;
            int open = enclosing_open(f, i);
            if (open < 0 || !is(f, open, "(")) continue;
            for (int k = i + 1; k < f->t[open].m; k++) {
                if (!isk(f, k, ID) || is(f, k + 1, "(") || is(f, k + 1, ".") || is(f, k + 1, "::")) continue;
                char nm[128];
                snprintf(nm, sizeof nm, "%.*s", f->t[k].len, f->src + f->t[k].at);
                if (secret_name(nm)) add_disp(fi, f->t[i].line, nm);
            }
        }
    }
}

/* ---------------------------------------------------------------- verdicts */
/* file|line,line,...|verdict|type|text      (a line per judgement; '#' starts a comment line)
 * verdict: FORMATS, NOT, TEST (a candidate line); PRINTS, HIDES, PARTLY (a Debug written by hand) */
typedef struct { char *file, *verdict, *type, *note; int line; } Verdict;
static Verdict *vd; static int nvd, cvd;
static int reads_used;
static void load_verdicts(const char *path) {
    FILE *in = fopen(path, "r");
    if (!in) return;
    char b[2048];
    while (fgets(b, sizeof b, in)) {
        if (!strncmp(b, "# reads-used:", 13)) reads_used = atoi(b + 13);
        if (b[0] == '#' || b[0] == '\n') continue;
        b[strcspn(b, "\n")] = 0;
        char *p[5];
        int n = 0;
        for (char *s = b; n < 5; n++) {
            p[n] = s;
            char *t = strchr(s, '|');
            if (!t) { n++; break; }
            *t = 0;
            s = t + 1;
        }
        if (n < 3) die("bad verdict row in", path);
        for (char *l = p[1]; l && *l; l = strchr(l, ',') ? strchr(l, ',') + 1 : 0) {
            Verdict *v = PUSH(vd, nvd, cvd);
            v->file = dupn(p[0], (int)strlen(p[0])); v->line = atoi(l); v->verdict = dupn(p[2], (int)strlen(p[2]));
            v->type = n > 3 ? dupn(p[3], (int)strlen(p[3])) : (char *)""; v->note = n > 4 ? dupn(p[4], (int)strlen(p[4])) : (char *)"";
        }
    }
    fclose(in);
}
static const Verdict *verdict_at(const char *file, int line, int hand) {
    for (int i = 0; i < nvd; i++) {
        int h = !strcmp(vd[i].verdict, "PRINTS") || !strcmp(vd[i].verdict, "HIDES") || !strcmp(vd[i].verdict, "PARTLY");
        if (h == hand && vd[i].line == line && !strcmp(vd[i].file, file)) return &vd[i];
    }
    return 0;
}

/* ---------------------------------------------------------------- the names that may be carrier types */
typedef struct { const char *name, *crate; int kind, uses; char shape[72]; } Named;
static int by_uses(const void *a, const void *b) {
    const Named *x = a, *y = b;
    return x->uses != y->uses ? y->uses - x->uses : strcmp(x->name, y->name);
}
static FILE *open_out(const char *dir, const char *name);
static void carrier_names(const char *out) {
    tidx = malloc(sizeof(int) * (size_t)ntypes);
    static const char *const PART[] = { "Header", "Env", "Cookie", "Auth", "Cred", "Token", "Secret", "ApiKey", "Url", "Uri", "Proxy", "StringMap", "StringRecord", "JsonObject", "JsonRecord", "Arguments", "Payload", 0 };
    Named *v = 0; int n = 0, c = 0, total = 0;
    for (int t = 0; t < ntypes; t++) {
        Type *ty = &types[t];
        if (ty->test || files[ty->file].test_file) continue;
        int hit = 0;
        for (int k = 0; PART[k] && !hit; k++) hit = strstr(ty->name, PART[k]) != 0;
        char shape[72] = "";
        if (ty->kind == 'A') {
            field_text(ty->file, ty->from, ty->to, shape, sizeof shape);
            if (strstr(shape, "Map<") || strstr(shape, "Vec<(") || strstr(shape, "Value")) hit = 1;
        }
        if (!hit) continue;
        int uses = 0;
        for (int i = 0; i < nfields; i++) {
            const File *f = &files[types[fields[i].type].file];
            for (int k = fields[i].from; k < fields[i].to; k++)
                if (is(f, k, ty->name)) { uses++; break; }
        }
        total++;
        if (!uses) continue;
        Named *x = PUSH(v, n, c);
        x->name = ty->name; x->crate = ty->crate; x->kind = ty->kind; x->uses = uses;
        snprintf(x->shape, sizeof x->shape, "%s", shape);
    }
    qsort(v, (size_t)n, sizeof *v, by_uses);
    FILE *o = open_out(out, "CARRIER-NAMES.txt");
    fprintf(o, "type names that may carry: %d, of these %d are a field's type somewhere; name kind crate fields_typed_so (alias)\n", total, n);
    for (int i = 0; i < n && i < 130; i++) fprintf(o, "%s %c %s %d %s\n", v[i].name, v[i].kind, v[i].crate, v[i].uses, v[i].shape);
    for (int i = 130, k = 0; i < n; i++) {
        if (strstr(v[i].name, "Payload")) continue; /* counted by the field-name rule for `payload` */
        fprintf(o, "%s%s", v[i].name, ++k % 6 ? " " : "\n");
    }
    fprintf(o, "\n");
    fclose(o);
}

/* ---------------------------------------------------------------- output */
static FILE *open_out(const char *dir, const char *name) {
    FILE *o = fopen(fmts("%s/%s", dir, name), "w");
    if (!o) die("cannot write", name);
    return o;
}
static int by_row_path(const void *a, const void *b) {
    const Type *x = &types[((const Row *)a)->t], *y = &types[((const Row *)b)->t];
    return x->file != y->file ? x->file - y->file : x->line - y->line;
}
static int by_breaks(const void *a, const void *b) {
    const Row *x = *(Row *const *)a, *y = *(Row *const *)b;
    int r = strcmp(x->lane, y->lane);
    if (r) return r;
    if ((x->needs[0] != 0) != (y->needs[0] != 0)) return (x->needs[0] != 0) - (y->needs[0] != 0);
    if (x->hall != y->hall) return x->hall - y->hall;
    if (x->lines_main != y->lines_main) return x->lines_main - y->lines_main;
    return x->t - y->t;
}
#define P(t) (files[types[t].file].path)
static void all(const char *out, const char *commit, const char *vpath) {
    load_verdicts(vpath);
    ffirst = calloc((size_t)ntypes, sizeof(int)); fcount = calloc((size_t)ntypes, sizeof(int));
    forder = malloc(sizeof(int) * (size_t)(nfields + 1));
    for (int i = 0; i < nfields; i++) forder[i] = i;
    qsort(forder, (size_t)nfields, sizeof(int), by_field_type);
    for (int i = nfields - 1; i >= 0; i--) { ffirst[fields[forder[i]].type] = i; fcount[fields[forder[i]].type]++; }
    tidx = malloc(sizeof(int) * (size_t)ntypes);
    for (int i = 0; i < ntypes; i++) tidx[i] = i;
    qsort(tidx, (size_t)ntypes, sizeof(int), by_tname);
    /* Debug written by hand, and traits that need Debug */
    for (int i = 0; i < nimpls; i++) {
        const Impl *m = &impls[i];
        int need = !strcmp(m->trait, "Error");
        if (!need) {
            const char *stack[64]; int sp = 0, steps = 0;
            stack[sp++] = m->trait;
            while (sp && !need && steps++ < 200) {
                const char *tr = stack[--sp];
                for (int k = 0; k < ntraits; k++) {
                    if (strcmp(traits[k].name, tr)) continue;
                    if (strstr(traits[k].supers, " Debug ") || strstr(traits[k].supers, " Error ")) need = 1;
                    for (int q = 0; q < ntraits && sp < 64; q++) {
                        char *w = fmts(" %s ", traits[q].name);
                        if (q != k && strstr(traits[k].supers, w)) stack[sp++] = traits[q].name;
                        free(w);
                    }
                }
            }
        }
        if (strcmp(m->trait, "Debug") && !need) continue;
        Cands c;
        const char *cr = files[m->file].crate;
        named_in(m->type, 0, m->file, &c);
        if (!c.n) {
            const Use *u = use_of(&files[m->file], m->type);
            if (u && strcmp(u->crate, "-")) { named_in(u->orig, u->crate, -1, &c); narrow(&c, u->mod); }
            if (!c.n) named_in(m->type, cr, -1, &c);
        }
        for (int k = 0; k < c.n; k++) {
            Type *t = &types[c.id[k]];
            if (!strcmp(m->trait, "Debug")) { t->hand_file = m->file; t->hand_line = m->line; }
            else if (!files[m->file].test_file) t->needs = m->trait;
        }
    }
    for (int t = 0; t < ntypes; t++) if (types[t].derives_error) types[t].needs = "derive(Error)";
    holds_text = calloc((size_t)ntypes, sizeof(int));
    held = calloc((size_t)ntypes, sizeof *held);
    for (int i = 0; i < nfields; i++) {
        Edge e = { fields[i].type };
        scan_type(types[e.holder].file, fields[i].from, fields[i].to, add_edge, &e, 0, 0);
    }
    make_rows();
    naming();
    for (int i = 0; i < nrows; i++) { chain(&rows[i]); rows[i].lane = lane_of(P(rows[i].t)); }
    qsort(rows, (size_t)nrows, sizeof *rows, by_row_path);
    for (int i = 0; i < nrows; i++) rowof[rows[i].t] = i;
    mark_carriers();
    candidates();
    qsort(cands, (size_t)ncands, sizeof *cands, by_exposure);
    display_sites();
    FILE *ds = open_out(out, "DISPLAY-SITES.tsv");
    fprintf(ds, "file\tline\tnames\tverdict\tlane\n");
    for (int i = 0; i < ndisp; i++) {
        const Verdict *v = verdict_at(files[disp[i].file].path, disp[i].line, 0);
        fprintf(ds, "%s\t%d\t%s\t%s\t%s\n", files[disp[i].file].path, disp[i].line, disp[i].names, v ? v->verdict : "not-read", lane_of(files[disp[i].file].path));
    }
    fclose(ds);

    FILE *o = open_out(out, "SECRET-TYPES.tsv");
    fprintf(o, "crate\tfile\tline\ttype\tcode\tmatch\tvalue\tdebug\tvis\tlane\twords\tfields\tfound\tcarrier_types\n");
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i]; Type *t = &types[r->t];
        fprintf(o, "%s\t%s\t%d\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n", t->crate, P(r->t), t->line, t->name, t->test ? "test" : "main", r->match,
                VNAME[r->cls], DNAME[debug_kind(r->t)], t->vis == 2 ? "pub" : t->vis ? "pub(..)" : "private", r->lane, r->wordsm[0] ? r->wordsm : "-", r->field[0] ? r->field : "-", r->by, r->via[0] ? r->via : "-");
    }
    fclose(o);
    o = open_out(out, "SECRET-BREAKS.tsv");
    fprintf(o, "crate\tfile\tline\ttype\tcode\tcan_hold\tholders_one_level\tfirst_three\tholders_chain\thand_debug_holders\tneeds_debug\tlines_naming_main\tlines_naming_test\tambiguous_nodes\n");
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i]; Type *t = &types[r->t];
        if (!t->derived) continue;
        fprintf(o, "%s\t%s\t%d\t%s\t%s\t%s\t%d\t%s\t%d\t%d\t%s\t%d\t%d\t%d\n", t->crate, P(r->t), t->line, t->name, t->test ? "test" : "main",
                can_hold(r) ? "yes" : "no", r->h1, r->h3[0] ? r->h3 : "-", r->hall, r->hand, r->needs[0] ? r->needs : "-", r->lines_main, r->lines_test, r->amb);
    }
    fclose(o);
    o = open_out(out, "CANDIDATES.tsv");
    fprintf(o, "rank\tfile\tline\tforms\thit_names\tsecret_type_named\tcrates_using\tverdict\tcarriers\n");
    for (int i = 0; i < ncands; i++) {
        Cand *c = &cands[i];
        const Verdict *v = verdict_at(files[c->file].path, c->line, 0);
        fprintf(o, "%d\t%s\t%d\t%s\t%s\t%d\t%d\t%s\t%s\n", i + 1, files[c->file].path, c->line, c->forms, c->hitn[0] ? c->hitn : "-", c->own, c->score,
                v ? v->verdict : "not-read", c->carriers);
    }
    fclose(o);

    /* ---- the page ---- */
    o = open_out(out, "SECRET-DEBUG.md");
    int n_main = 0, n_can = 0, d[3] = { 0 }, dc[3] = { 0 }, n_test = 0, n_doc = 0;
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i];
        if (types[r->t].test) { n_test++; continue; }
        n_main++; d[debug_kind(r->t)]++;
        if (r->doc_only) n_doc++;
        if (can_hold(r)) { n_can++; dc[debug_kind(r->t)]++; }
    }
    int read_n = 0, nf = 0, nno = 0, nt = 0, stale = 0, hits = 0;
    for (int i = 0; i < ncands; i++) {
        const Verdict *v = verdict_at(files[cands[i].file].path, cands[i].line, 0);
        hits += cands[i].hit > 0;
        if (!v) continue;
        read_n++;
        if (!strcmp(v->verdict, "FORMATS")) nf++; else if (!strcmp(v->verdict, "TEST")) nt++; else nno++;
    }
    for (int i = 0; i < nvd; i++) {
        int found = 0;
        for (int k = 0; k < ncands && !found; k++) found = cands[k].line == vd[i].line && !strcmp(files[cands[k].file].path, vd[i].file);
        for (int k = 0; k < ndisp && !found; k++) found = disp[k].line == vd[i].line && !strcmp(files[disp[k].file].path, vd[i].file);
        for (int k = 0; k < nrows && !found; k++) { Type *t = &types[rows[k].t]; found = t->hand_file >= 0 && t->hand_line == vd[i].line && !strcmp(files[t->hand_file].path, vd[i].file); }
        stale += !found;
    }
    fprintf(o, "# Which types of the port can hold a secret and can be printed\n\n");
    fprintf(o, "Made by lanes/t24/tools/secret.c (mode all) from the working tree at commit %s; verdicts from %s.\n", commit, "lanes/t24/tools/secret-verdicts.tsv");
    fprintf(o, "No Rust was changed and nothing of the port was run. Files are relative to the repository.\n");
    /* 1: the lines that let a value out */
    fprintf(o, "\n## 1. Lines outside tests that let a secret, or a text that can carry one, out (`read`)\n\n");
    fprintf(o, "Error, log or panic texts. \"Url\" is a type of the port; \"String\" rows are plain text values, not secret-holding types.\n");
    int nfs = 0;
    for (int i = 0; i < ncands; i++) {
        const Verdict *w = verdict_at(files[cands[i].file].path, cands[i].line, 0);
        nfs += w && !strcmp(w->verdict, "FORMATS") && !strncmp(w->type, "String", 6);
    }
    fprintf(o, "Of the %d Debug candidate lines read, %d are FORMATS IT and %d of those are plain strings: %s.\n\n", read_n, nf, nfs,
            nf == nfs ? "NO Debug line read formats a value of a secret-holding type" : "see the types");
    fprintf(o, "| file | line | type | the text it reaches |\n|---|---|---|---|\n");
    for (int i = 0; i < nvd; i++)
        if (!strcmp(vd[i].verdict, "FORMATS")) fprintf(o, "| %s | %d | %s | %s |\n", vd[i].file, vd[i].line, vd[i].type, vd[i].note);
    fprintf(o, "\nShown to the user or the model ON PURPOSE (a screen line, a command's output, a tool result); the coordinator decides:\n\n| file | line | type | the text |\n|---|---|---|---|\n");
    for (int i = 0; i < nvd; i++)
        if (!strcmp(vd[i].verdict, "SHOWN")) fprintf(o, "| %s | %d | %s | %s |\n", vd[i].file, vd[i].line, vd[i].type, vd[i].note);
    int nd_read = 0, nd_unread = 0;
    for (int i = 0; i < ndisp; i++) { if (verdict_at(files[disp[i].file].path, disp[i].line, 0)) nd_read++; else nd_unread++; }
    fprintf(o, "\nNOT READ, and so NOT CLEAN. Debug candidate lines (CANDIDATES.tsv): %d. Display sites by name (DISPLAY-SITES.tsv): %d of %d (%d read).\n\n", ncands - read_n, nd_unread, ndisp, nd_read);
    fprintf(o, "| crate | Debug candidates not read | Display sites not read |\n|---|---|---|\n");
    for (int a = 0; a < nfiles; a++) {
        if (a && !strcmp(files[a].crate, files[a - 1].crate)) continue;
        int x = 0, y = 0;
        for (int i = 0; i < ncands; i++) x += !strcmp(files[cands[i].file].crate, files[a].crate) && !verdict_at(files[cands[i].file].path, cands[i].line, 0);
        for (int i = 0; i < ndisp; i++) y += !strcmp(files[disp[i].file].crate, files[a].crate) && !verdict_at(files[disp[i].file].path, disp[i].line, 0);
        if (x || y) fprintf(o, "| %s | %d | %d |\n", files[a].crate, x, y);
    }
    /* 2: the short list */
    Row **s = malloc(sizeof *s * (size_t)(nrows + 1));
    int ns = 0, held_n = 0, none_n = 0;
    FILE *sl = open_out(out, "SHORT-LIST.tsv");
    fprintf(sl, "lane\tfile\tline\ttype\tdebug\tsecret_field\tholders_chain\thand_debug_holders\tneeds_debug\n");
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i];
        if (types[r->t].test || !r->cert[0]) continue;
        if (!types[r->t].derived) { none_n += debug_kind(r->t) == 0; continue; }
        fprintf(sl, "%s\t%s\t%d\t%s\tderived\t%s\t%d\t%d\t%s\n", r->lane, P(r->t), types[r->t].line, types[r->t].name, r->cert, r->hall, r->hand, r->needs[0] ? r->needs : "-");
        if (!r->hall && !r->hand && !r->needs[0]) s[ns++] = r; else held_n++;
    }
    fclose(sl);
    qsort(s, (size_t)ns, sizeof *s, by_breaks);
    fprintf(o, "\n## 2. Short list: certain by the field's name, derives Debug, nothing holds it (`tool`)\n\n");
    fprintf(o, "%d types can lose their derive today. %d more are certain by name and derive Debug but are held by another type or demanded by a trait (SHORT-LIST.tsv has both, with the chain length); %d certain ones already have no Debug.\n", ns, held_n, none_n);
    fprintf(o, "Names counted: password, passphrase, secret, api key, private key, authorization, cookie, a singular token, on a text field; names that only point at one (.._id, .._path, .._env, credential_key and the like) are out. The wide table (section 4) stays beside this list.\n");
    fprintf(o, "By name only, not read: a field may hold the NAME of a header or of a variable rather than the value (OfficialMcpAuthHeaderNames looks like one).\n");
    for (int i = 0; i < ns; i++) {
        Row *r = s[i];
        if (!i || strcmp(s[i - 1]->lane, r->lane)) {
            int c = 0;
            for (int k = i; k < ns && !strcmp(s[k]->lane, r->lane); k++) c++;
            fprintf(o, "\n### %s: %d\n\n| type | file:line | secret field | lines naming it |\n|---|---|---|---|\n", r->lane, c);
        }
        fprintf(o, "| %s | %s:%d | %s | %d |\n", types[r->t].name, P(r->t), types[r->t].line, r->cert, r->lines_main);
    }
    fprintf(o, "\n## 3. Sums\n\n- Rust Read calls on the port used: %d of 120. Files of the original read: 0.\n", reads_used);
    fprintf(o, "- %d .rs files under crates/, %d structs, enums, unions and type aliases, %d fields.\n", nfiles, ntypes, nfields);
    fprintf(o, "- %d types match a word: %d of the program's own code, %d of test code.\n", nrows, n_main, n_test);
    fprintf(o, "- Own code: Debug derived %d, written by hand %d, none %d; %d of them match only in a doc comment.\n", d[2], d[1], d[0], n_doc);
    fprintf(o, "- Own code, the matched field CAN HOLD text (by rule, `tool`): %d types: derived %d, by hand %d, none %d.\n", n_can, dc[2], dc[1], dc[0]);
    fprintf(o, "- Candidate formatting lines outside tests: %d (%d name a value of a holding type). Read: %d (FORMATS IT %d, DOES NOT %d, IN A TEST ONLY %d). Not read: %d.\n", ncands, hits, read_n, nf, nno, nt, ncands - read_n);
    fprintf(o, "- Candidates are EVERY formatting line outside test code (%d of them in files that name no holding type); %d formatting lines in test code are not candidates (by rule).\n", unnamed_cand, test_cand);
    int kinds[4] = { 0 }, nh = 0, nhl[4] = { 0 };
    for (int t = 0; t < ntypes; t++) {
        kinds[types[t].kind == 'S' ? 0 : types[t].kind == 'E' ? 1 : types[t].kind == 'U' ? 2 : 3]++;
        if (carrier[t] != 2 || types[t].test || (rowof[t] >= 0 && can_hold(&rows[rowof[t]]))) continue;
        const char *l = lane_of(P(t));
        nh++;
        nhl[!strcmp(l, "t18") ? 0 : !strcmp(l, "t23") ? 1 : !strcmp(l, "t26") ? 2 : 3]++;
    }
    fprintf(o, "- By kind, all code: %d structs, %d enums, %d unions, %d type aliases.\n", kinds[0], kinds[1], kinds[2], kinds[3]);
    fprintf(o, "- HOLDERS that no word names but that hold such a type and can be printed (lanes/t24/SECRET-HOLDERS.tsv): %d; t18 %d, t23 %d, t26 %d, no lane %d.\n", nh, nhl[0], nhl[1], nhl[2], nhl[3]);
    FILE *ho = open_out(out, "SECRET-HOLDERS.tsv");
    fprintf(ho, "crate\tfile\tline\ttype\tsecret_type_reached\tdebug\tvis\tlane\n");
    for (int i = 0; i < nfiles; i++)
        for (int t = 0; t < ntypes; t++) {
            if (types[t].file != i || carrier[t] != 2 || types[t].test || (rowof[t] >= 0 && can_hold(&rows[rowof[t]]))) continue;
            fprintf(ho, "%s\t%s\t%d\t%s\t%s (%s l.%d)\t%s\t%s\t%s\n", types[t].crate, P(t), types[t].line, types[t].name, types[root_of[t]].name, P(root_of[t]), types[root_of[t]].line,
                    DNAME[debug_kind(t)], types[t].vis == 2 ? "pub" : types[t].vis ? "pub(..)" : "private", lane_of(P(t)));
        }
    fclose(ho);
    fprintf(o, "- Verdict rows that match no line any more: %d.\n\n", stale);
    fprintf(o, "| crate | types (own code) | can hold | of these derived | by hand | none |\n|---|---|---|---|---|---|\n");
    for (int a = 0; a < nfiles; a++) {
        if (a && !strcmp(files[a].crate, files[a - 1].crate)) continue;
        int m = 0, c = 0, k[3] = { 0 };
        for (int i = 0; i < nrows; i++) {
            Type *t = &types[rows[i].t];
            if (t->test || strcmp(t->crate, files[a].crate)) continue;
            m++;
            if (can_hold(&rows[i])) { c++; k[debug_kind(rows[i].t)]++; }
        }
        if (m) fprintf(o, "| %s | %d | %d | %d | %d | %d |\n", files[a].crate, m, c, k[2], k[1], k[0]);
    }
    fprintf(o, "\n| word | rule | types it catches (all code) |\n|---|---|---|\n");
    for (int k = 0; k < NW; k++) fprintf(o, "| %s%s%s | %c | %d |\n", words[k].w, words[k].w2 ? " / " : "", words[k].w2 ? words[k].w2 : "", words[k].rule, words[k].types);
    int by[3] = { 0 };
    for (int i = 0; i < nrows; i++) if (!types[rows[i].t].test) by[!strcmp(rows[i].by, "by field name") ? 0 : !strcmp(rows[i].by, "by field type") ? 1 : 2]++;
    fprintf(o, "\nFound, own code: by field name only %d, by field type only %d (the carrier types themselves among these), by both %d.\n", by[0], by[1], by[2]);
    fprintf(o, "\n| carrier type or shape | types it catches (all code) |\n|---|---|\n");
    for (int k = 0; k < NC; k++) fprintf(o, "| %s | %d |\n", carriers[k].name, carriers[k].types);
    fprintf(o, "\nShapes: string-map is a map from text to text; string-pairs a Vec of text pairs; free-JSON a JSON value in a field named arguments, args, options, payload, body, params or input.\n");
    fprintf(o, "\nRules: S substring of the name without underscores; T one underscore segment; L the last segment; E the whole name.\n");
    fprintf(o, "value: text (String, path, map, bytes, JSON), type (another type that holds text, or an outside or generic type), dyn, none.\n\"Can hold\" is value text or type on a match by NAME (field, variant or tuple type name); a doc match alone is listed but not counted.\n");

    fprintf(o, "\n## 4. The wide table: types by owning lane: what breaks when the Debug goes (`tool`)\n\n");
    fprintf(o, "Own code, can hold, Debug derived; per lane: first those no trait demands, then by the length of the holder chain.\n");
    fprintf(o, "held = other types that hold it in a field and derive Debug: one level / whole chain. hand = hand-written Debug impls on that chain.\n");
    Row **v = malloc(sizeof *v * (size_t)(nrows + 1));
    int nv = 0;
    for (int i = 0; i < nrows; i++) if (!types[rows[i].t].test && can_hold(&rows[i]) && types[rows[i].t].derived) v[nv++] = &rows[i];
    qsort(v, (size_t)nv, sizeof *v, by_breaks);
    for (int i = 0; i < nv; i++) {
        Row *r = v[i]; Type *t = &types[r->t];
        if (!i || strcmp(v[i - 1]->lane, r->lane)) {
            int cnt = 0, free_ = 0;
            for (int k = i; k < nv && !strcmp(v[k]->lane, r->lane); k++) { cnt++; free_ += !v[k]->hall && !v[k]->needs[0] && !v[k]->hand; }
            fprintf(o, "\n### %s: %d types, %d that nothing holds and no trait demands\n\n| type | file:line | vis | words | held | hand | demanded by | lines naming |\n|---|---|---|---|---|---|---|---|\n", r->lane, cnt, free_);
        }
        fprintf(o, "| %s | %s:%d | %s | %s | %d/%d%s%s%s | %d | %s | %d |\n", t->name, P(r->t), t->line, t->vis == 2 ? "pub" : t->vis ? "pub(..)" : "priv", r->wordsm, r->h1, r->hall,
                r->h3[0] ? " (" : "", r->h3, r->h3[0] ? ")" : "", r->hand, r->needs[0] ? r->needs : "-", r->lines_main);
    }
    fprintf(o, "\n## 5. Types with a Debug written by hand (own code, can hold)\n\n| type | impl at | lane | read | what the read saw |\n|---|---|---|---|---|\n");
    for (int i = 0; i < nrows; i++) {
        Row *r = &rows[i]; Type *t = &types[r->t];
        if (t->test || !can_hold(r) || debug_kind(r->t) != 1) continue;
        const Verdict *w = verdict_at(files[t->hand_file].path, t->hand_line, 1);
        fprintf(o, "| %s | %s:%d | %s | %s | %s |\n", t->name, files[t->hand_file].path, t->hand_line, r->lane, w ? w->verdict : "not read", w ? w->note : "");
    }
    fprintf(o, "\n## 6. Not read and limits\n\n");
    fprintf(o, "- Display sites are found BY THE VARIABLE'S NAME only; a secret under another name, a value printed field by field or in a loop (crates/polybius/src/main.rs:103 prints response header values) is not listed.\n");
    fprintf(o, "- %d candidate lines are not read (lanes/t24/CANDIDATES.tsv, verdict not-read). They are NOT clean.\n", ncands - read_n);
    fprintf(o, "- Not seen by the tool: types, fields and impls made by a macro_rules expansion; a Debug demanded by a generic bound at a call site; `{:?}` behind a macro of the port; a secret in a field whose name holds no word of the list (body, content, output, value, options, config, key).\n");
    fprintf(o, "- Name resolution is by `use`, path, file and crate, not by the compiler: a holder count with an ambiguous name counts every candidate (column ambiguous_nodes of SECRET-BREAKS.tsv).\n");
    fclose(o);
}
