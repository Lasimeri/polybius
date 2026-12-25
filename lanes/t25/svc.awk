# Appends the services section to AREA-NEEDS.md (run it AFTER areas.awk, which
# writes the file anew) and writes service-need.tsv.
#   awk -F'\t' -v out=L/AREA-NEEDS.md -v need=L/service-need.tsv -f L/svc.awk \
#       L/gui.tsv L/gui-edges.tsv L/service-use.tsv L/service-names.tsv \
#       L/service-dirs.tsv lanes/t24/gaps.tsv
function p(s) { print s >> out }
function sortd(list, n, key,    i, j, v) {
    for (i = 2; i <= n; i++) {
        v = list[i]
        for (j = i - 1; j >= 1 && (key[list[j]] < key[v] || (key[list[j]] == key[v] && list[j] > v)); j--) list[j+1] = list[j]
        list[j+1] = v
    }
}
function base(t) { return t !~ /^packages\/(ui|desktop|server|client|zcode-server-cli)\// }
FNR == 1 { nfile++ }
nfile == 1 { if (FNR > 1 && $18 == "SCREEN") { sa[$2] = $19; nsf[$19]++ } next }
nfile == 2 { if ($1 != $2 && !base($2) && $6 != "-" && $6 != "TEST" && $6 != "BANNED" && $6 != "ACCOUNT-TIED") to[$1, ++ne[$1]] = $2; next }
nfile == 3 { if (FNR > 1) { use[$3] = use[$3] SUBSEP $4; gf[$4]++; if ($3 ~ /^packages\/ui\//) uf[$4]++; if ($3 in sa) direct[$4]++ } next }
nfile == 4 { if (FNR > 1) { s[++ns] = $1; dir[$1] = $3 } next }
nfile == 5 { if (FNR > 1) { nf[$1] = $2; nl[$1] = $3; lf[$1] = $4; ll[$1] = $5; bf[$1] = $6; bl[$1] = $7; d[++nd] = $1 } next }
nfile == 6 { if (FNR > 1 && $5 == "barrel-only" && index($13, "packages/services/src/node.ts")) { bar[$2] = $3 } next }
END {
    for (sc in sa) {
        a = sa[sc]
        split("", seen); n = 1; q[1] = sc; seen[sc] = 1
        for (h = 1; h <= n; h++) {
            f = q[h]
            k = split(use[f], ar, SUBSEP)
            for (i = 2; i <= k; i++) { asv[a, ar[i]] = 1; sar[ar[i], a] = 1; used[ar[i]] = 1 }
            for (i = 1; i <= ne[f]; i++) if (!(to[f, i] in seen)) { seen[to[f, i]] = 1; q[++n] = to[f, i] }
        }
    }
    na = 0
    for (a in nsf) al[++na] = a
    for (i = 1; i <= na; i++) {
        a = al[i]; split("", dd)
        for (j = 1; j <= ns; j++) if ((a, s[j]) in asv) { cnt[a]++; dd[dir[s[j]]] = 1 }
        for (x in dd) { adirs[a]++; alines[a] += nl[x]; agap[a] += nl[x] - ll[x]; adl[a, x] = 1 }
    }
    sortd(al, na, agap)
    for (j = 1; j <= ns; j++) if (s[j] in used) udir[dir[s[j]]] = 1
    for (j = 1; j <= ns; j++) if (!(dir[s[j]] in udir)) xdir[dir[s[j]]] = 1

    p("")
    p("## (e) The services the screens use, and the size of their implementations")
    p("")
    p("Commands (after areas.awk):")
    p("")
    p("    tcc -Wall -Werror -run L/svc.c ROOT lanes/t24/tools/pkg.jq L/gui.tsv \\")
    p("        lanes/t24/census.tsv R/ledger/port.tsv L")
    p("    awk -F'\\t' -v out=L/AREA-NEEDS.md -v need=L/service-need.tsv -f L/svc.awk L/gui.tsv \\")
    p("        L/gui-edges.tsv L/service-use.tsv L/service-names.tsv L/service-dirs.tsv lanes/t24/gaps.tsv")
    p("")
    p("HOW A GUI FILE ASKS FOR A SERVICE (read in services/src/accessor.ts and ui hooks):")
    p("an object of type IServiceAccessor, got by useServices() (a React context) or by a")
    p("workspace variant (useWorkspaceServices, ...) or handed in; the service is the FIELD")
    p("name (services.gitService), and each field is typed by a contract I...Service. A use")
    p("is: the field name, the contract type, a use<Field> hook, or an imported")
    p("I...Service of packages/services, in code (not in comments or strings).")
    p("A service's size is that of its whole directory under packages/services/src (non-test,")
    p("lanes/t24/census.tsv), found from the file that declares the contract. This is an")
    p("approximation: an implementation may import other directories, and one directory may")
    p("hold several services. `no row` = lines that no ledger row holds.")
    p("")
    p("### Per area (closure over the GUI's own files from the area's screens)")
    p("")
    p("| area | services | directories | lines | lines in no ledger row |")
    p("|---|---|---|---|---|")
    for (i = 1; i <= na; i++) { a = al[i]; p(sprintf("| %s | %d | %d | %d | %d |", a, cnt[a], adirs[a], alines[a], agap[a])) }
    p("")
    for (i = 1; i <= na; i++) {
        a = al[i]; if (!cnt[a]) continue
        n = 0; split("", t); split("", key)
        for (x = 1; x <= nd; x++) if ((a, d[x]) in adl) { t[++n] = d[x]; key[d[x]] = nl[d[x]] - ll[d[x]] }
        sortd(t, n, key)
        line = ""
        for (j = 1; j <= n; j++) line = line (j > 1 ? ", " : "") t[j] " " key[t[j]]
        p("- " a " (directory, lines in no row): " line)
    }
    p("")
    p("### All services, by the number of GUI files that use them")
    p("")
    p("GUI files = SCREEN, LOGIC, ACCOUNT-TIED files of all five GUI packages; the hosts")
    p("that BUILD the accessor (client, desktop, server) are among them, so `in ui` is the")
    p("better measure of consumers.")
    p("")
    p("| service | directory | files | lines | no row | banned | GUI files | in ui | screens that name it | areas (closure) |")
    p("|---|---|---|---|---|---|---|---|---|---|")
    for (j = 1; j <= ns; j++) { o[j] = s[j]; ok[s[j]] = gf[s[j]] + 0 }
    sortd(o, ns, ok)
    print "service\tdirectory\tfiles\tlines\tin_ledger_files\tbanned_files\tgui_files\tui_files\tscreen_files_direct\tareas" > need
    for (j = 1; j <= ns; j++) {
        v = o[j]; x = dir[v]; n = 0; list = ""
        for (i = 1; i <= na; i++) if ((v, al[i]) in sar) { n++; list = list (n > 1 ? "," : "") al[i] }
        print v "\t" x "\t" nf[x] "\t" nl[x] "\t" lf[x] "\t" bf[x] "\t" (gf[v]+0) "\t" (uf[v]+0) "\t" (direct[v]+0) "\t" (n ? list : "-") > need
        p(sprintf("| %s | %s | %d | %d | %d | %d | %d | %d | %d | %d |", v, x, nf[x], nl[x], nl[x] - ll[x], bf[x], gf[v], uf[v], direct[v], n))
    }
    for (x = 1; x <= nd; x++) {
        v = d[x]
        k = (v in udir) ? 1 : (v in xdir) ? 2 : 3
        C[k]++; F[k] += nf[v]; L[k] += nl[v]; G[k] += nl[v] - ll[v]; B[k] += bf[v]; BL[k] += bl[v]
    }
    for (f in bar) {
        r = f; sub(/^packages\/services\/src\//, "", r)
        if (r == f) { other++; continue }
        sd = r; if (!sub(/\/.*/, "", sd)) sd = "(root)"
        k = (sd in udir) ? 1 : (sd in xdir) ? 2 : 3
        T[k]++; TL[k] += bar[f]
    }
    for (f in bar) total++
    p("")
    p("### The three sums")
    p("")
    p("| directories of packages/services/src | directories | files | lines | lines in no row | banned files (lines) |")
    p("|---|---|---|---|---|---|")
    p(sprintf("| holding a service that some screen uses (closure) | %d | %d | %d | %d | %d (%d) |", C[1], F[1], L[1], G[1], B[1], BL[1]))
    p(sprintf("| holding only services that NO screen uses | %d | %d | %d | %d | %d (%d) |", C[2], F[2], L[2], G[2], B[2], BL[2]))
    p(sprintf("| holding no service contract (helpers, wiring) | %d | %d | %d | %d | %d (%d) |", C[3], F[3], L[3], G[3], B[3], BL[3]))
    p("")
    p(sprintf("The files t24 found through a barrel only, behind services/src/node.ts (rows of gaps.tsv, class barrel-only, chain holds node.ts): %d. Of them in directories of a screen-used service: %d files, %d lines; of unused services: %d, %d; in directories without a contract: %d, %d; outside packages/services: %d.", total, T[1], TL[1], T[2], TL[2], T[3], TL[3], other))
    nu = 0
    for (j = 1; j <= ns; j++) if (!(s[j] in used)) { nu++; ul = ul (nu > 1 ? ", " : "") s[j] }
    p("")
    p("Services that no screen uses (" nu "): " (nu ? ul : "none") ".")
}
