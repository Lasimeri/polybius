# The imports of the office server's source files. Run:
#   awk -v out=OUT.tsv -v root=ORIGINAL_ROOT/ -f office-imports.awk FILES...
# Columns: file, line, specifier, class (relative | node | package), type-only (yes|no).
# "from X", import X, import(X), require(X) and require.resolve(X) are matched on any line,
# so a multi-line import is found at its closing line.
function emit(spec, typeonly,   f, cls) {
  f = FILENAME
  if (index(f, root) == 1) f = substr(f, length(root) + 1)
  if (spec ~ /^\./) cls = "relative"
  else if (spec ~ /^node:/ || spec ~ /^(fs|path|url|os|crypto|module|buffer|util|stream|zlib|child_process|worker_threads)(\/|$)/) cls = "node"
  else cls = "package"
  print f "\t" FNR "\t" spec "\t" cls "\t" typeonly > out
}
FNR == 1 { pending = 0 }
/^[ \t]*(\/\/|\*|\/\*)/ { next }
/^[ \t]*(import|export)[ \t]+type[ \t]/ { pending = 1 }
{
  line = $0
  while (match(line, /(from[ \t]+|import[ \t]*\([ \t]*|require(\.resolve)?[ \t]*\([ \t]*|^import[ \t]+)"[^"]+"/)) {
    m = substr(line, RSTART, RLENGTH)
    line = substr(line, RSTART + RLENGTH)
    sub(/^[^"]*"/, "", m); sub(/"$/, "", m)
    emit(m, pending ? "yes" : "no")
  }
  if ($0 ~ /;[ \t]*$/) pending = 0
}
