# Joins three outputs of sums.awk into the table of numbers that moved.
#   awk -F'\t' -v out=OUT -f lanes/t25/sums3.awk committed.tsv oldclasses.tsv new.tsv
# Columns: file (or md table), column, the committed table, the old classes run with
# today's inputs, the repaired classes with today's inputs, what the classes moved
# (new - old), what the changed ledger and inputs moved (old - committed).
# Only rows where the three values differ are written; the count of equal ones is said.
FNR == 1 { file++ }
{
    k = $2 "\t" $3
    if (!(k in seen)) { seen[k] = 1; order[++n] = k }
    v[file, k] = $4
}
END {
    print "table\tcolumn\tcommitted\told_classes_today\tnew_classes_today\tby_classes\tby_inputs" > out
    for (i = 1; i <= n; i++) {
        k = order[i]
        a = ((1, k) in v) ? v[1, k] : "-"; b = ((2, k) in v) ? v[2, k] : "-"; c = ((3, k) in v) ? v[3, k] : "-"
        if (a == b && b == c) { same++; continue }
        print k "\t" a "\t" b "\t" c "\t" ((b == "-" || c == "-") ? "-" : c - b) "\t" ((a == "-" || b == "-") ? "-" : b - a) > out
        diff++
    }
    print "sums compared " n ", equal in all three " (same+0) ", moved " (diff+0)
}
