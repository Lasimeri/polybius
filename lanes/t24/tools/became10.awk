# Lane t24 run 10: what the rows that became READY waited on in run 9's queue.
# awk -f became10.awk OLD_QUEUE NEW_QUEUE  (prints each old wait and how many rows had it)
BEGIN { FS = "\t" }
/^#/ || $1 == "pos" { next }
FNR == NR { rd[$3] = $18; w[$3] = $11 "; " $13 "; " $15 "; " $17; next }
$6 != "-" && $18 == "yes" && ($3 in rd) && rd[$3] == "no" {
    n = split(w[$3], a, "; ")
    for (i = 1; i <= n; i++) if (a[i] != "") c[a[i]]++
}
END { for (k in c) printf "%d\t%s\n", c[k], substr(k, 1, 120) }
