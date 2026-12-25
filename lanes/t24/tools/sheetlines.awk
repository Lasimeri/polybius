# awk -v root=ROOT/ -f sheetlines.awk SHEETS...
# Each export entry "- kind name LINE" of part (b): line LINE of the file holds the name
# (the declared name, "default" or "export" for a default or star export).
function load(p,   l, n) { if (p in N) return; n = 0; while ((getline l < (root p)) > 0) T[p, ++n] = l; close(root p); N[p] = n }
/^## packages\// { f = $2; load(f); b = 0; next }
/^\(b\)/ { b = 1; next }
/^\([cde]\)/ { b = 0; next }
b && /^- / {
    if ($2 == "re-export") next
    name = $3; line = $4 + 0
    if (match($0, /declared as [A-Za-z0-9_$]+/)) name = substr($0, RSTART + 12, RLENGTH - 12)
    total++
    l = T[f, line]
    if (index(l, name) || (name == "default" && l ~ /export/) || l ~ /^export (type )?\{/) next
    # a list export opens on an earlier line: look back to its "export {"
    for (q = line - 1; q > 0 && q > line - 80; q--) if (T[f, q] ~ /^export (type )?\{/) break
    bad++; if (bad <= 8) print "not on the line: " name " " f ":" line " |" substr(l, 1, 60)
}
END { printf "export entries checked: %d, name not on the line: %d\n", total, bad + 0 }
