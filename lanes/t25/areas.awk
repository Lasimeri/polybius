# Writes AREA-NEEDS.md and base-gap.tsv.
#   awk -F'\t' -v out=L/AREA-NEEDS.md -v gap=L/base-gap.tsv -f L/areas.awk \
#       L/gui.tsv L/gui-edges.tsv lanes/t24/banned.tsv
# Direct: the base files a SCREEN file imports itself. Closure: from each SCREEN
# file follow GUI targets (LOGIC, SCREEN, other classes) until base files; TEST,
# BANNED and ACCOUNT-TIED targets are not followed. The value closure follows
# value imports only.
function p(s) { print s > out }
function base(t) { return t !~ /^packages\/(ui|desktop|server|client|zcode-server-cli)\// }
function sortd(list, n, key,    i, j, v) {
    for (i = 2; i <= n; i++) {
        v = list[i]
        for (j = i - 1; j >= 1 && (key[list[j]] < key[v] || (key[list[j]] == key[v] && list[j] > v)); j--) list[j+1] = list[j]
        list[j+1] = v
    }
}
function nok(w) { return w == "SKELETON" || w == "LEDGER-MISSING-FILE" || w == "OUTSIDE-LEDGER" }
function frac(a, b) { return b ? a / b : 1 }
function acct(t) { return tolower(t) ~ /rewards|highspeed|offpeak|off-peak|marketing|cloud-content|cloudcontent|feedback|web-remote|webremote|conversationshare|conversation-share|codingplan|coding-plan|startplan|start-plan|quota|manual-claim-plan|billing|subscription/ }
FNR == 1 { nfile++ }
nfile == 1 {
    if (FNR > 1 && $18 == "SCREEN") { sl[$2] = $3; sa[$2] = $19; nsf[$19]++; nsl[$19] += $3 }
    next
}
nfile == 2 {
    f = $1; t = $2
    if (f == t) next
    i = ++ne[f]; to[f, i] = t; tv[f, i] = ($3 == "value"); cls[t] = $6
    if (base(t)) { where[t] = $4; tl[t] = $5; isbase[t] = 1 }
    next
}
nfile == 3 { if (FNR > 1 && $5 == "by-path") ban[$2] = 1; next }
# one walk from screen s; vonly: value edges only. Fills R (base files reached).
function walk(s, vonly, R,    q, n, h, f, i, t, seen) {
    n = 1; q[1] = s; seen[s] = 1
    for (h = 1; h <= n; h++) {
        f = q[h]
        for (i = 1; i <= ne[f]; i++) {
            if (vonly && !tv[f, i]) continue
            t = to[f, i]
            if (t in isbase) { R[t] = 1; continue }
            if (cls[t] == "TEST" || cls[t] == "BANNED" || cls[t] == "ACCOUNT-TIED") { cut[f, t] = cls[t]; continue }
            if (cls[t] == "-") continue
            if (!(t in seen)) { seen[t] = 1; q[++n] = t }
        }
    }
    for (t in seen) reached[sa[s], t] = 1
}
# add one set of base files of screen s: m is DA DV CA CV
function note(m, s, R,    a, t) {
    a = sa[s]
    for (t in R) {
        cnt_s[m, t]++
        if (!((m, a, t) in has)) {
            has[m, a, t] = 1; tot[m, a]++; wc[m, a, where[t]]++
            if (nok(where[t])) miss[m, a] += tl[t]
        }
        need[m, a, t]++
    }
}
# one per-area table of the needed modules that are not PORTED
function missing(m, a, label,    s, k2, n, kk, y, j, t, v) {
    n = 0
    for (kk in need) { split(kk, y, SUBSEP); if (y[1] == m && y[2] == a && where[y[3]] != "PORTED") { s[++n] = y[3]; k2[y[3]] = need[kk] } }
    sortd(s, n, k2)
    p("")
    if (!n) { p(label ": no needed base module is other than PORTED."); return }
    p(label ", needed and not PORTED (" n "): module, lines, where, screen files of the area; `(type)` = only type imports need it.")
    p("")
    v = (m == "DA") ? "DV" : "CV"
    for (j = 1; j <= n && j <= 20; j++) { t = s[j]; p(sprintf("- %s %d %s %d%s", t, tl[t], where[t], k2[t], ((v, a, t) in has) ? "" : " (type)")) }
    if (n > 20) p("- and " (n - 20) " more")
}
END {
    na = 0
    for (a in nsf) alist[++na] = a
    for (sc in sl) {
        split("", R); for (i = 1; i <= ne[sc]; i++) if (to[sc, i] in isbase) R[to[sc, i]] = 1; note("DA", sc, R)
        split("", R); for (i = 1; i <= ne[sc]; i++) if (tv[sc, i] && (to[sc, i] in isbase)) R[to[sc, i]] = 1; note("DV", sc, R)
        split("", R); walk(sc, 0, R); note("CA", sc, R)
        split("", R); walk(sc, 1, R); note("CV", sc, R)
    }
    for (kk in reached) { split(kk, y, SUBSEP); nreach[y[1]]++ }
    for (i = 1; i <= na; i++) { a = alist[i]; share[a] = frac(wc["CA", a, "PORTED"], tot["CA", a]) }
    sortd(alist, na, share)
    for (e in cut) { ncut++; cutc[cut[e]]++ }

    p("# What each area's screens need of the ported base (lane t25, run 2)")
    p("")
    p("Every number below is written by `lanes/t25/areas.awk`. Commands (L = lanes/t25,")
    p("ROOT = the original's root, R = the port's repository):")
    p("")
    p("    awk -v out=L/census_lib.h -f L/copy.awk lanes/t24/tools/census.c")
    p("    tcc -Wall -Werror -run L/needs.c ROOT R/ledger/port.tsv L/gui.tsv \\")
    p("        lanes/t24/census.tsv lanes/t24/tools/pkg.jq R L")
    p("    awk -F'\\t' -v out=L/AREA-NEEDS.md -v gap=L/base-gap.tsv -f L/areas.awk \\")
    p("        L/gui.tsv L/gui-edges.tsv lanes/t24/banned.tsv")
    p("")
    p("A BASE module is a file of the original outside packages ui, desktop, server,")
    p("client and zcode-server-cli. Areas and classes are those of run 1, ASSIGNED BY RULE.")
    p("DIRECT = imported by a SCREEN file itself. CLOSURE = reached from the area's SCREEN")
    p("files by following GUI files (all classes but TEST, BANNED, ACCOUNT-TIED) up to the")
    p("first base file; the value closure follows value imports only. Edges cut at a")
    p(sprintf("target not followed: %d (BANNED %d, ACCOUNT-TIED %d, TEST %d), over all walks, each edge once.", ncut, cutc["BANNED"], cutc["ACCOUNT-TIED"], cutc["TEST"]))
    p("OUTSIDE = in no ledger row. STAYS-JS = a ledger row of class JS, no Rust file.")
    p("`not ported` = SKELETON + LEDGER-MISSING-FILE + OUTSIDE.")
    p("")
    p("## (b) The order of the areas: PORTED share of the CLOSURE, type imports included")
    p("")
    p("| area | screen files | screen lines | closure: base | PORTED | share | SKELETON | OUTSIDE | STAYS-JS | not ported lines | direct: base | PORTED | share | OUTSIDE | not ported lines |")
    p("|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|")
    for (i = 1; i <= na; i++) {
        a = alist[i]
        p(sprintf("| %s | %d | %d | %d | %d | %.2f | %d | %d | %d | %d | %d | %d | %.2f | %d | %d |", a, nsf[a], nsl[a], tot["CA",a], wc["CA",a,"PORTED"], share[a], wc["CA",a,"SKELETON"], wc["CA",a,"OUTSIDE-LEDGER"], wc["CA",a,"STAYS-JS"], miss["CA",a], tot["DA",a], wc["DA",a,"PORTED"], frac(wc["DA",a,"PORTED"],tot["DA",a]), wc["DA",a,"OUTSIDE-LEDGER"], miss["DA",a]))
    }
    p("")
    p("Value imports only (the same order):")
    p("")
    p("| area | closure: base | PORTED | share | OUTSIDE | not ported lines | direct: base | PORTED | share | OUTSIDE | not ported lines | GUI files walked (screens included) |")
    p("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for (i = 1; i <= na; i++) {
        a = alist[i]
        p(sprintf("| %s | %d | %d | %.2f | %d | %d | %d | %d | %.2f | %d | %d | %d |", a, tot["CV",a], wc["CV",a,"PORTED"], frac(wc["CV",a,"PORTED"],tot["CV",a]), wc["CV",a,"OUTSIDE-LEDGER"], miss["CV",a], tot["DV",a], wc["DV",a,"PORTED"], frac(wc["DV",a,"PORTED"],tot["DV",a]), wc["DV",a,"OUTSIDE-LEDGER"], miss["DV",a], nreach[a]))
    }

    # the gap: base files in no ledger row
    for (kk in cnt_s) { split(kk, y, SUBSEP); if ((y[1] == "DA" || y[1] == "CA") && where[y[2]] == "OUTSIDE-LEDGER") gapset[y[2]] = 1 }
    ng = 0
    for (t in gapset) { g[++ng] = t; gk[t] = cnt_s["CA", t] + 0 }
    sortd(g, ng, gk)
    print "path\tlines\tscreen_files_direct\tscreen_files_closure\tareas_closure\tuse\tbanned_by_path\taccount_word_in_path" > gap
    for (i = 1; i <= ng; i++) {
        t = g[i]; n = 0; val = 0
        for (j = 1; j <= na; j++) { a = alist[j]; if (("CA", a, t) in has) n++; if (("CV", a, t) in has) val = 1 }
        areas[t] = n; use[t] = val ? "value" : "type-only"
        print t "\t" tl[t] "\t" (cnt_s["DA", t] + 0) "\t" gk[t] "\t" n "\t" use[t] "\t" ((t in ban) ? "banned" : "no") "\t" (acct(t) ? "yes" : "no") > gap
        if (acct(t)) { ac[++nac] = t }
        gl += tl[t]; if (t in ban) { nb++ } if (val) { nv++; vl += tl[t] } if (cnt_s["DA", t]) { nd++; dl += tl[t] }
    }
    p("")
    p("## (c) The gap: needed base files that stand in NO ledger row")
    p("")
    p(sprintf("All of them are in `lanes/t25/base-gap.tsv`: %d files, %d lines. Needed by a value import somewhere in the closure: %d files, %d lines. Imported directly by a screen: %d files, %d lines. Banned by path (lanes/t24/banned.tsv): %d.", ng, gl, nv, vl, nd, dl, nb))
    p("")
    p("The 30 that the most screen files need by closure:")
    p("")
    p("| module | lines | screen files, closure | screen files, direct | areas | use |")
    p("|---|---|---|---|---|---|")
    k = 0
    for (i = 1; i <= ng && k < 30; i++) { t = g[i]; if (t in ban) continue; k++; p(sprintf("| %s | %d | %d | %d | %d | %s |", t, tl[t], gk[t], cnt_s["DA", t], areas[t], use[t])) }
    p("")
    if (!nb) p("No needed file is banned by path.")
    else {
        p("Needed but BANNED by path (the owner's order: not to be ported):")
        p("")
        for (i = 1; i <= ng; i++) { t = g[i]; if (t in ban) p(sprintf("- %s, %d lines, %d screen files by closure", t, tl[t], gk[t])) }
    }
    p("")
    p("")
    p("Banned by path is the vendor-name rule only. Needed files whose path holds one of run 1's")
    p("account words (the owner banned all account code of the vendor; for the coordinator to decide):")
    p("")
    for (i = 1; i <= nac; i++) { t = ac[i]; p(sprintf("- %s, %d lines, %d screen files by closure, %s", t, tl[t], gk[t], use[t])) }
    if (!nac) p("- none")
    p("")
    p("## (a) Per area")
    for (i = 1; i <= na; i++) {
        a = alist[i]
        p(""); p("### " a)
        p("")
        p(sprintf("SCREEN files %d, lines %d. Base modules: direct %d (PORTED %d), closure %d (PORTED %d).", nsf[a], nsl[a], tot["DA",a], wc["DA",a,"PORTED"], tot["CA",a], wc["CA",a,"PORTED"]))
        p("")
        n = 0; split("", s)
        for (f in sl) if (sa[f] == a) s[++n] = f
        sortd(s, n, sl)
        p("Largest SCREEN files (lines):")
        p("")
        rest = 0
        for (j = 1; j <= n; j++) if (j <= 15) p("- " s[j] " " sl[s[j]]); else rest += sl[s[j]]
        if (n > 15) p("- the other " (n - 15) " files together " rest)
        missing("DA", a, "DIRECT")
        missing("CA", a, "CLOSURE")
    }
    p("")
    p("## (d) What these numbers are not")
    p("")
    p("- A screen file is counted whole, markup and class names included.")
    p("- An import says that a module is needed, not how much of it. The closure takes a")
    p("  GUI file's every import, also those a screen never reaches: it is an upper bound.")
    p("- A type-only import needs a type and no behaviour; the tables show both ways.")
    p("- PORTED means only that the module's Rust file has more than one line; some are")
    p("  partial by their own header. No Rust file was read for this.")
    p("- A service is reached through an interface (often a type-only import of")
    p("  @zcode/services); the implementation behind it is NOT in these edges.")
    p("- The base modules' own imports are not followed; the ledger's wave order holds them.")
    p("- External packages (react, icons, radix) are not counted.")
}
