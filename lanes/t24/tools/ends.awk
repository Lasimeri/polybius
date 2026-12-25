# ends: join the chains with the verdicts of the catch blocks read by hand and
# write the count of ends per place.
# usage: awk -v out=OUT.tsv -f ends.awk catch-verdicts.tsv chains-7-8.tsv ...
# A CATCH row without a verdict is counted as UNREAD.
BEGIN { FS = "\t"; OFS = "\t" }
NR == FNR { v[$1] = $2; next }
{
    k = $4
    sub(/^apps\/zcode-cli\/packages\//, "", k)
    if ($3 == "CATCH") e = (k in v) ? v[k] : "UNREAD"
    else if ($3 == "NFF") e = "NOT_FOLLOWED_4_LINKS"
    else e = "NOT_FOLLOWED_NO_CALLER"
    n[$1, e]++; p[$1] = 1; kinds[e] = 1
}
END {
    m = split("SHOWN TO_THE_MODEL LOGGED_ONLY SWALLOWED PASSED_ON UNREAD NOT_FOLLOWED_4_LINKS NOT_FOLLOWED_NO_CALLER", col, " ")
    line = "place"
    for (i = 1; i <= m; i++) line = line OFS col[i]
    print line OFS "ends" > out
    for (q in p) {
        line = q; s = 0
        for (i = 1; i <= m; i++) { line = line OFS (n[q, col[i]] + 0); s += n[q, col[i]] }
        print line OFS s > out
    }
}
