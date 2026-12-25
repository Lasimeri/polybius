# Fixed sampling rule for the check of the class rules (lane t25).
# Input: gui.tsv (already sorted by path). Population of a class: its files of
# at most cap lines. Picks, for i = 0..11, row int((2i+1)*N/24) of the N rows.
# usage: awk -F'\t' -v cap=300 -v out=FILE -f sample.awk gui.tsv
NR > 1 {
    all[$18]++
    if ($3 + 0 <= cap) {
        k = n[$18]++
        row[$18, k] = $2 "\t" $3 "\t" $20
    }
}
END {
    printf "class\tfiles\tpopulation\tpath\tlines\trule\n" > out
    for (c in n) {
        N = n[c]
        take = N < 12 ? N : 12
        for (i = 0; i < take; i++) {
            j = N < 12 ? i : int((2 * i + 1) * N / 24)
            printf "%s\t%d\t%d\t%s\n", c, all[c], N, row[c, j] > out
        }
        printf "%s all=%d pop=%d picked=%d\n", c, all[c], N, take
    }
}
