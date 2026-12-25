# Lane t24 run 12 (brief coordinator-tools/brief-t24-r12.txt; wound down at the coordinator's word; earlier runs: git history)

## Stands (tree: HEAD 7e669a8 plus uncommitted entries of the porting lanes under crates/)
1. SECRET-DEBUG.md, the page, stands alone: (1) lines that let a value out, (2) short list, (3) sums, (4) wide table by lane,
   (5) hand-written Debugs, (6) not read and limits.
2. Tables: SECRET-TYPES.tsv, SECRET-HOLDERS.tsv, SECRET-BREAKS.tsv, CANDIDATES.tsv, DISPLAY-SITES.tsv, SHORT-LIST.tsv.
3. Carrier types (by what a field IS) are in, with the column `found`.

## Left, in this order
1. CANDIDATES.tsv rows with verdict not-read (227), ordered by `rank`. Read windows: WINDOWS.tsv (tools/windows.awk; made before
   the first verdicts, so rebuild it). Start with rank order in zc-core, zc-shared, zc-adapters.
2. DISPLAY-SITES.tsv rows not-read (52; zc-libs token sites are cron/semver words by name, lowest).
3. The hand-written Debugs of section 5 (13 types, none read): does the impl print the secret field or hide it. Verdict rows:
   the line of the `impl` with PRINTS, HIDES or PARTLY.
4. Seen and not followed: client.rs:503 (URL with user and password into an error text); whether requires_git in
   plugins/source_errors.rs redacts the address of github_archive_source.rs:120; main.rs:103 prints response header values.

## Read calls
Rust files of the port: 81 of 120. Files of the original: 0.

## How the tool is run (R = the repository, L = R/lanes/t24; one command each, output files are its own)
tcc -Wall -Werror -run L/tools/secret.c freq R L        (FIELD-NAMES.txt)
tcc -Wall -Werror -run L/tools/secret.c carriers R L    (CARRIER-NAMES.txt)
tcc -Wall -Werror -run L/tools/secret.c all R L COMMIT L/tools/secret-verdicts.txt
awk -f L/tools/windows.awk -v out=L/WINDOWS.tsv L/CANDIDATES.tsv
secret.c holds the words, the carriers' reasons, the tokenizer and the parser; secret2.h the rest.
secret-verdicts.txt: file|line,line|FORMATS or NOT or TEST or SHOWN|type|what the read saw ('# reads-used: N' feeds the page).
A verdict is keyed by file and line: rows that no longer match are counted on the page.

## Columns
SECRET-TYPES: match = how the row was found (field, variant-name, type-name, doc, type, carrier); value = what the matched field
can hold (text, type, dyn, none); debug = derived, hand, none; words; fields; found = by field name / by field type / both;
carrier_types (IS X = the row is the carrier itself). lane = newest of t26, t23, t18 whose list holds the file.
SECRET-BREAKS: holders_one_level / holders_chain = other types holding it that derive Debug; hand_debug_holders; needs_debug =
a trait that demands Debug; lines_naming_main/test; ambiguous_nodes = names resolved to more than one type.
CANDIDATES: forms F = {:?} literal, A = assert_eq/ne, U = unwrap/expect, V = unwrap_err/expect_err, D = dbg, T = log macro ?x,
G = Debug::fmt; hit_names = names on the line typed with a holding type.

## Determinism
The six tables were the same md5 in the last runs. SECRET-DEBUG.md: the run straight after the last tool edit gave another md5
than the two after it; those two are equal. Not explained (not checked: a porting lane's edit of a test file would change only
the page's count of test lines). The same pattern met CANDIDATES.tsv once with the first version of the tool.
Control: tool structs + enums 8464; grep -rhE of `struct|enum` declaration lines over crates/ 8465.

## Rules broken
- One grep with line output asked two lane lists (t23, t26) for the pattern mcp.rs, not one path; one `grep -c .` counted the
  lines of three lists.
- One `git status --porcelain --untracked-files=all -- lanes/t24` printed far more than 150 lines (most of them files of
  earlier runs).
- Some commands that printed a count or one line did not end in `cut -c1-200`.
