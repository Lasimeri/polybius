# Splits the office server's lines for the ruling. Run:
#   awk -F'\t' -f office-split.awk PROPOSED_ROWS.tsv
# Column 5 = lines, column 12 = path. The panel-only line ranges are assigned by hand from the
# reads and greps named in PLUGIN-SERVERS.md: server.ts 334 to the end (10 app tools, 3 resources),
# files.ts 164 to the end (the importer), documents.ts 165 to 233 (load, chunk, report).
$12 ~ /office-runtime\/src\// {
  p = $12; sub(/^.*office-runtime\/src\//, "", p)
  n = $5 + 0; total += n; files++
  panel = 0
  if (p == "adapters/server.ts") panel = n - 333
  else if (p == "adapters/files.ts") panel = n - 163
  else if (p == "app/documents.ts") panel = 69
  else if (p == "adapters/assets.ts") panel = n
  if (p ~ /^adapters\/parse\/(docx|ooxml|pptx|xlsx|pdf)\.ts$/) { par += n; parf++ }
  else if (p == "adapters/parse/dommatrix.ts") { shim += n }
  else { pan += panel; if (panel) panf++; log_ += n - panel; if (n - panel) logf++ }
}
END {
  print "server logic (files " logf ")\t" log_
  print "own parser code over the libraries (files " parf ")\t" par
  print "DOMMatrix shim for pdf.js (files 1)\t" shim
  print "panel only (files with such lines " panf ")\t" pan
  print "total (files " files ")\t" total
}
