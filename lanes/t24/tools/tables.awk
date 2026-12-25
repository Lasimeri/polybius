# usage: awk -v out=DIR -f tables.awk DIR/census.tsv DIR/gaps.tsv DIR/banned.tsv DIR/edges.tsv
# writes DIR/summary.tsv (per package) and DIR/undecided.tsv
BEGIN { FS = "\t"; OFS = "\t" }
FNR == 1 { which++ }
which == 1 && FNR > 1 {
    p = $1; pk[p] = 1; path[++n] = $2; P[$2] = p; L[$2] = $3; K[$2] = $4; C[$2] = $6; I[$2] = $7
    if ($6 != "") { lf[p]++; ll[p] += $3 } else { f[p, $4]++; l[p, $4] += $3; tf[p]++; tl[p] += $3 }
    next
}
which == 2 && FNR > 1 { gap[$2] = 1; reach[$2] = $8; next }
which == 3 && FNR > 1 { ban[$2] = $5; next }
END {
    s = out "/summary.tsv"
    print "package", "ledger_files", "ledger_lines", "notin_files", "notin_lines", "source_f", "source_l", "test_f", "test_l", "fixture_f", "fixture_l", "script_f", "script_l", "config_f", "config_l" > s
    m = split("source test fixture build-script config", kinds, " ")
    for (p in pk) {
        line = p OFS (lf[p] + 0) OFS (ll[p] + 0) OFS (tf[p] + 0) OFS (tl[p] + 0)
        for (i = 1; i <= m; i++) line = line OFS (f[p, kinds[i]] + 0) OFS (l[p, kinds[i]] + 0)
        print line > s
    }
    u = out "/undecided.tsv"
    print "package", "path", "lines" > u
    for (i = 1; i <= n; i++) {
        x = path[i]
        if (C[x] != "" || K[x] != "source") continue
        if (x in gap) continue
        if (ban[x] == "by-path") continue
        if (P[x] ~ /-plugin$/) continue
        print P[x], x, L[x] > u
    }
}
