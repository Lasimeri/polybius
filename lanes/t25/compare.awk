# compare.awk (lane t25, run 8): the audit's HEADER-OPEN files against the register's.
# Run: awk -f compare.awk -v OUT=compare.tsv ledger/port.tsv lanes/t24/PORT-AUDIT.tsv OPEN-REGISTER.tsv
BEGIN { FS = "\t"; split("OPEN|NOT WHOLE|NOT HERE|not ported|stand-in|not yet|skeleton|not this run|partial|missing|later|in part", w, "|"); for (i in w) aud[w[i]] = 1 }
FNR == 1 { nf++ }
nf == 1 { if (FNR > 1) class[$13] = $2; next }
nf == 2 { if (FNR == 1) { for (i = 1; i <= NF; i++) col[$i] = i; next }
          inaudit[$col["rust_path"]] = 1; if ($col["classes"] ~ /HEADER-OPEN/) a[$col["rust_path"]] = 1; next }
FNR > 1 { n = split($7, p, ","); for (i = 1; i <= n; i++) if (p[i] in aud) mine[$2] = 1 }
END {
  printf "file\twhere\tledger_class\tin_audit_population\n" > OUT
  for (f in a) { na++; if (!(f in mine)) { ao++; printf "%s\taudit only\t%s\t%d\n", f, class[f], (f in inaudit) > OUT } }
  for (f in mine) { nm++; if (!(f in a)) { mo++; printf "%s\tregister only\t%s\t%d\n", f, class[f], (f in inaudit) > OUT } }
  printf "audit HEADER-OPEN %d, register files with an audit word %d, audit only %d, register only %d\n", na, nm, ao, mo
}
