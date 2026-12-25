/* Run 10 of lane t24: the start of the resolver, as main() of sheets5.c does it.
 * Include after sheets5.c (with NO_SHEETS_MAIN). */
#define SVC_N 13
static void init10(const char *orig_root, const char *ledger, const char *jqprog, const char *port, const char *work) {
    root = orig_root; port_root = port;
    ensure_dir(work);
    excluded_f = out_open(work, "excluded-dirs.tsv");
    walk("", 0);
    fclose(excluded_f);
    qsort(files, (size_t)nfiles, sizeof *files, cmpfile);
    for (int i = 0; i < nfiles; i++) {
        long n; char *s = slurp(files[i].path, &n);
        for (long k = 0; k < n; k++) if (s[k] == '\n') files[i].lines++;
        free(s);
    }
    load_packages(jqprog);
    load_ledger(ledger);
    banned_init();
    syms = calloc((size_t)nfiles, sizeof *syms);
    decls = calloc((size_t)nfiles, sizeof *decls);
    unres = out_open(work, "unresolved.tsv");
    for (int i = 0; i < nfiles; i++) scan_imports(i);
    fclose(unres);
}
