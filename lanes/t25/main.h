/* two passes of guicat.c: measure every file, then resolve imports and classify */
static struct m *ms;

static void lower(char *d, const char *s, size_t cap)
{
    size_t i = 0;
    for (; s[i] && i < cap - 1; i++)
        d[i] = (char)tolower((unsigned char)s[i]);
    d[i] = 0;
}

static long find_file(const char *rel)
{
    size_t lo = 0, hi = nfiles;
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        int c = strcmp(files[mid], rel);
        if (!c)
            return (long)mid;
        if (c < 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    return -1;
}

/* "a/b/../c" -> "a/c" in place */
static void normalise(char *p)
{
    char *part[128];
    int n = 0;
    for (char *t = strtok(p, "/"); t; t = strtok(NULL, "/")) {
        if (!strcmp(t, "."))
            continue;
        if (!strcmp(t, "..")) {
            if (n)
                n--;
            continue;
        }
        if (n < 128)
            part[n++] = t;
    }
    char out[4096];
    size_t o = 0;
    out[0] = 0;
    for (int i = 0; i < n; i++)
        o += snprintf(out + o, sizeof out - o, "%s%s", i ? "/" : "", part[i]);
    strcpy(p, out);
}

/* a relative or "@/" specifier to a measured file; -1 if none */
static long resolve(const char *from, const char *spec)
{
    char base[4096], cand[4200];
    if (!strncmp(spec, "@/", 2)) {
        snprintf(base, sizeof base, "%.*s/src/%s", (int)(strchr(from + 9, '/') - from), from, spec + 2);
    } else if (spec[0] == '.') {
        snprintf(base, sizeof base, "%.*s/%s", (int)(strrchr(from, '/') - from), from, spec);
    } else {
        return -1;
    }
    normalise(base);
    size_t n = strlen(base);
    char *dot = strrchr(base, '.');
    long k = find_file(base);
    if (k >= 0)
        return k;
    if (dot && (!strcmp(dot, ".js") || !strcmp(dot, ".jsx"))) {
        n = (size_t)(dot - base);
        base[n] = 0;
    }
    static const char *suf[] = {".ts", ".tsx", ".js", ".jsx", "/index.ts", "/index.tsx"};
    for (int i = 0; i < 6; i++) {
        snprintf(cand, sizeof cand, "%s%s", base, suf[i]);
        k = find_file(cand);
        if (k >= 0)
            return k;
    }
    return -1;
}

/* ban evidence: "path", "text:N", "import:SPEC"; "-" when nothing fired */
static void evidence(size_t f, const char *low, char *ev, size_t cap)
{
    size_t o = 0;
    ev[0] = 0;
    if (vendor_path(low))
        o += snprintf(ev + o, cap - o, "path");
    if (ms[f].vhits)
        o += snprintf(ev + o, cap - o, "%stext:%ld", o ? ";" : "", ms[f].vhits);
    for (const char *s = ms[f].specs; s && *s; s = strchr(s, '\n') + 1) {
        char spec[512], ls[512];
        snprintf(spec, sizeof spec, "%.*s", (int)(strchr(s, '\n') - s), s);
        lower(ls, spec, sizeof ls);
        long k = resolve(files[f], spec);
        int hit = vendor_path(ls);
        if (k >= 0) {
            char lk[4096];
            lower(lk, files[k], sizeof lk);
            /* locale tables name the vendor in user text; they are not vendor modules */
            if (!strstr(lk, "/i18n/") && (vendor_path(lk) || ms[k].vhits))
                hit = 1;
        }
        if (hit) {
            snprintf(ev + o, cap - o, "%simport:%s", o ? ";" : "", spec);
            break; /* the first such module is named */
        }
    }
    if (!ev[0])
        strcpy(ev, "-");
}

/* element children that render a field: ">" or "}", then "{name.property" */
static long data_children(const char *b)
{
    long n = 0;
    for (const char *p = b; *p; p++) {
        if (*p != '>' || (p > b && p[-1] == '='))
            continue;
        const char *q = skipws(p + 1);
        if (*q != '{')
            continue;
        q = skipws(q + 1);
        const char *w = q;
        while (idc((unsigned char)*q))
            q++;
        if (q > w && (*q == '.' || (*q == '?' && q[1] == '.')))
            n++;
    }
    return n;
}

int main(int argc, char **argv)
{
    if (argc < 5)
        die("usage", "guicat ROOT OUT.tsv IMPORTS.tsv packages/NAME...");
    root = argv[1];
    FILE *out = fopen(argv[2], "w");
    if (!out)
        die("cannot write", argv[2]);
    imps = fopen(argv[3], "w");
    if (!imps)
        die("cannot write", argv[3]);
    for (int i = 4; i < argc; i++)
        walk(argv[i]);
    qsort(files, nfiles, sizeof *files, cmpstr);
    ms = calloc(nfiles, sizeof *ms);
    if (!ms)
        die("out of memory", "measures");
    long total = 0;
    for (size_t f = 0; f < nfiles; f++) {
        char full[8192];
        snprintf(full, sizeof full, "%s/%s", root, files[f]);
        FILE *in = fopen(full, "rb");
        if (!in)
            die("cannot read", files[f]);
        fseek(in, 0, SEEK_END);
        long sz = ftell(in);
        fseek(in, 0, SEEK_SET);
        char *s = calloc(1, (size_t)sz + 16), *nc = calloc(1, (size_t)sz + 16), *bl = calloc(1, (size_t)sz + 16);
        if (!s || !nc || !bl || fread(s, 1, (size_t)sz, in) != (size_t)sz)
            die("read failed", files[f]);
        fclose(in);
        struct m *m = &ms[f];
        strcpy(m->zc, "-");
        for (long i = 0; i < sz; i++)
            m->lines += s[i] == '\n';
        const char *rel = files[f];
        strip(s, (size_t)sz, nc, bl);
        if (ends(rel, ".css") || ends(rel, ".scss") || ends(rel, ".html")) {
            m->vhits = vendor_hits(s);
        } else {
            m->vhits = vendor_hits(nc);
            word_scan(bl, (size_t)sz, m, rel);
            if (ends(rel, ".tsx") || ends(rel, ".jsx")) {
                jsx_scan(bl, (size_t)sz, m);
                m->data = data_children(bl);
            }
            for (const char *p = bl; (p = strstr(p, "createElement(")); p++)
                if (p - bl >= 6 && !strncmp(p - 6, "React.", 6))
                    m->jsx++;
            import_scan(nc, bl, (size_t)sz, m, rel);
            m->strtab = strtab_lines(nc);
            m->fns = runtime_fns(bl, (size_t)sz);
        }
        total += m->lines;
        free(s);
        free(nc);
        free(bl);
    }
    fprintf(out, "package\tpath\tlines\tjsx\tclass_style\thooks\thooks_state\texp_fn\texp_class\t"
                 "imp_electron\timp_zcode\tstrtab\thandlers\tsvc_refs\ttcalls\thtml_tags\tfns\tclass\tarea\trule\tban_evidence\tvendor_mentions\n");
    for (size_t f = 0; f < nfiles; f++) {
        struct m *m = &ms[f];
        const char *rel = files[f];
        char pkg[128], low[4096], lbase[512], ev[1024];
        const char *sl = strchr(rel + 9, '/');
        snprintf(pkg, sizeof pkg, "%.*s", (int)(sl - rel), rel);
        lower(low, rel, sizeof low);
        lower(lbase, strrchr(rel, '/') + 1, sizeof lbase);
        evidence(f, low, ev, sizeof ev);
        const char *rule;
        const char *cls = class_of(low, lbase, m, ev, &rule);
        /* run 4: a vendor finding (text or import) in a file that is not banned marks
         * it "mark:branches": the file is ported, its vendor branches are left out */
        int mark = strcmp(cls, "BANNED") && strcmp(cls, "TEST") && (m->vhits || strstr(ev, "import:"));
        if (!strcmp(cls, "ACCOUNT-TIED"))
            snprintf(ev, sizeof ev, "path-word:%s", account_word(low, lbase));
        if (mark) {
            char old[1024];
            snprintf(old, sizeof old, "%s", ev);
            snprintf(ev, sizeof ev, "mark:branches;%.1000s", old);
        }
        fprintf(out, "%s\t%s\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%s\t%ld\t%ld\t%ld\t%ld\t%ld\t%ld\t%s\t%s\t%s\t%s\t%ld\n",
                pkg, rel, m->lines, m->jsx, m->clsattr, m->hooks, m->state, m->expfn, m->expcls, m->electron, m->zc,
                m->strtab, m->handlers, m->svc, m->tcalls, m->html, m->fns, cls, area_of(low, lbase), rule, ev,
                m->vhits);
    }
    if (fclose(out) || fclose(imps))
        die("write failed", argv[2]);
    printf("files %zu lines %ld; skipped: %ld excluded dirs, %ld .d.ts, %ld .mts/.cts\n",
           nfiles, total, skipped_dirs, skipped_dts, skipped_mts);
    return 0;
}
