# awk -v root=ROOT/ -f linecheck.awk replacement-needs.tsv
# Each use1..use3 (path:line) must hold the used name on that line.
function load(p,   l, n) { if (p in N) return; n = 0; while ((getline l < (root p)) > 0) T[p, ++n] = l; close(root p); N[p] = n }
BEGIN { FS = "\t" }
FNR > 1 {
    for (i = 9; i <= 11; i++) {
        if ($i == "") continue
        k = split($i, a, ":"); load(a[1])
        name = $4; sub(/\..*/, "", name); sub(/^import\(.*$/, "import", name); if (name ~ /^\(/) name = "import"
        total++
        if (index(T[a[1], a[2] + 0], name)) continue
        ok = 0
        for (q = 1; q <= N[a[1]] && !ok; q++) if (match(T[a[1], q], "(^|[^A-Za-z0-9_])" name " as [A-Za-z0-9_]+")) {
            al = substr(T[a[1], q], RSTART, RLENGTH); sub(/.* as /, "", al)
            if (index(T[a[1], a[2] + 0], al)) ok = 1
        }
        if (ok) alias++; else { bad++; if (bad <= 5) print "not on the line: " name " " $i }
    }
}
END { printf "positions checked: %d, under an alias on the line: %d, neither: %d\n", total, alias + 0, bad + 0 }
