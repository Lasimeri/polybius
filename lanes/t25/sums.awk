# Sums of tables, for comparing two runs of the same tool.
#   awk -v out=OUT -v tag=TAG -f lanes/t25/sums.awk TABLE...
# A .tsv file: first line is the header; a .md file: every markdown table, named by
# the last "## " heading and the running table number. Prints to OUT one line
# "TAG <tab> file <tab> column <tab> value": rows, and the sum of each column whose
# cells are all numbers (or "-"). A row whose first cell is "all" is left out of sums.
function base(f) { sub(/.*\//, "", f); return f }
function num(s) { gsub(/^ +| +$/, "", s); return s ~ /^-?[0-9]+(\.[0-9]+)?$/ }
function cell(key, col, v) {
    gsub(/^ +| +$/, "", v)
    if (v == "-" || v == "") return
    if (!num(v)) { bad[key SUBSEP col] = 1; return }
    sum[key SUBSEP col] += v; has[key SUBSEP col] = 1
}
function seen(key, ncol) { if (!(key in rows)) { order[++no] = key; rows[key] = 0; nc[key] = ncol } }
FNR == 1 { f = base(FILENAME); md = f ~ /\.md$/; sec = "(top)"; intab = 0; tn = 0 }
md && /^## / { sec = substr($0, 4, 40); intab = 0; next }
md {
    if (substr($0, 1, 1) != "|") { intab = 0; next }
    n = split($0, c, "|")
    if (!intab) { intab = 1; tn++; key = f " :: " sec " #" tn; seen(key, n - 2); for (i = 2; i < n; i++) { h = c[i]; gsub(/^ +| +$/, "", h); hd[key SUBSEP (i - 1)] = h }; next }
    if ($0 ~ /^\|[-: |]+$/) next
    t = c[2]; gsub(/^ +| +$/, "", t)
    if (t == "all") next
    rows[key]++
    for (i = 2; i < n; i++) cell(key, i - 1, c[i])
    next
}
{
    n = split($0, c, "\t"); key = f
    if (FNR == 1) { seen(key, n); for (i = 1; i <= n; i++) hd[key SUBSEP i] = c[i]; next }
    rows[key]++
    for (i = 1; i <= n; i++) cell(key, i, c[i])
}
END {
    for (j = 1; j <= no; j++) {
        k = order[j]
        print tag "\t" k "\trows\t" rows[k] > out
        for (i = 1; i <= nc[k]; i++)
            if (has[k SUBSEP i] && !bad[k SUBSEP i]) print tag "\t" k "\t" hd[k SUBSEP i] "\t" sum[k SUBSEP i] > out
    }
}
