# Groups the candidate lines into Read windows of at most 150 lines, the windows with the best rank first.
# awk -f windows.awk -v out=WINDOWS.tsv CANDIDATES.tsv
# out: best_rank  file  offset  limit  number_of_lines  lines
BEGIN { FS = "\t" }
NR > 1 && $8 == "not-read" {
    f = $2; l = $3 + 0; n[f]++
    k = n[f]
    # insert sorted by line within the file
    while (k > 1 && line[f, k - 1] > l) { line[f, k] = line[f, k - 1]; rank[f, k] = rank[f, k - 1]; k-- }
    line[f, k] = l; rank[f, k] = $1 + 0
}
END {
    w = 0
    for (f in n) {
        s = 1
        while (s <= n[f]) {
            e = s
            while (e < n[f] && line[f, e + 1] - line[f, s] <= 120) e++
            w++
            best[w] = 1e9; list = ""
            for (i = s; i <= e; i++) { if (rank[f, i] < best[w]) best[w] = rank[f, i]; list = list (list == "" ? "" : ",") line[f, i] }
            a = line[f, s] - 18; if (a < 1) a = 1
            row[w] = f "\t" a "\t" (line[f, e] + 8 - a + 1) "\t" (e - s + 1) "\t" list
            s = e + 1
        }
    }
    # order by best rank (ranks are distinct)
    for (i = 1; i <= w; i++) at[best[i]] = i
    m = 0
    for (r = 1; m < w && r < 100000; r++) if (r in at) { m++; print r "\t" row[at[r]] > out }
}
