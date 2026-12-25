# Deliverable 3: a file of area Unknown (class not TEST) gets the area from which
# the most distinct files import it; a tie or no importer of a known area stays
# Unknown. One pass: moved files do not count as importers of their new area.
# Writes gui.tsv again with column 23 area_by_importers (column 19 unchanged).
#   awk -F'\t' -v out=L/gui.tsv -v list=L/unknown-moved.tsv -f L/assign.awk \
#       L/gui-edges.tsv L/gui.tsv
FNR == 1 { nfile++ }
nfile == 1 { if (!(($1, $2) in e)) { e[$1, $2] = 1; from[$2] = from[$2] SUBSEP $1 } next }
{ line[++n] = $0 }
FNR > 1 { area[$2] = $19; cls[$2] = $18; path[n] = $2; lines[$2] = $3 }
END {
    print "path\tclass\tlines\tnew_area\timporters_of_it\timporters_all_known" > list
    for (i = 2; i <= n; i++) {
        p = path[i]
        nf = split(line[i], f, "\t")
        if (nf > 22) nf = 22
        v = f[19]
        if (f[19] == "Unknown" && f[18] != "TEST") {
            total++
            split("", c); known = 0
            k = split(from[p], x, SUBSEP)
            for (j = 2; j <= k; j++) { a = area[x[j]]; if (a != "" && a != "Unknown" && x[j] != p) { c[a]++; known++ } }
            best = ""; bn = 0; tie = 0
            for (a in c) { if (c[a] > bn) { bn = c[a]; best = a; tie = 0 } else if (c[a] == bn) tie = 1 }
            if (bn > 0 && !tie) { v = best; moved[best]++; nm++; print p "\t" f[18] "\t" f[3] "\t" best "\t" bn "\t" known > list }
            else if (tie) ties++
            else none++
        }
        s = f[1]
        for (j = 2; j <= nf; j++) s = s "\t" f[j]
        newline[i] = s "\t" v
    }
    nf = split(line[1], f, "\t")
    if (nf > 22) nf = 22
    s = f[1]
    for (j = 2; j <= nf; j++) s = s "\t" f[j]
    print s "\tarea_by_importers" > out
    for (i = 2; i <= n; i++) print newline[i] > out
    printf "Unknown (not TEST) %d: moved %d, tie %d, no importer of a known area %d\n", total, nm, ties, none
    for (a in moved) printf "moved to %s\t%d\n", a, moved[a]
}
