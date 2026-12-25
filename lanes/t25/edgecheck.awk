# Shows, for each sampled edge, the line of the importing file that the tool named,
# and the specifier of the statement it belongs to (that line or up to 40 below).
#   awk -F'\t' -v root=ROOT -f lanes/t25/edgecheck.awk lanes/t25/logic-graph-sample.tsv
function base(p) { sub(/.*\//, "", p); return p }
{
    f = root "/" $1; n = 0; text = ""; spec = ""; has = 0
    while ((getline l < f) > 0) {
        n++
        if (n == $2) text = l
        if (n >= $2 && n < $2 + 40 && spec == "") {
            if (match(l, /(from +|import *\(|import +)"[^"]+"/)) spec = substr(l, RSTART, RLENGTH)
        }
    }
    close(f)
    has = index(text, $3) > 0
    print base($1) ":" $2 " | name " $3 " | name on line " (has ? "yes" : "NO") " | " substr(text, 1, 90) " | " substr(spec, 1, 90) " | to " $4 " | " $5
}
