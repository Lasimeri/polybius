# Splices the section "File by file" (file `sec`) into the plan read as input
# and writes `out` (may be the input: all of it is read before writing).
#   awk -v sec=L/service-files-section.md -v out=L/SERVICES-PLAN.md -f section.awk L/SERVICES-PLAN.md
BEGIN { if (head == "") head = "## File by file" }
$0 == head { skip = 1; next }
skip && /^## / { skip = 0 }
!skip { line[++n] = $0 }
END {
    while (n && line[n] == "") n--
    for (i = 1; i <= n; i++) print line[i] > out
    print "" > out
    while ((getline s < sec) > 0) print s > out
    close(out)
}
