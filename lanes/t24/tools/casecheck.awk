# Control of the case counts: recounts it( and test( at the start of a LINE in every test file
# that a sheet lists and compares with the sheet's number.
#   awk -v root=ORIGINAL_ROOT/ -f casecheck.awk lanes/t24/sheets/*.md
/^- packages\/.*\.(test|spec)\.ts, [0-9]+, [0-9]+$/ {
    path = $2; sub(/,$/, "", path)
    if (!(path in tool)) tool[path] = $4 + 0
}
END {
    for (p in tool) {
        n = 0; f = root p
        while ((getline line < f) > 0) if (line ~ /^[ \t]*(await )?(it|test)(\.[a-zA-Z]+)*[(`]/) n++
        close(f)
        files++; t += tool[p]; g += n
        if (n != tool[p]) { bad++; if (bad <= 8) print "differs: " p " tool " tool[p] " line rule " n }
    }
    printf "test files %d; cases by the tool %d; by the line rule %d; files that differ %d\n", files, t, g, bad
}
