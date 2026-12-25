# Sums of logic-files.tsv by kind and package, and per count column; then the fixed
# sample: per kind (files in path order, N of them), rows int(N/16) + i*int(N/8),
# i = 0..7 (every N/8th file from row N/16), written to the file -v sample=.
#   awk -F'\t' -v sample=OUT -f lanes/t25/logic-sum.awk lanes/t25/logic-files.tsv
# Columns are found by the header.
NR == 1 { for (i = 1; i <= NF; i++) { h[i] = $i; c[$i] = i }; nf = NF; next }
{
    k = $(c["kind"]); if (!(k in n)) K[++nk] = k
    n[k]++; l[k] += $3; p[$1 " " k]++; pl[$1 " " k] += $3; P[$1] = 1
    path[k, n[k]] = $2; lines[k, n[k]] = $3
    for (i = 5; i <= nf - 2; i++) if ($i + 0 > 0) { files[h[i]]++; uses[h[i]] += $i }
    if (k == "UNCLEAR") why[$NF]++
}
END {
    print "kind files lines"
    for (j = 1; j <= nk; j++) print K[j], n[K[j]], l[K[j]]
    for (x in P) for (j = 1; j <= nk; j++) if ((x " " K[j]) in p) print "pkg", x, K[j], p[x " " K[j]], pl[x " " K[j]] | "sort"
    close("sort")
    print "count files uses"
    for (i = 5; i <= nf - 2; i++) print h[i], files[h[i]] + 0, uses[h[i]] + 0
    for (w in why) print "unclear", w, why[w] | "sort"
    close("sort")
    print "kind\trow\tN\tlines\tpath" > sample
    for (j = 1; j <= nk; j++) {
        k = K[j]; step = int(n[k] / 8); if (step < 1) step = 1
        start = int(step / 2); if (start < 1) start = 1
        for (i = 0; i < 8; i++) { r = start + i * step; if (r <= n[k]) print k "\t" r "\t" n[k] "\t" lines[k, r] "\t" path[k, r] > sample }
    }
}
