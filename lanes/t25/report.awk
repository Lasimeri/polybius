# Tables of GUI-CATALOGUE.md and the proposed ledger rows (lane t25).
# usage: awk -F'\t' -v out=TABLES.md -v rows=proposed-rows.tsv -f report.awk gui.tsv
NR == 1 { next }
{
    pkg = $1; sub(/^packages\//, "", pkg)
    l = $3 + 0; c = $18; a = $19; v = $22 + 0
    P[pkg] = 1; C[c] = 1; A[a] = 1
    pf[pkg, c]++; pl[pkg, c] += l; af[a, c]++; al[a, c] += l
    cf[c]++; cl[c] += l; tf++; tl += l
    if (v > 0 && c != "BANNED" && c != "TEST") { vf[a]++; vl[a] += l; vm[a] += v; VF++; VL += l; VM += v }
    if (c == "LOGIC" || c == "SCREEN")
        printf "?\t%s\t-\t?\t%d\t?\t?\t?\t?\t?\ttodo\t%s\t?\n", (c == "LOGIC" ? "PORT" : "SCREEN"), l, $2 > rows
}
END {
    nc = split("LOGIC SCREEN ACCOUNT-TIED BANNED PLATFORM PRESENTATION HTML-ONLY STRINGS TYPES TEST", ord, " ")
    np = split("client server zcode-server-cli desktop ui", po, " ")
    printf "### Files / lines by package and class\n\n| class |" > out
    for (j = 1; j <= np; j++) printf " %s |", po[j] > out
    printf " total |\n|---|" > out
    for (j = 0; j <= np; j++) printf "---|" > out
    printf "\n" > out
    for (i = 1; i <= nc; i++) {
        c = ord[i]; printf "| %s |", c > out
        for (j = 1; j <= np; j++) printf " %d / %d |", pf[po[j], c], pl[po[j], c] > out
        printf " %d / %d |\n", cf[c], cl[c] > out
    }
    printf "\nAll files %d, lines %d.\n\n### Lines by area and class (files in brackets for SCREEN)\n\n| area |", tf, tl > out
    for (i = 1; i <= nc; i++) printf " %s |", ord[i] > out
    printf "\n|---|" > out
    for (i = 1; i <= nc; i++) printf "---|" > out
    printf "\n" > out
    na = split("Boot|Shell|Sidebar|Header|Chat|Composer|Dialogs|Tool calls|Side panes|Automations|Workflows|Plugin store|Remote|Resources|Bots|Settings|Server|Shared|Unknown", ao, "[|]")
    for (k = 1; k <= na; k++) {
        a = ao[k]; printf "| %s |", a > out
        for (i = 1; i <= nc; i++) {
            c = ord[i]
            if (c == "SCREEN") printf " %d (%d) |", al[a, c], af[a, c] > out
            else printf " %d |", al[a, c] > out
        }
        printf "\n" > out
    }
    printf "\n### Files that mention the vendor and are NOT banned (tests left out)\n\nPorted; the mentions are left out line by line. Total %d files, %d lines, %d mentions.\n\n| area | files | lines | mentions |\n|---|---|---|---|\n", VF, VL, VM > out
    for (k = 1; k <= na; k++) if (vf[ao[k]]) printf "| %s | %d | %d | %d |\n", ao[k], vf[ao[k]], vl[ao[k]], vm[ao[k]] > out
    gone = cl["PLATFORM"] + cl["PRESENTATION"] + cl["HTML-ONLY"] + cl["BANNED"]
    printf "\n### The three sums (lines)\n\n| sum | without ACCOUNT-TIED counted as gone or kept | value |\n|---|---|---|\n" > out
    printf "| LOGIC | ACCOUNT-TIED apart | %d |\n| SCREEN | ACCOUNT-TIED apart | %d |\n", cl["LOGIC"], cl["SCREEN"] > out
    printf "| disappears or banned (PLATFORM+PRESENTATION+HTML-ONLY+BANNED) | ACCOUNT-TIED not in it | %d |\n", gone > out
    printf "| disappears or banned | ACCOUNT-TIED in it (the features are dropped) | %d |\n", gone + cl["ACCOUNT-TIED"] > out
    printf "| ACCOUNT-TIED | its own | %d |\n", cl["ACCOUNT-TIED"] > out
    printf "STRINGS %d, TYPES %d, TEST %d are in none of them.\n", cl["STRINGS"], cl["TYPES"], cl["TEST"] > out
}
