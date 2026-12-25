# chains: walk the caller rows written by callers.c upward from given roots,
# breadth first, at most four links.  Every function is visited once per
# place, by its shortest chain; an END is a distinct place where a walk stops.
#
# usage: awk -v roots=ROOTS.tsv -v out=OUT.tsv -f chains.awk CALLERS.tsv...
# ROOTS: place <TAB> function <TAB> path of its file below the original's root
# OUT:   place, links, end, end_at (path:line), try_line, catch_line, chain
# end: CATCH (the use stands in a try or has .catch: to be read),
#      NFF (four links walked), NOCALLER (no accepted caller by name)
# A name that was walked but has no row at all in the inputs is printed as
# "unqueried NAME" so that it can be searched and the walk run again.
#
# Which caller rows belong to a function defined in file D (a rule):
#   D a repository or codec file: the same file, or a storage file that calls
#     the bare name or through a *Repository or introspection receiver;
#   D sqlite-session-store.ts: receivers sessionStore, store, or a call result;
#   D a dwf-journal file: receivers journal, introspection, or a call result;
#   D anything else: the same file (bare, this); and, only for a name of 14
#     characters or more, a call from any file with any receiver.
# Test kits (/testing/) are left out.

BEGIN { FS = "\t"; OFS = "\t" }

{ queried[$1] = 1 }

$6 != "def" && $6 != "word" && $4 != "-" && $2 !~ /\/testing\// {
    key = $1 SUBSEP $2 SUBSEP $3 SUBSEP $12 SUBSEP $6
    if (key in seen) next
    seen[key] = 1
    n = ++cnt[$1]
    cf[$1, n] = $2; cl[$1, n] = $3; ch[$1, n] = $4; ck[$1, n] = $6
    ct[$1, n] = $7; cc[$1, n] = $8; cd[$1, n] = $9; cr[$1, n] = $12
    cw[$1, n] = $13
}

function accepts(name, d, f, r, kind) {
    if (kind == "ref" && r != "-") return 0
    if (d ~ /adapters\/src\/storage\/session-store\/(repositories\/|codecs\.ts|json\.ts)/ &&
        d !~ /\/dwf-journal\.ts$/) {
        if (f == d) return r == "-" || r == "this" || r == "()"
        # the two codec files declare functions of the same names
        if (d ~ /dwf-journal-codecs\.ts$/ && f !~ /\/dwf-journal/) return 0
        if (d ~ /script-workflow-codecs\.ts$/ && f !~ /\/script-workflow/) return 0
        if (f !~ /adapters\/src\/storage\//) return 0
        return r == "-" || r ~ /Repository$/ || r == "introspection"
    }
    if (d ~ /sqlite-session-store\.ts$/)
        return r == "sessionStore" || r == "store" || r == "()" || (f == d && r == "this")
    if (d ~ /\/dwf-journal[a-z-]*\.ts$/)
        return r == "journal" || r == "introspection" || r == "()" || (f == d && r == "this")
    # the file stores of places 9 and 10
    if (d ~ /adapters\/src\/workflow\/index\.ts$/)
        return (f == d && (r == "-" || r == "this")) || r == "store" ||
               r == "workflowStore" || r == "workflowDefinitionStore"
    if (d ~ /adapters\/src\/mailbox\/index\.ts$/)
        return (f == d && (r == "-" || r == "this")) || r == "mailbox"
    # expert runtime: its parts call each other through ctx
    if (d ~ /core\/src\/workflow\/expert\//)
        return f ~ /core\/src\/workflow\/expert\// &&
               (r == "-" || r == "this" || r == "ctx")
    if (length(name) >= 14) return 1
    return f == d && (r == "-" || r == "this" || r == "()")
}

function emit(place, depth, end, at, t, c, path,    key) {
    key = place SUBSEP end SUBSEP at
    if (key in done) return
    done[key] = 1
    print place, depth, end, at, t, c, path > out
    total[place, end]++
}

function short(f) {
    sub(/^apps\/zcode-cli\/packages\//, "ap/", f)
    sub(/adapters\/src\/storage\/session-store\//, "SS/", f)
    return f
}

function walk(place, root, rootfile,    head, tail, qn, qf, qd, qp, vis,
              name, d, depth, path, i, f, h, found, np) {
    head = 1; tail = 1
    qn[1] = root; qf[1] = rootfile; qd[1] = 0; qp[1] = root
    vis[root, rootfile] = 1
    while (head <= tail) {
        name = qn[head]; d = qf[head]; depth = qd[head]; path = qp[head]; head++
        if (!(name in cnt) && !(name in queried)) missing[name] = 1
        found = 0
        for (i = 1; i <= cnt[name]; i++) {
            f = cf[name, i]; h = ch[name, i]
            if (!accepts(name, d, f, cr[name, i], ck[name, i])) continue
            if (h == name && f == d) continue
            found = 1
            np = path " <- " h "@" short(f) " :" cl[name, i]
            if (ct[name, i] > 0 || cd[name, i] > 0)
                emit(place, depth + 1, "CATCH", f ":" cl[name, i], ct[name, i],
                     ct[name, i] > 0 ? cc[name, i] : cd[name, i],
                     (ct[name, i] > 0 ? cw[name, i] : "dotcatch") " | " np)
            else if (depth + 1 == 4)
                emit(place, 4, "NFF", f ":" cl[name, i], 0, 0, np)
            else if (!((h SUBSEP f) in vis)) {
                vis[h, f] = 1
                tail++
                qn[tail] = h; qf[tail] = f; qd[tail] = depth + 1; qp[tail] = np
            }
        }
        if (!found)
            emit(place, depth, "NOCALLER", d ":" name, 0, 0, path)
    }
}

END {
    while ((getline line < roots) > 0) {
        split(line, a, "\t")
        walk(a[1], a[2], a[3])
    }
    for (m in missing) print "unqueried " m
    for (k in total) { split(k, a, SUBSEP); print "place " a[1] " " a[2] " " total[k] }
}
