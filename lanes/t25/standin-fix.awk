# Run 6: applies standin-fix.tsv (rows of the same seven columns, keyed by n;
# verdict DROP removes the row) to standin-judged.tsv and writes the file back.
#   awk -F'\t' -v out=standin-judged.tsv -f standin-fix.awk standin-fix.tsv standin-judged.tsv
NR == FNR { fix[$1] = $0; drop[$1] = ($2 == "DROP"); next }
{ line[++n] = ($1 in fix) ? (drop[$1] ? "" : fix[$1]) : $0 }
END { for (i = 1; i <= n; i++) if (line[i] != "") print line[i] > out }
