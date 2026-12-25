# Run 4, deliverable 4: the 40 screen files beside the port's modules.
#   awk -F'\t' -v out=L/screens-port.tsv -v md=L/screens-port-section.md -f L/screens.awk \
#       R/ledger/port.tsv L/judged.tsv L/overlap-screens.tsv
# Input 1: ledger (port modules). Input 2: the judgment of each screen file (made
# by the lane, not by a tool). Input 3: names.c's table (area, path, lines).
FNR == 1 { nf++ }
nf == 1 {
    if ($12 ~ /^apps\/zcode-cli\/packages\/tui\/src\//) { k = $12; sub(/^apps\/zcode-cli\/packages\/tui\/src\//, "", k); rust[k] = $13 }
    next
}
nf == 2 { port[$1] = $2; basis[$1] = $3; note[$1] = $4; next }
FNR == 1 { print "area\tpath\tlines\tport_module\tbasis\tnote" > out; next }
{
    p = $2
    if (!(p in port)) { print "NO JUDGMENT " p; bad++; next }
    m = port[p]
    if (m != "none") { if (!(m in rust)) { print "NO SUCH MODULE " m; bad++ } m = rust[m] }
    print $1 "\t" p "\t" $3 "\t" m "\t" basis[p] "\t" note[p] > out
    n[$1]++; l[$1] += $3
    if (m == "none") { z[$1]++; zl[$1] += $3 } else if (note[p] ~ /^(partly|generic only)/) { h[$1]++; hl[$1] += $3 } else { y[$1]++; yl[$1] += $3 }
    r[basis[p]]++
}
END {
    print "## 11. Screens beside crates/zc-tui (run 4)\n" > md
    print "The 10 largest SCREEN files (classes of section 10) of four areas, lanes/t25/names.c,\njudged one by one: lanes/t25/screens-port.tsv. Made by lanes/t25/screens.awk. The\njudgment is the lane's, not a tool's: " r["READ"] " rows READ (first 60 lines of the original, port\nfiles not read), " r["BY NAMES"] " rows BY NAMES. A named module shows the same thing; it says nothing\nabout how complete it is.\n" > md
    print "| area | files | lines | with a module | lines | partly or generic only | lines | none | lines |\n|---|---|---|---|---|---|---|---|---|" > md
    split("Chat,Composer,Dialogs,Tool calls", A, ",")
    for (i = 1; i <= 4; i++) {
        a = A[i]
        printf "| %s | %d | %d | %d | %d | %d | %d | %d | %d |\n", a, n[a], l[a], y[a], yl[a], h[a], hl[a], z[a], zl[a] > md
        T[1] += n[a]; T[2] += l[a]; T[3] += y[a]; T[4] += yl[a]; T[5] += h[a]; T[6] += hl[a]; T[7] += z[a]; T[8] += zl[a]
    }
    printf "| all | %d | %d | %d | %d | %d | %d | %d | %d |\n", T[1], T[2], T[3], T[4], T[5], T[6], T[7], T[8] > md
    printf "rows %d, bad %d\n", T[1], bad
}
