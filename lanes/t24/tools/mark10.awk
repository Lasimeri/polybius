# Lane t24 run 10: after the 26 RENAMED and FOLDED places of run 8 were read (all right),
# mark those rows of gap-verdicts.tsv `read` and list them in reread-r10.tsv.
# awk -v list=OUT_LIST -f mark10.awk gap-verdicts.tsv   (rewrites the table it reads)
BEGIN { FS = OFS = "\t" }
{
    if (($3 == "RENAMED" || $3 == "FOLDED") && $7 == "search line") { $7 = "read"; k++; key[k] = $1 OFS $2 }
    row[NR] = $0
}
END {
    if (!k) exit 0
    t = ARGV[1]
    close(t)
    for (i = 1; i <= NR; i++) print row[i] > t
    print "ts_path", "name" > list
    for (i = 1; i <= k; i++) print key[i] > list
    print "marked", k
}
