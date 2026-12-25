# Appends the section on the files outside every package to CENSUS.md. Run once:
#   awk -F'\t' -v out=CENSUS.md -f outside-section.awk outside.tsv outside-named.tsv
function say(s) { print s >> out }
FNR == 1 { file++; next }
file == 1 {
  t = $1; n = ($3 == "binary" ? 0 : $3)
  f[t]++; l[t] += n; b[t] += $4; m[t, $11]++; mk[$11]++; F++; L += n; B += $4
  if ($6 == "yes") pin++
  if ($2 ~ /^apps\/zcode-cli\/packages\/([a-z-]+-plugin|bundled-skills)\//) {
    split($2, a, "/")
    if (a[5] ~ /^(skills|commands|agents|hooks|docs|templates|output-styles|\.zcode-plugin|\.mcp\.json)$/) { pf++; pl += n; pb += $4; if ($11 == "NAMED") pn++ }
  }
  next
}
file == 2 { if (++k <= 40) { p[k] = $2; li[k] = $3; by[k] = $4; nb[k] = $8; lf[k] = $9 ":" $10 } }
END {
  say("")
  say("## The files in no package of either measuring lane (run 3)")
  say("")
  say("Tool tools/outside.c: a walk of the original minus the paths of census.tsv (column 2) and")
  say("lanes/t25/gui.tsv (column 2). Tables: outside.tsv (one row per file) and outside-named.tsv.")
  say("These two lists hold source files only, so non-source files inside packages are in here too")
  say("(column in_package). Left out by directory name: build 24 files, .git 28 files; node_modules,")
  say("dist, out, coverage none. NAMED = the file's name (8 characters or more) stands as a whole")
  say("name in 1 to 20 of the 1,812 ledger files. Command:")
  say("`tcc -Wall -Werror -run tools/outside.c ORIGINAL_ROOT PORT.TSV CENSUS.TSV GUI.TSV outside.tsv outside-named.tsv`")
  say("")
  say("Total " F " files, " L " lines of text, " B " bytes; " pin " of them inside a package. NAMED " mk["NAMED"] ", AMBIGUOUS " mk["AMBIGUOUS"] ", NOT-NAMED " mk["NOT-NAMED"] ".")
  say("")
  say("By top directory, those with 20 files or more (all are in outside.tsv):")
  say("")
  say("| top | files | lines | bytes | named | ambiguous |")
  say("|---|---|---|---|---|---|")
  while (1) {
    best = ""
    for (t in f) if (f[t] >= 20 && !(t in done) && (best == "" || f[t] > f[best])) best = t
    if (best == "") break
    done[best] = 1
    say("| " best " | " f[best] " | " l[best] " | " b[best] " | " m[best, "NAMED"]+0 " | " m[best, "AMBIGUOUS"]+0 " |")
  }
  say("")
  say("By kind (extension), the 14 with 40 files or more, from tools/outside-tables.awk: md 2,773 files")
  say("(158 named), svg 2,358, txt 1,779, json 1,089 (90 named), mjs 175, js 115, png 109, ts 95, tsx 89,")
  say("html 62, mdx 55, py 45 (2 named), xsd 43, cs 40.")
  say("")
  say("### The 40 largest named files (bytes)")
  say("")
  say("| file | lines | bytes | ledger files | first of them |")
  say("|---|---|---|---|---|")
  for (i = 1; i <= k && i <= 40; i++) say("| " p[i] " | " li[i] " | " by[i] " | " nb[i] " | " lf[i] " |")
  say("")
  say("### The 12 largest of them: what the program does with the file")
  say("")
  say("One read of the named ledger line each (rows that share a line share the read).")
  say("")
  say("| file | verdict | what the line is |")
  say("|---|---|---|")
  say("| pnpm-lock.yaml (root and apps/zcode-cli) | only the name | context/index.ts:296 looks for that file in the USER'S project to name its package manager |")
  say("| config/provider/zcode-builtin.json | READ AT RUN TIME | cli/src/provider-runtime-env.ts:18 names it as an embedded asset; lines 133 and 134 (grep) resolve it beside the entry or in config/ |")
  say("| docs/v4-refactor/10-protocol-spec.md | only mentions | a comment in shared toolDisplay.ts |")
  say("| the two react-best-practices AGENTS.md | only the name | the help text of /init speaks of the user's AGENTS.md |")
  say("| bundled-skills dynamic-workflows/SKILL.md | READ AT RUN TIME (not by this line) | the line named is a comment; bootstrap/src/app/bundled-skills.ts:36 to 41 lists SKILL.md, patterns.md, examples.md as required assets of the pack |")
  say("| docs/dynamic-workflow/transcript-and-notifications.md | only mentions | a comment |")
  say("| docs/highspeed/highspeed-card-spec.md | only mentions | a comment |")
  say("| pdf-plugin skills/pdf/SKILL.md | read at run time, by directory (not by this line) | the line is a comment on frontmatter; skills are found by walking skill directories for the name SKILL.md (assigned by the name; the walk was not read) |")
  say("| pdf-plugin skills/pdf/briefs/report.md | unrelated | adapters/src/workflow/index.ts:118 writes a run's own report.md |")
  say("| apps/zcode-cli/docs/design/v2/memory/README.md | unrelated | bundled-plugins.ts:42 is the seed list of a plugin's top-level names |")
  say("")
  say("### What this measure finds and what it cannot")
  say("")
  say("- REAL DATA THE PORT NEEDS: the content of the plugins and of the bundled skill pack: " pf " files,")
  say("  " pl " lines, " pb " bytes under skills, commands, agents, hooks, docs, templates,")
  say("  output-styles, .zcode-plugin and .mcp.json of the *-plugin packages and bundled-skills;")
  say("  only " pn " are NAMED. The program copies plugin directories (bundled-plugins.ts:39 on) and finds")
  say("  skills by walking, so a file name search cannot see the rest. They are files to SHIP, not")
  say("  files to port; no ledger column says how the port ships them.")
  say("- config/provider/zcode-builtin.json: 43 lines match bigmodel, zhipu or z.ai (grep -c): the")
  say("  port cannot ship it as it is.")
  say("- A name hit is not a use: 9 of the 12 largest are comments, the user's own files, or an")
  say("  unrelated file of the same name. Files of one name share their hits (column same_name).")
}
