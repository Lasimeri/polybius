# row.awk (lane t25, run 10): the fields of named rows of OPEN-TRUTH.tsv, in lines of at most 195 characters.
# Run: awk -f row.awk -v IDS="R91 R448" OPEN-TRUTH.tsv
BEGIN { FS = "\t"; n = split(IDS, a, " "); for (i = 1; i <= n; i++) want[a[i]] = 1 }
$1 in want {
    f = $4; sub(/^crates\//, "", f)
    printf "== %s %s:%s [%s %s] imp=%s\n", $1, f, $6, $11, $13, $17
    s = $7; m = length(s); if (m > 560) m = 560
    for (i = 1; i <= m; i += 190) print "  " substr(s, i, (m - i + 1 < 190) ? m - i + 1 : 190)
    if ($8 != "-" || $10 != "") print "  file=" $8 " (" $9 ") names=" substr($10, 1, 120)
    if ($14 != "read" && ($15 != "-" || $16 != "-")) { p = $15 " " $16; gsub(/crates\//, "", p); print "  tool: " substr(p, 1, 150) }
}
