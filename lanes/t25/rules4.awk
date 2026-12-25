# Run 4, deliverable 3: the catalogue before and after the repair of R03, R09, R12.
#   awk -F'\t' -v out=L/rules4-section.md -v moved=L/rules4-moved.tsv -f L/rules4.awk \
#       L/gui.before.tsv L/gui.tsv L/sample1.tsv L/sample2.tsv
# Expected class of a sampled file:
#   sample1 (no verdict column; run 1's text): the class of gui.before.tsv, except
#   the two bans run 1 names as LOST by its repair, which are BANNED.
#   sample2: verdict ok = the class in the sample; wrong = the three generic files
#   "not BANNED", the two pptx/presentation files HTML-ONLY, toast "not
#   PRESENTATION"; unclear = counted apart.
BEGIN {
    T = "## 10. Rules repaired (run 4)\n\nThis section replaces the class numbers of sections 1, 4 and 7, which stay as run 1 wrote them.\nAREA-NEEDS.md and the services tables were made from the classes BEFORE this repair.\n\n"
    T = T "- R03 (ban): BANNED only when the PATH names the vendor, or the path carries an account\n  word of R05 AND the text has 3 vendor mentions per 100 lines. Text or imports alone never\n  ban. MARK: a file that is not BANNED and not TEST and has a vendor mention in its text or\n  an import of a vendor module gets the value `mark:branches` first in the column\n  `ban_evidence` (no new column): the file is ported, its vendor branches are left out.\n"
    T = T "- R09 (HTML-ONLY): the path list also holds `pptx` and `/presentation/`.\n"
    T = T "- R12 (PRESENTATION by primitive path): not for a file that holds logic, meaning 3 or more\n  state hooks AND 40 or more function bodies (it then goes on to the later rules).\n\n"
    T = T "Commands: guicat.c, then assign.awk (writes column 23), then\n`awk -F'\\t' -v out=L/rules4-section.md -v moved=L/rules4-moved.tsv -f L/rules4.awk\nL/gui.before.tsv L/gui.tsv L/sample1.tsv L/sample2.tsv`. gui.before.tsv is the unrepaired\ntool's output, equal to run 1's gui.tsv in class, rule, ban_evidence and lines on all rows.\n"
}
FNR == 1 { nf++; next }
nf == 1 { bc[$2] = $18; bl[$2] = $3; next }
nf == 2 {
    ac[$2] = $18; arule[$2] = $20; n++; p[n] = $2
    Bf[bc[$2]]++; Bl[bc[$2]] += bl[$2]; Af[$18]++; Al[$18] += $3
    if ($21 ~ /^mark:branches|;mark:branches/) { mk[$18]++; mkl[$18] += $3 }
    if (bc[$2] != $18) { k = bc[$2] "\t" $18; mf[k]++; ml[k] += $3; print bc[$2] "\t" $18 "\t" $3 "\t" $20 "\t" $2 > moved }
    next
}
nf == 3 {
    f = $4; e = bc[f]
    if (f ~ /accountConnectionLossSuggestion\.ts$/ || f ~ /BrowserOAuthLoginButton\.tsx$/) e = "BANNED"
    s1n[$1]++
    if (ac[f] != e) { s1w[$1]++; bad[++nb] = "sample1\t" $1 "\t" ac[f] "\t" e "\t" f }
    if (bc[f] != e) s1b[$1]++
    next
}
nf == 4 {
    f = $3; c = $1; s2n[c]++
    if ($4 == "unclear") { s2u[c]++; if (ac[f] != bc[f]) bad[++nb] = "sample2-unclear\t" c "\t" ac[f] "\t-\t" f; next }
    w = 0
    if ($4 == "ok") { if (ac[f] != c) { w = 1; e = c } }
    else {
        s2b[c]++
        if (f ~ /pptx|\/presentation\//) { e = "HTML-ONLY"; w = ac[f] != e }
        else if (c == "BANNED") { e = "not BANNED"; w = ac[f] == "BANNED" }
        else { e = "not " c; w = ac[f] == c }
    }
    if (w) { s2w[c]++; bad[++nb] = "sample2\t" c "\t" ac[f] "\t" e "\t" f }
}
END {
    nc = split("LOGIC SCREEN ACCOUNT-TIED BANNED PLATFORM PRESENTATION HTML-ONLY STRINGS TYPES TEST", C, " ")
    print T > out
    print "| class | files before | lines before | files after | lines after | marked files after | marked lines |" > out
    print "|---|---|---|---|---|---|---|" > out
    for (i = 1; i <= nc; i++) {
        c = C[i]
        printf "| %s | %d | %d | %d | %d | %d | %d |\n", c, Bf[c], Bl[c], Af[c], Al[c], mk[c], mkl[c] > out
        a += Bf[c]; b += Bl[c]; d += Af[c]; e2 += Al[c]; g += mk[c]; h += mkl[c]
    }
    printf "| all | %d | %d | %d | %d | %d | %d |\n\n", a, b, d, e2, g, h > out
    print "Rows that changed class:\n\n| old | new | files | lines |\n|---|---|---|---|" > out
    for (i = 1; i <= nc; i++) for (j = 1; j <= nc; j++) {
        k = C[i] "\t" C[j]
        if (k in mf) { printf "| %s | %s | %d | %d |\n", C[i], C[j], mf[k], ml[k] > out; tf += mf[k]; tl += ml[k] }
    }
    printf "| all changes | | %d | %d |\n\n", tf, tl > out
    print "Both samples under the new rules (counts of wrong):\n\n| class | sample1 read | wrong before run 4 | wrong now | sample2 read | wrong before run 4 | wrong now | unclear |\n|---|---|---|---|---|---|---|---|" > out
    for (i = 1; i <= nc; i++) {
        c = C[i]
        if (!(c in s1n) && !(c in s2n)) continue
        printf "| %s | %d | %d | %d | %d | %d | %d | %d |\n", c, s1n[c], s1b[c], s1w[c], s2n[c], s2b[c], s2w[c], s2u[c] > out
        x += s1n[c]; y += s1b[c]; z += s1w[c]; q += s2n[c]; r += s2b[c]; t += s2w[c]; u += s2u[c]
    }
    printf "| all | %d | %d | %d | %d | %d | %d | %d |\n\n", x, y, z, q, r, t, u > out
    print "Sampled files that are wrong now (or unclear and moved): sample, sampled class, new class, expected.\n" > out
    for (i = 1; i <= nb; i++) { split(bad[i], v, "\t"); printf "- %s, %s: now %s, expected %s: %s\n", v[1], v[2], v[3], v[4], v[5] > out }
    print "\nLimits, not repaired a second time:\n\n- smooth-metric-value.tsx (an animated number) passes the new R12 test and falls to R15\n  LOGIC: a miss. A test on state hooks AND event handlers would keep it PRESENTATION.\n- The two sample1 bans lost by run 1's repair stay lost, and LoginApiKeyForm.tsx is now\n  only marked: account code whose path holds no vendor name and no account word of R05\n  (login, credential, oauth, account are not in that list) is inside LOGIC and SCREEN.\n- Both samples drove repairs, so these counts are optimistic; no file was read in run 4." > out
}
