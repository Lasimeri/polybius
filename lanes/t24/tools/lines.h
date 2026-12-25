/* census.c's lexer, token for token, that also records the line of every token
 * (lane t24, run 5). The follower of run 4 lost its place in template literals. */
static int *tl; static int ctl_;
static const char *lmark; static int lline;
static void push_at(char t, const char *s, size_t n, const char *at) {
    while (lmark < at) { if (*lmark == '\n') lline++; lmark++; }
    push(t, s, n);
    if (ntk > ctl_) { ctl_ = ntk + 1024; tl = realloc(tl, (size_t)ctl_ * sizeof *tl); }
    tl[ntk - 1] = lline;
}
static void lex_lines(const char *p) {
    for (int i = 0; i < ntk; i++) free(tk[i].s);
    ntk = 0; lmark = p; lline = 1;
    int depth[128], nd = 0, brace = 0;
    while (*p) {
        char c = *p;
        if (isspace((unsigned char)c)) { p++; continue; }
        if (c == '/' && p[1] == '/') { while (*p && *p != '\n') p++; continue; }
        if (c == '/' && p[1] == '*') { const char *e = strstr(p + 2, "*/"); p = e ? e + 2 : p + strlen(p); continue; }
        if (c == '"' || c == '\'') {
            const char *s = p + 1;
            while (*s && *s != c && *s != '\n') { if (*s == '\\' && s[1]) s++; s++; }
            if (*s == c) { push_at('s', p + 1, (size_t)(s - p - 1), p); p = s + 1; continue; }
            push_at('p', p, 1, p); p++; continue;
        }
        if (c == '`' || (c == '}' && nd && brace == depth[nd - 1])) {
            int resumed = c == '}';
            if (resumed) { nd--; push_at('p', "}", 1, p); }
            const char *s = p + 1;
            while (*s && *s != '`' && !(*s == '$' && s[1] == '{')) { if (*s == '\\' && s[1]) s++; s++; }
            if (*s == '`') {
                if (!resumed) push_at('s', p + 1, (size_t)(s - p - 1), p); else push_at('s', "", 0, p);
                p = s + 1;
            } else if (*s) {
                push_at('p', "{", 1, s);
                if (nd < 128) depth[nd++] = brace;
                p = s + 2;
            } else p = s;
            continue;
        }
        if (c == '/' && regex_may_start()) {
            const char *s = p + 1;
            int cls = 0;
            while (*s && *s != '\n' && (cls || *s != '/')) {
                if (*s == '\\' && s[1]) s++;
                else if (*s == '[') cls = 1;
                else if (*s == ']') cls = 0;
                s++;
            }
            if (*s == '/') { push_at('s', "", 0, p); p = s + 1; while (isalpha((unsigned char)*p)) p++; continue; }
        }
        if (isalnum((unsigned char)c) || c == '_' || c == '$' || (unsigned char)c >= 128) {
            const char *s = p;
            while (isalnum((unsigned char)*s) || *s == '_' || *s == '$' || (unsigned char)*s >= 128) s++;
            push_at('i', p, (size_t)(s - p), p);
            p = s;
            continue;
        }
        if (c == '{') brace++;
        if (c == '}') brace--;
        push_at('p', p, 1, p);
        p++;
    }
}
static void load_tokens(int f) { char *s = slurp(files[f].path, NULL); lex_lines(s); free(s); }
