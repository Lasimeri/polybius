# truth-page.awk (lane t25, run 9): OPEN-TRUTH.md from OPEN-TRUTH.tsv sorted by crate, file, line.
# Run: awk -f truth-page.awk -v OUT=OPEN-TRUTH.md -v COMMIT=hash truth-sorted.tsv
# SOURCE of a row: read = a verdict of truth-verdicts.tsv; subject = the tool on the names (or the file)
# that truth-subjects.tsv gives as the sentence's own missing item; open = no verdict; raw = the tool on
# the raw rule (every name of the sentence, or a named one-line file): not to be acted on.
BEGIN { FS = "\t" }
$1 == "id" { next }
{
    n++
    if ($14 == "read") src = "read"
    else if ($13 == "OPEN") src = "open"
    else if ($20 == "lane" && $12 != "file" && $12 != "own-empty" && ($10 != "" || $12 == "file-ported" || $12 == "lane-text")) src = "subject"
    else src = "raw"
    row[n] = $0; s[n] = src
    nsrc[src]++; v[$13, src]++; vt[$13]++; cr[$3, $13]++; crates[$3] = 1; lanes[$18] = 1
}
function p(x) { print x > OUT }
function item(i, f,    fact) {
    split(row[i], f, "\t")
    p("- `" f[4] ":" f[6] "` [" f[1] ", " f[13] ", " s[i] ", list " f[18] "]: " f[7])
    fact = ""
    if (f[15] != "-") fact = f[15]
    if (f[16] != "-") fact = (fact == "" ? f[16] : fact ". " f[16])
    if (fact == "" && s[i] == "subject") fact = "rule " f[12] ", names: " f[10]
    if (fact != "") p("  - fact: " fact)
}
END {
    p("# WHICH \"NOT PORTED\" SENTENCES ARE STILL TRUE (lane t25, runs 9 and 10, partial: wound down)")
    p("")
    p("Of " n " rows: " nsrc["read"] + 0 " have a verdict by a read; " nsrc["subject"] + 0 " by the tool with the names the sentence itself calls missing (lanes/t25/truth-subjects.tsv);")
    p(nsrc["raw"] + 0 " rest on the RAW rule and are NOT to be acted on; " nsrc["open"] + 0 " have no verdict (not reached).")
    p("The two lists below hold ONLY rows whose verdict rests on a read or on the subject rule.")
    p("")
    p("Written by lanes/t25/truth-page.awk from lanes/t25/OPEN-TRUTH.tsv (lanes/t25/truth.c), state of crates/ at HEAD " COMMIT " plus the working tree.")
    p("A module path with two colons is written with a slash in its place. A header sentence is quoted as the register holds it, cut at 400 characters.")
    p("")
    p("## Sums by verdict and source")
    p("")
    p("| verdict | read | subject | raw | open | all |")
    p("|---|---|---|---|---|---|")
    nv = split("STILL_TRUE STALE PARTLY NO_CLAIM UNSETTLED GONE OPEN", V, " ")
    for (i = 1; i <= nv; i++) p("| " V[i] " | " v[V[i], "read"] + 0 " | " v[V[i], "subject"] + 0 " | " v[V[i], "raw"] + 0 " | " v[V[i], "open"] + 0 " | " vt[V[i]] + 0 " |")
    p("")
    p("PARTLY: one part of the sentence is still true and one is stale; such a row stands in both lists.")
    p("NO_CLAIM: the sentence names no unported item (the register's rule took it wrongly, or it is a pointer or a recorded difference).")
    p("")
    p("## Sums by crate and verdict (all sources, raw included)")
    p("")
    p("| crate | STILL_TRUE | STALE | PARTLY | NO_CLAIM | UNSETTLED | GONE | OPEN |")
    p("|---|---|---|---|---|---|---|---|")
    for (i = 1; i <= n; i++) {
        split(row[i], f, "\t")
        if (!(f[3] in done)) {
            done[f[3]] = 1; order[++nc] = f[3]
            line = "| " f[3] " |"
            for (j = 1; j <= nv; j++) line = line " " cr[f[3], V[j]] + 0 " |"
            p(line)
        }
    }
    p("")
    p("## STILL NOT PORTED, by crate (read or subject rule only)")
    for (c = 1; c <= nc; c++) {
        head = 0
        for (i = 1; i <= n; i++) {
            split(row[i], f, "\t")
            if (f[3] != order[c] || (s[i] != "read" && s[i] != "subject") || (f[13] != "STILL_TRUE" && f[13] != "PARTLY")) continue
            if (!head) { p(""); p("### " order[c]); p(""); head = 1 }
            item(i)
        }
    }
    p("")
    p("## HEADER AND COMMENT LINES TO CORRECT, by lane list (read or subject rule only)")
    nl = split("t26 t23 t18 none", L, " ")
    for (c = 1; c <= nl; c++) {
        head = 0
        for (i = 1; i <= n; i++) {
            split(row[i], f, "\t")
            if (f[18] != L[c] || (s[i] != "read" && s[i] != "subject") || (f[13] != "STALE" && f[13] != "PARTLY")) continue
            if (!head) { p(""); p("### " (L[c] == "none" ? "no lane" : "lane " L[c])); p(""); head = 1 }
            item(i)
        }
    }
    p("")
    p("## UNSETTLED after a read")
    p("")
    for (i = 1; i <= n; i++) { split(row[i], f, "\t"); if (f[13] == "UNSETTLED") item(i) }
    p("")
    p("## NOT REACHED: no verdict (row ids, in the order of importers then file)")
    p("")
    line = ""
    for (i = 1; i <= n; i++) {
        split(row[i], f, "\t")
        if (s[i] != "open") continue
        line = line " " f[1]
        if (length(line) > 140) { p(substr(line, 2)); line = "" }
    }
    if (line != "") p(substr(line, 2))
    close(OUT)
}
