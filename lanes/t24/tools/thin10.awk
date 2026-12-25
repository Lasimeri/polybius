# Lane t24 run 10: writes THIN.tsv from the list of the 12 thin files, the verdict table and
# PORT-AUDIT.tsv. A file without a row in the verdict table is NOT JUDGED.
# awk -v out=THIN.tsv -f thin10.awk thin-list.tsv thin-verdicts.tsv PORT-AUDIT.tsv
BEGIN { FS = OFS = "\t" }
FNR == 1 { part++ }
part == 1 { n++; path[n] = $1; next }
part == 2 { if (FNR > 1) { verdict[$1] = $2; basis[$1] = $3; why[$1] = $4 } next }
FNR == 1 { for (i = 1; i <= NF; i++) h[$i] = i; next }
{
    p = $h["ts_path"]
    rs[p] = $h["rust_path"]; tl[p] = $h["ts_lines"]; code[p] = $h["rs_code_lines"]
    val[p] = $h["values"]; typ[p] = $h["types"]; pub[p] = $h["found_pub"]; miss[p] = $h["nowhere"]
}
END {
    for (i = 1; i <= n; i++) if (path[i] in verdict) j++
    for (i = 1; i <= n; i++) if (path[i] in verdict) c[verdict[path[i]]]++
    printf "# %d thin files: judged %d, NOT JUDGED %d; WHOLE %d, PARTLY %d, A STAND-IN %d; the counts are those of lanes/t24/PORT-AUDIT.tsv (run 7), the verdicts those of tools/thin-verdicts.tsv\n", n, j, n - j, c["WHOLE"], c["PARTLY"], c["A STAND-IN"] > out
    print "ts_path", "rust_path", "ts_lines", "rs_code_lines", "exported_values", "values_found_pub", "values_nowhere", "exported_types", "ban_word_in_path", "verdict", "rests_on", "why" > out
    nw = split("bigmodel zai feishu lark weixin codingPlan coding-plan conversation-share oauth official-mcp", word, " ")
    for (i = 1; i <= n; i++) {
        p = path[i]
        v = (p in verdict) ? verdict[p] : "NOT JUDGED"
        b = (p in verdict) ? basis[p] : "-"
        w = (p in verdict) ? why[p] : "-"
        bw = "-"
        for (k = 1; k <= nw; k++) if (index(p, word[k])) { bw = word[k]; break }
        print p, rs[p], tl[p], code[p], val[p], pub[p], miss[p], typ[p], bw, v, b, w > out
    }
    printf "files %d, judged %d, not judged %d, whole %d, partly %d, stand-in %d\n", n, j, n - j, c["WHOLE"], c["PARTLY"], c["A STAND-IN"]
}
