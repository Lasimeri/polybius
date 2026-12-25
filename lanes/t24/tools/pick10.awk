# Lane t24 run 10: the RENAMED and FOLDED rows of gap-verdicts.tsv that rest on a search line.
# awk -v from=1 -v to=13 -f pick10.awk gap-verdicts.tsv
BEGIN { FS = "\t" }
($3 == "RENAMED" || $3 == "FOLDED") && $7 == "search line" {
    n++
    if (n < from || n > to) next
    ts = $1; sub(/^packages\//, "", ts)
    printf "%d L%d %s %s | %s | %s\n", n, NR, $3, substr($2, 1, 60), substr($4, 1, 130), substr(ts, 1, 80)
    printf "    ev: %s\n", substr($5, 1, 170)
    printf "    sn: %s\n", substr($6, 1, 170)
}
END { if (from == 1) print "rows", n }
