# Tables over outside.tsv. Run: awk -F'\t' -f outside-tables.awk outside.tsv
NR == 1 { next }
{
  t = $1; n = ($3 == "binary" ? 0 : $3)
  f[t]++; l[t] += n; b[t] += $4; m[t, $11]++
  e = $5; ef[e]++; el[e] += n; eb[e] += $4; em[e, $11]++
  pk[$6]++; pkn[$6, $11]++
  mk[$11]++; F++; L += n; B += $4
}
END {
  print "TOTAL files " F " lines " L " bytes " B " NAMED " mk["NAMED"]+0 " AMBIGUOUS " mk["AMBIGUOUS"]+0 " NOT-NAMED " mk["NOT-NAMED"]+0
  print "in_package yes " pk["yes"]+0 " (named " pkn["yes", "NAMED"]+0 ")  no " pk["no"]+0 " (named " pkn["no", "NAMED"]+0 ")"
  print "BY TOP (files, lines, bytes, named, ambiguous)"
  for (t in f) print "T\t" t "\t" f[t] "\t" l[t] "\t" b[t] "\t" m[t, "NAMED"]+0 "\t" m[t, "AMBIGUOUS"]+0
  print "BY EXT"
  for (e in ef) print "E\t" e "\t" ef[e] "\t" el[e] "\t" eb[e] "\t" em[e, "NAMED"]+0 "\t" em[e, "AMBIGUOUS"]+0
}
