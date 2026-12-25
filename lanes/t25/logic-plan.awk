# Writes LOGIC-PLAN.md, proposed-rows-logic.tsv and logic-norow.tsv.
#   awk -F'\t' -v md=L/LOGIC-PLAN.md -v rows=L/proposed-rows-logic.tsv -v apart=L/logic-norow.tsv
#       -f L/logic-plan.awk ledger/port.tsv L/logic-files.tsv L/logic-graph-nodes.tsv
#       L/logic-graph-outside.tsv L/gui.tsv
function p(s) { print s > md }
function short(x) { sub(/^packages\//, "", x); return x }
function crate(pk) { return pk == "packages/zcode-server-cli" ? "?server-cli" : "?" short(pk) }
# stable insertion sort of list[1..n] by key[] (numeric, descending), ties by name
function bydesc(list, n, key,    i, j, v) {
    for (i = 2; i <= n; i++) {
        v = list[i]
        for (j = i - 1; j >= 1 && (key[list[j]] < key[v] || (key[list[j]] == key[v] && list[j] > v)); j--) list[j+1] = list[j]
        list[j+1] = v
    }
}
FNR == 1 { file++; next }
file == 1 { ledpath[$12] = 1; if ($6 + 0 > maxscc) maxscc = $6 + 0; if ($8 + 0 > maxlayer) maxlayer = $8 + 0; nledger++; next }
file == 2 {
    nf++; path[nf] = $2; pk[$2] = $1; ln[$2] = $3; area[$2] = $4; kind[$2] = $(NF - 1); page[$2] = $(NF - 3); next
}
file == 3 { comp[$1] = $4; csize[$1] = $5; layer[$1] = $6; if ($6 + 0 > maxfl) maxfl = $6 + 0; if ($3 != kind[$1]) mismatch++; next }
file == 4 {
    if (($2 == "npm" || $2 == "builtin") && (kind[$1] == "PURE" || kind[$1] == "STATE-HOOK")) {
        k = $2 SUBSEP $4
        if (!(k in seen)) { seen[k] = 1; names[++nn] = k }
        use[k]++; if ($3 == "value") vuse[k]++; if (kind[$1] == "PURE") puse[k]++
    }
    next
}
file == 5 { if (($2 in kind) && $21 ~ /mark:branches/) { marked[$2] = 1 } next }
END {
    split("PURE STATE-HOOK TRANSPORT UNCLEAR BROWSER-BOUND", K, " ")
    split("packages/ui packages/desktop packages/server packages/client packages/zcode-server-cli", P, " ")
    for (i = 1; i <= nf; i++) {
        f = path[i]; a = pk[f] SUBSEP kind[f]
        c[a]++; cl[a] += ln[f]; kc[kind[f]]++; kl[kind[f]] += ln[f]; pc[pk[f]]++; pl[pk[f]] += ln[f]; total += ln[f]
        l = layer[f] + 0; lc[l]++; ll[l] += ln[f]
        if (kind[f] == "PURE") { uc[l]++; ul[l] += ln[f] }
        if (kind[f] == "PURE" || kind[f] == "STATE-HOOK" || kind[f] == "TRANSPORT") { rc[l]++; rl[l] += ln[f]; take[++nt] = f }
        else { napart++; apartl += ln[f] }
        if (f in marked) { mk[kind[f]]++; mkl[kind[f]] += ln[f] }
    }
    # order of the proposed rows: file layer, then path; take[] is already in path order
    n = 0
    for (l = 0; l <= maxfl; l++) for (i = 1; i <= nt; i++) if (layer[take[i]] + 0 == l) ord[++n] = take[i]
    print "id\tclass\tflags\tcrate\tlines\tscc\tscc_size\tlayer\twave\tlane\tstatus\tts_path\trust_path\tkind\tarea\tbrowser_uses" > rows
    for (i = 1; i <= n; i++) {
        f = ord[i]
        if (!(comp[f] in num)) num[comp[f]] = ++next_scc + maxscc
        have[comp[f]]++; full[comp[f]] = csize[f]
        line = "\tPORT\t\t" crate(pk[f]) "\t" ln[f] "\t" num[comp[f]] "\t" csize[f] "\t" (layer[f] + maxlayer + 1) "\t\t\ttodo\t" f "\t?"
        print line "\t" kind[f] "\t" area[f] "\t" page[f] > rows
        nrow++; nrowl += ln[f]
        if (split(line, x, "\t") != 13) badfields++
        if (f in ledpath) held++
        if (substr(line, 1, 1) != "\t") idfilled++
    }
    for (g in have) if (have[g] != full[g]) broken++
    print "kind\tlines\tpage_uses\tarea\tpath" > apart
    for (j = 4; j <= 5; j++) for (i = 1; i <= nf; i++) { f = path[i]; if (kind[f] == K[j]) print kind[f] "\t" ln[f] "\t" page[f] "\t" area[f] "\t" f > apart }

    p("# The logic of the graphical interface, file by file (lane t25, run 5)")
    p("")
    p("Every number below is written by lanes/t25/logic-plan.awk from logic-files.tsv (logic.c),")
    p("logic-graph-nodes.tsv and logic-graph-outside.tsv (logic-graph.c), gui.tsv and the ledger.")
    p("The command lines are at the head of each tool. Every KIND is ASSIGNED BY RULE.")
    p("")
    p("## The rule and its check")
    p("")
    p("First match, on tokens of code (comments and strings out). page = uses of document, window,")
    p("navigator, localStorage, sessionStorage, indexedDB, observers, requestAnimationFrame, DOM")
    p("event listeners; talk = fetch, WebSocket, EventSource, ipcRenderer, the preload bridge, value")
    p("imports of @zcode/rpc or @zcode/client.")
    p("")
    p("1. BROWSER-BOUND: page >= 10, or page >= 2 and 100*page >= 3*lines.")
    p("2. TRANSPORT: talk >= 5, or talk >= 1 and 100*talk >= 2*lines.")
    p("3. STATE-HOOK: a call of a React hook, or a use<Name> definition in a file that calls use<Name>.")
    p("4. PURE: page 0, talk 0, no value import of react or electron.")
    p("5. UNCLEAR: the rest.")
    p("")
    p("Checked by one Read of the first 100 lines, every (N/8)th file by path (logic-judged.tsv,")
    p("the lane's judgment): wrong PURE 0 of 8, STATE-HOOK 1 of 8, BROWSER-BOUND 2 of 8, TRANSPORT")
    p("0 of 4 (all); of 8 UNCLEAR files a reader can decide 5. Not repaired. Known misses: DOM element")
    p("APIs are not counted (column element_apis of logic-files.tsv says where they are); a document")
    p("handed in as a parameter; window uses that are only end-to-end test hooks.")
    p("")
    p("## (a) Files and lines by package and kind")
    p("")
    h = "| package |"; s = "|---|"
    for (j = 1; j <= 5; j++) { h = h " " K[j] " |"; s = s "---|" }
    p(h " all |"); p(s "---|")
    for (i = 1; i <= 5; i++) {
        r = "| " short(P[i]) " |"
        for (j = 1; j <= 5; j++) { a = P[i] SUBSEP K[j]; r = r " " (c[a] + 0) " / " (cl[a] + 0) " |" }
        p(r " " pc[P[i]] " / " pl[P[i]] " |")
    }
    r = "| all |"; for (j = 1; j <= 5; j++) r = r " " kc[K[j]] " / " kl[K[j]] " |"
    p(r " " nf " / " total " |")
    p("")
    p("(each cell is files / lines)")
    p("")
    p("## (b) File layers")
    p("")
    p("Layer 0 imports no other LOGIC file. Ledger layer of a proposed row = file layer + " (maxlayer + 1) ".")
    p("The layers count edges between LOGIC files only; what a file needs from screens, services and")
    p("files in no row is not in them (logic-graph-outside.tsv).")
    p("")
    p("| layer | files | lines | of them PURE files | PURE lines | files with a proposed row | their lines |")
    p("|---|---|---|---|---|---|---|")
    for (l = 0; l <= maxfl; l++) p("| " l " | " lc[l] + 0 " | " ll[l] + 0 " | " uc[l] + 0 " | " ul[l] + 0 " | " rc[l] + 0 " | " rl[l] + 0 " |")
    p("")
    p("## (c) The npm packages of the PURE and STATE-HOOK files")
    p("")
    p("Files that name the package in an import; `value` = not only as types. Node builtins after.")
    for (w = 1; w <= 2; w++) {
        want = w == 1 ? "npm" : "builtin"
        m = 0; split("", lst)
        for (i = 1; i <= nn; i++) { split(names[i], y, SUBSEP); if (y[1] == want) lst[++m] = names[i] }
        bydesc(lst, m, use)
        p("")
        p("| " want " | files | value | of them PURE |")
        p("|---|---|---|---|")
        for (i = 1; i <= m; i++) { split(lst[i], y, SUBSEP); p("| " y[2] " | " use[lst[i]] " | " vuse[lst[i]] + 0 " | " puse[lst[i]] + 0 " |") }
        if (w == 1) nnpm = m
    }
    p("")
    p("## (d) Proposed rows: proposed-rows-logic.tsv")
    p("")
    p("Rows " nrow " (" nrowl " lines): PURE, STATE-HOOK, TRANSPORT. The 13 ledger columns, then kind, area,")
    p("browser_uses. id, flags, wave, lane are empty; rust_path is `?`. THE CRATE IS A QUESTION for the")
    p("coordinator, proposed by package: ?ui, ?desktop, ?server, ?client, ?server-cli. Components are")
    p("numbered from " (maxscc + 1) " on, layers from " (maxlayer + 1) " on (the ledger's highest: component " maxscc ", layer " maxlayer ").")
    p("")
    p("Self-checks: id columns filled " idfilled + 0 "; ts_path already in the ledger " held + 0 "; rows without 13")
    p("fields before the added ones " badfields + 0 "; components with a member that has no row " broken + 0 "; kinds that")
    p("differ between logic-files.tsv and the graph " mismatch + 0 ".")
    p("")
    p("## Files with no row, listed apart (logic-norow.tsv)")
    p("")
    p("BROWSER-BOUND " kc["BROWSER-BOUND"] " files, " kl["BROWSER-BOUND"] " lines. UNCLEAR " kc["UNCLEAR"] " files, " kl["UNCLEAR"] " lines. Together " napart " files, " apartl " lines.")
    p("UNCLEAR is not \"do not port\": it waits for a ruling.")
    p("")
    p("## For the coordinator's ruling")
    p("")
    p("1. The crate of each package (the column holds a question).")
    p("2. UNCLEAR files: row, or not (of the 8 read, 2 are transport, 2 browser-bound, 1 pure).")
    p("3. Vendor or account branches: files of gui.tsv marked mark:branches, by kind (files / lines):")
    r = "  "
    for (j = 1; j <= 5; j++) r = r " " K[j] " " mk[K[j]] + 0 " / " mkl[K[j]] + 0 ";"
    p(r)
    p("   A row ports the file and leaves these branches out. Account code whose path holds no vendor")
    p("   or account word is inside LOGIC unmarked (GUI-CATALOGUE.md section 10), e.g. the OAuth token")
    p("   refresh hook packages/ui/src/hooks/useTokenRefresh.ts.")
    p("4. TRANSPORT of a REMOTE server (packages/desktop/src/host/serverRemoteConnection.ts) stays a")
    p("   network client in one process.")
    p("5. SCREEN files that the logic imports most are providers and hooks in .tsx files")
    p("   (logic-graph-screens.tsv: useServices, toast, TabStoreProvider, usePlatform).")
    p("6. Targets in no ledger row are mostly packages/rpc and packages/zcode-cua files")
    p("   (logic-graph-outside.tsv, where = no-row).")
    printf "rows %d lines %d; apart %d lines %d; npm packages %d; idfilled %d held %d badfields %d broken %d mismatch %d\n", nrow, nrowl, napart, apartl, nnpm, idfilled, held, badfields, broken, mismatch
}
