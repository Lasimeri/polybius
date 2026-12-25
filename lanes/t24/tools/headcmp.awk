# awk -f headcmp.awk OLD_DIR=... NEW_DIR=... is not used: names come as arguments.
# awk -v old=DIR -v new=DIR -f headcmp.awk NEW_SHEET_PATHS...
# Head: up to the first "## packages/" line. Says which sheets changed, and in which lines.
BEGIN {
    for (i = 1; i < ARGC; i++) {
        n = split(ARGV[i], p, "/"); name = p[n]
        of = old "/" name; nf = new "/" name
        oh = ob = ""; inb = 0; had = 0
        delete O
        while ((getline l < of) > 0) { had = 1; if (l ~ /^## packages\//) inb = 1; if (inb) ob = ob l "\n"; else { oh = oh l "\n"; O[l]++ } }
        close(of)
        if (!had) { added++; continue }
        nh = nb = ""; inb = 0
        while ((getline l < nf) > 0) {
            if (l ~ /^## packages\//) inb = 1
            if (inb) nb = nb l "\n"
            else {
                nh = nh l "\n"
                if (!(l in O)) {
                    kind = l ~ /^# / ? "title line" : l ~ /^[0-9]+\. / ? "port order line" : l ~ /^## / ? "port order heading" : l ~ /^- Files in/ ? "files/lines bullet" : l ~ /^- MISSING/ ? "MISSING bullet" : l ~ /^- Lines of/ ? "free-lines bullet" : "other: " substr(l, 1, 60)
                    K[kind]++
                }
            }
        }
        close(nf)
        olds++
        if (oh != nh) hc++
        if (ob != nb) { bc++; print "BODY differs: " name }
    }
    printf "sheets that stood: %d; head changed: %d; body changed: %d; new sheets: %d\n", olds, hc + 0, bc + 0, added + 0
    for (k in K) printf "changed head lines of kind [%s]: %d\n", k, K[k]
    exit
}
