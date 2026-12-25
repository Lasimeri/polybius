# Lane t24 run 11: PORTED-SINCE.tsv and PORTED-SINCE.md, the files ported since the audit commit.
# awk -v tsv=PORTED-SINCE.tsv -v md=PORTED-SINCE.md -v commit=HASH -f since11.awk \
#     ported-since-26c197d.tsv ported-verdicts.tsv work/audit-CRATE.tsv ...
# The counts and classes are those of tools/audit.c (run 7); the verdicts those of the verdict table.
BEGIN { FS = OFS = "\t" }
FNR == 1 { part++ }
part == 1 {
    if ($0 ~ /^#/) { if (match($0, /content at [0-9a-f]+/)) head = substr($0, RSTART + 11, RLENGTH - 11); next }
    if ($1 == "rust_file") next
    n++; id[n] = $5; rsp[n] = $1; before[n] = $2; atlist[n] = $3; orig[n] = $4; next
}
part == 2 { if (FNR > 1) { k = $1 SUBSEP $2; verdict[k] = $3; place[k] = $4; lane[k] = $5; basis[k] = $6; why[k] = $7 } next }
FNR == 1 { for (i = 1; i <= NF; i++) h[$i] = i; next }
{
    i = $h["id"]
    ts[i] = $h["ts_path"]; tl[i] = $h["ts_lines"]; rl[i] = $h["rs_lines"]
    val[i] = $h["values"]; typ[i] = $h["types"]; pub[i] = $h["found_pub"]; priv[i] = $h["found_private"]
    meth[i] = $h["found_method"]; astype[i] = $h["found_as_type"]; moved[i] = $h["moved"]; none[i] = $h["nowhere"]
    names[i] = $h["nowhere_names"]; cls[i] = $h["classes"]; words[i] = $h["header_words"]
}
END {
    for (r = 1; r <= n; r++) {
        i = id[r]
        if (!(i in ts) || ts[i] != orig[r]) { printf "no audit row for ledger id %s (%s)\n", i, orig[r]; bad = 1 }
    }
    if (bad) exit 2
    print "id", "ts_path", "rust_path", "ts_lines", "rs_lines_at_26c197d", "rs_lines_at_list_head", "rs_lines", "exported_values", "exported_types", "found_pub", "found_private", "found_method", "found_as_type", "moved", "nowhere", "nowhere_names", "classes", "header_words", "verdicts_of_nowhere_names", "rests_on" > tsv
    for (r = 1; r <= n; r++) {
        i = id[r]; v = "-"; b = "-"
        m = split(names[i], nm, " ")
        for (q = 1; q <= m; q++) {
            k = orig[r] SUBSEP nm[q]
            one = nm[q] "=" ((k in verdict) ? verdict[k] : "NOT JUDGED")
            v = (q == 1) ? one : v "; " one
            if (k in verdict) b = (b == "-") ? basis[k] : b "; " basis[k]
            count[(k in verdict) ? verdict[k] : "NOT JUDGED"]++
            total++
        }
        if (cls[i] ~ /BY-NAMES-WHOLE/) whole++
        if (cls[i] ~ /GAPS/) gaps++
        if (cls[i] ~ /TYPES-ONLY/) types++
        if (cls[i] ~ /MOVED/) mv++
        if (cls[i] ~ /HEADER-OPEN/) open++
        lines_ts += tl[i]; lines_rs += rl[i]
        print i, orig[r], rsp[r], tl[i], before[r], atlist[r], rl[i], val[i], typ[i], pub[i], priv[i], meth[i], astype[i], moved[i], none[i], (names[i] == "" ? "-" : names[i]), cls[i], (words[i] == "" ? "-" : words[i]), v, b > tsv
    }
    printf "# Files ported since the audit's commit 26c197d, by names\n\n" > md
    printf "Files ported since the audit: %d (%d lines of the original, %d lines of Rust). By names: BY-NAMES-WHOLE %d, TYPES-ONLY %d, GAPS %d, MOVED %d; HEADER-OPEN (beside another class) %d.\n", n, lines_ts, lines_rs, whole, types, gaps, mv, open > md
    printf "Names found nowhere: %d; after one read each: NOT PORTED %d, RENAMED %d, FOLDED %d, NOT NEEDED IN ONE PROCESS %d, HEADER SAYS SO %d, not judged %d.\n\n", total, count["NOT PORTED"], count["RENAMED"], count["FOLDED"], count["NOT NEEDED IN ONE PROCESS"], count["HEADER SAYS SO"], count["NOT JUDGED"] > md
    printf "## NOT PORTED, with the lane that owns the file\n\n" > md
    if (!count["NOT PORTED"]) printf "None.\n" > md
    else for (r = 1; r <= n; r++) {
        m = split(names[id[r]], nm, " ")
        for (q = 1; q <= m; q++) { k = orig[r] SUBSEP nm[q]; if (verdict[k] == "NOT PORTED") printf "- %s, %s: %s\n", orig[r], nm[q], lane[k] > md }
    }
    printf "\n## The files\n\nState of the working tree at commit %s; the coordinator's list was made at %s. A name found proves no body; a type is counted and not looked up.\n\n", commit, head > md
    printf "| id | original | lines | Rust lines | values | types | nowhere | classes |\n|---|---|---|---|---|---|---|---|\n" > md
    for (r = 1; r <= n; r++) { i = id[r]; printf "| %s | %s | %s | %s | %s | %s | %s | %s |\n", i, orig[r], tl[i], rl[i], val[i], typ[i], none[i], cls[i] > md }
    printf "\n## The names found nowhere\n\n| original | name | verdict | Rust place | rests on | why |\n|---|---|---|---|---|---|\n" > md
    for (r = 1; r <= n; r++) {
        m = split(names[id[r]], nm, " ")
        for (q = 1; q <= m; q++) { k = orig[r] SUBSEP nm[q]; printf "| %s | %s | %s | %s | %s | %s |\n", orig[r], nm[q], (k in verdict) ? verdict[k] : "NOT JUDGED", place[k], basis[k], why[k] > md }
    }
    printf "\n## Made by\n\n- `tcc -Wall -Werror -run lanes/t24/tools/audit.c ORIGINAL ledger/port.tsv . lanes/t24/rerun-r11 %s lanes/t24/tools/audit-verdicts.tsv CRATE` for CRATE = zc-rpc and zc-services (writes rerun-r11/work/audit-CRATE.tsv).\n- `awk -v tsv=.. -v md=.. -v commit=%s -f lanes/t24/tools/since11.awk coordinator-tools/ported-since-26c197d.tsv lanes/t24/tools/ported-verdicts.tsv lanes/t24/rerun-r11/work/audit-zc-rpc.tsv lanes/t24/rerun-r11/work/audit-zc-services.tsv`.\n", commit, commit > md
    printf "files %d; whole %d, types-only %d, gaps %d; names nowhere %d, not ported %d, not judged %d\n", n, whole, types, gaps, total, count["NOT PORTED"], count["NOT JUDGED"]
}
