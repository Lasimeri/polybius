# Writes SERVICES-PLAN.md from the tables of order.c.
#   awk -F'\t' -v out=L/SERVICES-PLAN.md -f L/plan.awk L/service-order.tsv \
#       L/service-edges.tsv L/service-external.tsv L/proposed-rows-services.tsv
function p(s) { print s > out }
FNR == 1 { file++; next }
file == 1 {
    lay = $1 + 0; if (lay > maxl) maxl = lay
    name = $4; kind = $5; net = $7 - $9
    L_n[lay]++; L_f[lay] += $6; L_l[lay] += $7
    item = name " (" $6 " f, " $7 " l, " kind ", screens " $16 ($16 ? " in " areas($17) " areas" : "") (($3 > 1) ? ", CIRCLE " $2 : "") ")"
    L_i[lay] = L_i[lay] "\n- " item
    if ($3 > 1) { C[$2] = C[$2] " " name; Cl[$2] += $7; Cf[$2] += $6; ing[name] = 1 }
    nodes++; files += $6; lines += $7
    K_n[kind]++; K_l[kind] += $7; K_b[kind] += $9
    g = $14 ? $13 / $14 : 0
    if (g >= 0.15) g15++; if (g >= 0.10) g10++; if (g >= 0.05) g05++
    if ($18 != "-") {
        used++; used_l += $7
        if (kind == "FEATURE") { s1n++; s1 += net; if ($16 > 0) { s2n++; s2 += net } }
        else { o_n[kind]++; o_l[kind] += net }
    }
    next
}
file == 2 { if (($1 in ing) && ($2 in ing)) E = E "\n- " $1 " -> " $2 ": " $3 " files (" $4 " with a value import)"; next }
file == 3 {
    if ($2 == "NPM") { N_n[$3]++; N_f[$3] += $4; N_who[$3] = N_who[$3] " " $1 }
    else if ($2 == "BUILTIN") B_f[$3] += $4
    else if ($2 == "NO-ROW") { R_n[$3]++; R_f[$3] += $4 }
    else if ($2 == "UNRESOLVED") U[$3] = U[$3] " " $1
    else { if (!(($2 SUBSEP $3) in seen)) { seen[$2, $3] = 1; S_n[$2]++ } }
    next
}
file == 4 { rows++; rlines += $5; R_k[$15]++; R_kl[$15] += $5; if ($16 > 0) { vt++; vtl += $5 } }
function areas(s,   a) { return split(s, a, ",") }
END {
    p("# The services the screens wait on: order, kinds, sums (lane t25, run 3)")
    p("")
    p("Every number is written by `lanes/t25/plan.awk` from the tables of `lanes/t25/order.c`")
    p("(L = lanes/t25, ROOT = the original's root, R = the port's repository):")
    p("")
    p("    tcc -Wall -Werror -run L/order.c ROOT lanes/t24/tools/pkg.jq R/ledger/port.tsv R \\")
    p("        L/service-use.tsv L/service-need.tsv L")
    p("    awk -F'\\t' -v out=L/SERVICES-PLAN.md -f L/plan.awk L/service-order.tsv \\")
    p("        L/service-edges.tsv L/service-external.tsv L/proposed-rows-services.tsv")
    p("")
    p("SCOPE: the non-test files of packages/services/src: " files " files, " lines " lines, in " nodes " nodes.")
    p("A node is a directory; each file standing directly in src is its own node `(root)/NAME`.")
    p("Type imports and re-exports count as imports.")
    p("")
    p("## Sums")
    p("")
    p("- Nodes that some screen reaches (closure areas of service-need.tsv): " used " with " used_l " lines.")
    p("- SUM 1: FEATURE nodes some screen reaches, banned files taken out: " s1n " nodes, **" s1 " lines**.")
    p("- The same, counting only nodes a screen file names directly: " s2n " nodes, " s2 " lines.")
    for (k in o_n) p("- Reached but not FEATURE: " k " " o_n[k] " nodes, " o_l[k] " lines net of banned.")
    p("- SUM 2 (only the files that the used members reach): NOT GIVEN. The tool works file by")
    p("  file; it cannot tell which imports of an implementation file serve which member.")
    p("  Deliverable 1 also gives only a lower bound of the used members (WHOLE hand-ons).")
    p("")
    p("## Kinds (ASSIGNED BY RULE)")
    p("")
    p("Rule, first that holds: BANNED = more than half of the lines in files banned by path;")
    p("ACCOUNT = node name, or files holding half of the lines, match the account words ACC_RE")
    p("of order.c (matched on the PATH; vendor words in text are counted, not used by the rule);")
    p("GLUE = at least 0.15 of the code lines import packages/rpc or name a channel or proxy")
    p("call (GLUE_RE); else FEATURE.")
    p("")
    p("| kind | nodes | lines | of them banned |")
    p("|---|---|---|---|")
    for (k in K_n) p("| " k " | " K_n[k] " | " K_l[k] " | " K_b[k] " |")
    p("")
    p("Nodes with a glue share of at least 0.15: " g15 + 0 "; 0.10: " g10 + 0 "; 0.05: " g05 + 0 ". The service directories")
    p("are not a pass-through layer: the process boundary is made in other packages.")
    p("")
    p("CHECK: 8 nodes, one Read each of the first 100 lines of the largest file (chosen: every")
    p("node of a kind other than FEATURE that is the largest of its kind, and 5 large FEATURE ones).")
    p("Wrong: 0 of 8. Mixed: 2 of 8.")
    p("- right: window-project-directory GLUE (contracts and descriptors only), usage-stats BANNED")
    p("  (BigModel quota provider), oauth ACCOUNT, zcode-agent, bots, session FEATURE.")
    p("- mixed: model-provider FEATURE (logic, but vendor constants all through the file read);")
    p("  conversation-share FEATURE (logic, but it works against a hosted share service).")
    p("")
    p("## The groups that import each other in a circle")
    p("")
    for (g in C) p("- " g ":" C[g] " (" Cf[g] " files, " Cl[g] " lines)")
    p("")
    p("The imports inside:" E)
    p("")
    p("## The order: layers")
    p("")
    p("Layer 0 needs no other node; a node of layer n needs only lower layers (a circle counts")
    p("as one node). `screens` = SCREEN files that name a service of the node (direct), and in")
    p("how many areas. The column value_layer of service-order.tsv gives the same order with")
    p("type-only imports left out.")
    p("")
    p("| layer | nodes | files | lines |")
    p("|---|---|---|---|")
    for (i = 0; i <= maxl; i++) p("| " i " | " L_n[i] " | " L_f[i] " | " L_l[i] " |")
    for (i = 0; i <= maxl; i++) { p(""); p("### Layer " i L_i[i]) }
    p("")
    p("## What the services need from outside")
    p("")
    p("Ledger files imported: PORTED " S_n["PORTED"] + 0 ", SKELETON " S_n["SKELETON"] + 0 ", STAYS-JS " S_n["STAYS-JS"] + 0 " (by the content of the")
    p("Rust file; the ledger's status column reads todo on every row). Names per node: service-order.tsv.")
    p("")
    p("Packages whose imported files stand in NO ledger row:")
    for (k in R_n) p("- " k ": imported by " R_n[k] " nodes, " R_f[k] " importing files (file counts added over imported packages)")
    p("")
    p("npm packages (each is work to replace by hand, or a lack):")
    for (k in N_n) p("- " k ": " N_f[k] " files; nodes:" N_who[k])
    p("")
    p("Unresolved workspace specifiers:")
    for (k in U) { p("- " k ": nodes" U[k]); uu++ }
    if (!uu) p("- none")
    p("")
    s = "node builtins (importing files):"
    for (k in B_f) s = s " " k " " B_f[k] ";"
    p(s)
    p("")
    p("## Proposed rows (deliverable 3): proposed-rows-services.tsv")
    p("")
    p(rows " rows, " rlines " lines. Every non-test file of packages/services/src that is in no")
    p("ledger row and is not banned by path. A file of a BANNED or ACCOUNT node keeps its row")
    p("with the kind beside it: the coordinator rules on it. " vt " rows (" vtl " lines) have vendor")
    p("words in their text (column vendor_text_lines).")
    p("")
    p("| svc_kind | rows | lines |")
    p("|---|---|---|")
    for (k in R_k) p("| " k " | " R_k[k] " | " R_kl[k] " |")
    p("")
    p("Checks printed by order.c: rust_path collisions, paths the ledger already holds, and")
    p("whether the path convention reproduces the ledger rows of packages/services.")
    p("")
    p("## For the coordinator's ruling")
    p("")
    p("Three lists of rows of proposed-rows-services.tsv (they can overlap: vendor words are")
    p("counted by text, the kinds by the node):")
    p("")
    p("| list | rows | lines | how to select |")
    p("|---|---|---|---|")
    p("| vendor words in the text | " vt + 0 " | " vtl + 0 " | vendor_text_lines > 0 |")
    p("| files of ACCOUNT nodes | " R_k["ACCOUNT"] + 0 " | " R_kl["ACCOUNT"] + 0 " | svc_kind = ACCOUNT |")
    p("| files of BANNED nodes not banned by path | " R_k["BANNED"] + 0 " | " R_kl["BANNED"] + 0 " | svc_kind = BANNED |")
    p("")
    p("npm packages to replace, with the number of files that import each:")
    p("")
    p("| package | importing files |")
    p("|---|---|")
    for (k in N_f) p("| " k (k ~ /larksuite/ ? " (banned vendor)" : "") (k == "vitest" ? " (test library, in one non-test file)" : "") " | " N_f[k] " |")
}
