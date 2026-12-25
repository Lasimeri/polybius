# tools: for each registerTool( call of a plugin server, print the line, the
# tool's name (first quoted string after the call) and its description (the
# first quoted string after "description:").
# usage: awk -v out=OUT.tsv -f tools.awk server.ts...
function quoted(s,    q, i, r) {
    if (!match(s, /["'`]/)) return ""
    q = substr(s, RSTART, 1)
    r = substr(s, RSTART + 1)
    i = index(r, q)
    return i ? substr(r, 1, i - 1) : r
}
function flush() {
    if (line) {
        gsub(/[^ -~]/, "-", desc)
        print set, line, name, substr(desc, 1, 110) > out
        total[set]++
    }
    line = 0; name = ""; desc = ""; want = 0
}
BEGIN { OFS = "\t" }
FNR == 1 { flush(); set = FILENAME; sub(/.*packages\//, "", set); sub(/\/.*/, "", set) }
/registerTool\(/ {
    flush(); line = FNR
    rest = $0; sub(/.*registerTool\(/, "", rest)
    name = quoted(rest); want = 0
    next
}
line && name == "" && !want { name = quoted($0); if (name == "" && $0 ~ /[A-Za-z]/) { name = $1; sub(/,$/, "", name) } next }
line && desc == "" && /description:/ {
    rest = $0; sub(/.*description:/, "", rest)
    desc = quoted(rest)
    if (desc == "") want = 1
    next
}
line && want == 1 { desc = quoted($0); if (desc != "") want = 2 }
END { flush(); for (s in total) print "count " s " " total[s] }
