# Grows sheets.c for run 5: awk -v out=NEW_FILE -f edit-sheets.awk sheets.c
# Every rule must fire; the END block fails otherwise.
function put(s) { print s > out }
function hit(k) { fired[k]++ }
/^typedef struct \{ char \*local, \*mod; int type; \} Bind;$/ {
    put("typedef struct { char *local, *mod; int type; char *orig; int line, reexport; } Bind;")
    put("static char *impmask; /* tokens of import statements */"); hit("bind"); next }
/^static void add_bind\(Outside \*o, const char \*local, const char \*mod, int type\) \{$/ {
    put("static void add_bind(Outside *o, const char *local, const char *orig, const char *mod, int type, int line) {"); hit("sig"); next }
/^    b->local = strdup\(local\); b->mod = strdup\(mod\); b->type = type;$/ {
    put($0); put("    b->orig = strdup(orig); b->line = line; b->reexport = 0;"); hit("fields"); next }
/add_bind\(o, tk\[j \+ 2\]\.s, mod, type\)/ { sub(/add_bind\(o, tk\[j \+ 2\]\.s, mod, type\)/, "add_bind(o, tk[j + 2].s, \"*\", mod, type, tl[j])"); put($0); hit("ns"); next }
/add_bind\(o, it\[k\]\.b, mod, type \|\| it\[k\]\.type\);/ {
    put("                    add_bind(o, it[k].b, it[k].a, mod, type || it[k].type, tl[first]); o->b[o->nb - 1].reexport = exp;"); hit("named"); next }
/add_bind\(o, tk\[j\]\.s, mod, type\);/ { sub(/add_bind\(o, tk\[j\]\.s, mod, type\)/, "add_bind(o, tk[j].s, \"default\", mod, type, tl[j])"); put($0); hit("def"); next }
/^        Ext \*e = ext_of\(o, mod\);$/ && !fired["mask"] {
    put("        if (impmask) for (int m = i; m <= from + 1; m++) impmask[m] = 1;"); put($0); hit("mask"); next }
/^\/\* ---- the nodes ---- \*\/$/ { put($0); inn = 1; hit("nodes"); next }
# after the dependency helpers, before tsv_field: the queue
/^static void tsv_field\(/ { put("#include \"queue.h\""); put(""); put($0); hit("inc"); next }
/argc != 9/ { put("    if (argc != 12) { fprintf(stderr, \"usage: ROOT LEDGER JQ PORT ORDER ORDER_FILES MAP OUT SERVICE_FILES SERVICE_EDGES NOTES\\n\"); return 2; }"); hit("argc"); next }
/^    load_map\(argv\[7\]\);$/ { put($0); put("    load_service_files(argv[9], argv[10]);"); put("    pf = calloc((size_t)nfiles, sizeof *pf);"); hit("load"); next }
/\/\* nodes of layers 0 and 1, and logger \*\// { put("    /* every node of the services that holds a ledger file */"); hit("c1"); next }
/int layer = atoi\(c\[0\]\), extra = !strcmp\(c\[3\], "logger"\);/ { put("        int layer = atoi(c[0]), extra = 0;"); hit("layer"); next }
/if \(layer > 1 && !extra\) continue;/ { hit("filter"); next }
/^    fclose\(of\);$/ && fired["c1"] && !fired["keep"] { put($0); hit("keep"); next }
/^    \/\* test files and their targets \*\/$/ {
    put("    { int k = 0; for (int i = 0; i < nnodes; i++) if (nodes[i].n) nodes[k++] = nodes[i]; nnodes = k; }")
    put($0); hit("drop"); next }
/fprintf\(o, "# Port sheet: %s \(layer %d%s\)\\n\\n"/ {
    put("        int lo = 99, hi = 0;")
    put("        for (int i = 0; i < N->n; i++) { int L = sf[N->f[i]].layer; if (L < lo) lo = L; if (L > hi) hi = L; }")
    put("        N->layer = lo;")
    put("        if (lo == hi) fprintf(o, \"# Port sheet: %s (file layer %d)\\n\\n\", N->name, lo);")
    put("        else fprintf(o, \"# Port sheet: %s (file layers %d to %d)\\n\\n\", N->name, lo, hi);")
    hit("title"); next }
/fprintf\(o, "\\n## Port order\\n\\n"\);/ {
    put("        fprintf(o, \"\\n## Port order (by FILE layer, then by importers in the package, lanes/t25)\\n\\n\");")
    put("        {")
    put("            int *by = calloc((size_t)N->n + 1, sizeof *by);")
    put("            memcpy(by, N->f, (size_t)N->n * sizeof *by);")
    put("            qsort(by, (size_t)N->n, sizeof *by, cmpqueue);")
    put("            for (int s = 0; s < N->n; s++) {")
    put("                fprintf(o, \"%d. %s (file layer %d)\", s + 1, files[by[s]].path, sf[by[s]].layer);")
    put("                if (sf[by[s]].comp_size > 1) fprintf(o, \" (one import circle with %s: ported together)\", files[partner(by[s])].path);")
    put("                fprintf(o, \"\\n\");")
    put("            }")
    put("            free(by);")
    put("        }")
    hit("order"); next }
/for \(int s = 0; s < N->n; s\+\+\) fprintf\(o, "%d\. %s%s\\n", s \+ 1/ { hit("oldorder"); next }
/^            N->exports \+= expnames.n;$/ { put($0); put("            pf[f].exports = expnames.n; pf[f].D = D[i]; pf[f].W = W[i]; pf[f].done = 1;"); put("            for (int t = 0; t < ntests; t++) for (int k = 0; k < tdeps[t].n; k++) if (tdeps[t].d[k].file == f) { pf[f].cases += tcases[t]; break; }"); hit("per"); next }
/if \(!nodes\[i\].extra\) idx\[ni25\+\+\] = i;/ { put($0); hit("idx"); next }
/# The 25 service directories of layers 0 and 1: what can be ported today/ {
    put("    fprintf(o, \"# The %d service directories with ledger files: what can be ported today\\n\\n\", ni25);"); hit("h1"); next }
/\| directory \| sheet \| layer \| files/ { sub(/\| layer \|/, "| lowest file layer |"); put($0); hit("th"); next }
/^    printf\("nodes %d; ledger files %d;/ { put("    write_queue(out, work, argv[11]);"); put($0); hit("call"); next }
{ put($0) }
END {
    n = split("bind sig fields ns named def mask inc argc load c1 layer filter drop title order oldorder per h1 th call", need, " ")
    for (i = 1; i <= n; i++) if (fired[need[i]] != 1) { print "rule " need[i] " fired " fired[need[i]] + 0; bad = 1 }
    if (bad) exit 1
    print "all " n " rules fired once"
}
