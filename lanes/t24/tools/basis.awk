# Adds the column rests_on to tools/gap-verdicts.tsv: "read" for every fifth row of run 8 (read by
# run 9 as its control), "search line" for the rest. All rows are held and written at the end, so
# OUT may be the input. Run once: a file that has the column is left alone.
#   awk -v OUT=path -f basis.awk gap-verdicts.tsv
NR == 1 && /rests_on$/ { done = 1; exit }
NR == 1 { line[1] = $0 "\trests_on"; next }
{ line[NR] = $0 "\t" ((NR - 1) % 5 == 0 ? "read" : "search line") }
END { if (done) exit; for (i = 1; i <= NR; i++) print line[i] > OUT }
