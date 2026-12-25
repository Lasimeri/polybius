# Catalogue of the graphical interface (lane t25, run 1)

Scope: packages/ui, desktop, server, client, zcode-server-cli of the original.
4898 source files, 1098560 lines (newline count), tests included. Skipped: the
directory packages/desktop/build, 10 .d.ts files, 7 .mts/.cts files (not in the
brief's extension list). Classes and areas are ASSIGNED BY RULE, not read.

Commands (L = lanes/t25, ROOT = the original's root):

    tcc -Wall -Werror -run L/guicat.c ROOT L/gui.tsv L/imports.tsv \
        packages/client packages/server packages/zcode-server-cli \
        packages/desktop packages/ui
    awk -F'\t' -v out=L/tables.md -v rows=L/proposed-rows.tsv -f L/report.awk L/gui.tsv

guicat.c includes classify.h (the class rules) and main.h (the two passes).

## 1. Rules, in the order applied (first match wins)

The rule that fired is the column `rule` of gui.tsv. Paths are compared lower-case.

| rule | fires on | class | files | lines |
|---|---|---|---|---|
| R01 | path holds /test/, /tests/, __tests__, .test., .spec., /e2e/ | TEST | 2406 | 572940 |
| R02 | path i18n/locales/, or string-table lines over half of a file that has no function body | STRINGS | 3 | 22542 |
| R03 | path names the vendor, or 3 vendor mentions per 100 lines, or import of a module whose PATH names the vendor | BANNED | 36 | 12173 |
| R04 | *.config.*, tsup, build-*, scripts/, vite/, packaging/, server-cli platform/ | PLATFORM | 127 | 23239 |
| R05 | a path word of the account list (below) | ACCOUNT-TIED | 204 | 38136 |
| R06 | packages/desktop outside the ported features (scheduler, cron, automation, remote, sourceServer, mcpUserDirectory, database startup, storage preparation, network policy, log retention, main/logger, bots bridge) | PLATFORM | 243 | 60308 |
| R07 | imports electron | PLATFORM | 5 | 2308 |
| R08 | ui: Desktop*, Windows* chrome, updater, deep link file names | PLATFORM | 19 | 2210 |
| R09 | browser-use, embedded browser, webview, plugin-ui, gen-ui, whiteboard, PDF, media, web element, image editor, lottie, canvas and audio kits | HTML-ONLY | 129 | 17290 |
| R10 | a webview, iframe, canvas, video or audio element | HTML-ONLY | 6 | 1858 |
| R11 | .css .scss .html | PRESENTATION | 3 | 2262 |
| R12 | components/icons, assets, components/ui, themes, fonts, icon/shimmer/animation/skeleton names | PRESENTATION | 68 | 9576 |
| R13 | no JSX and no function body | TYPES | 83 | 2907 |
| R14 | no JSX | LOGIC | 959 | 155213 |
| R15 | at most 2 JSX elements, no handler, 80 lines or more | LOGIC | 4 | 723 |
| R16 | event handlers, state/effect/store/service hooks, or service calls | SCREEN | 474 | 161799 |
| R17 | translated text or an @zcode import | SCREEN | 62 | 6507 |
| R17b | renders {name.field} as element content, or imports @/lib/ | SCREEN | 19 | 3339 |
| R18 | the rest: pure markup | PRESENTATION | 48 | 3230 |

Vendor words: zai, z.ai, zhipu, bigmodel, feishu, lark, weixin, wechat, counted
in code and strings with comments removed; the theme ids zai-dark and zai-light
are not counted. Account path words: rewards, highspeed, offpeak, off-peak,
marketing, cloud-content, cloudcontent, /feedback/ (ui: any *feedback* file),
web-remote, webremote, conversationshare, codingplan, coding-plan, startplan,
start-plan, quota, manual-claim-plan, billing, subscription.

Column `ban_evidence` keeps every raw finding (path; text:N; import:SPEC, the
first imported module that names the vendor anywhere) for EVERY file that has
one, whether or not R03 fired, so the ban can be cut again. For ACCOUNT-TIED
rows it holds the path word. Column `vendor_mentions` is the text count.

Web remote control relay: class ACCOUNT-TIED (R05). Evidence:
packages/desktop/src/main/webRemoteControlManager.ts line 1409 refuses without
`login.jwt`, the official account token; src/main/index.ts lines 783 to 786
states this build has no official account and returns undefined.

## 2. How tests were told from sources

By path alone (R01). Of the 2406 TEST files: 1586 files (375853 lines) under
test/ or tests/, 773 (193069) under e2e/, 47 (4018) by .test. or .spec. in the
name (command: awk over gui.tsv on the path). 12 of them were read: all are test
files or test support (an e2e seed fixture, a browser fixture). 0 wrong. TEST is
52 per cent of all lines; the sum of lines without tests is 525620.

## 3. The check of the rules

Sample rule (sample.awk): the files of a class with at most 300 lines, sorted by
path, rows int((2i+1)*N/24) for i = 0..11. The sample used is L/sample1.tsv,
drawn BEFORE the repair (re-running sample.awk now gives other rows). Bias: files
over 300 lines were never sampled. Some files over 150 lines were read only to
line 150 (about 12). The verdict is the reader's judgment of one reader.

| class | read | wrong before repair | note |
|---|---|---|---|
| BANNED | 12 | 6 | 5 barrels/generic files banned by import only; a generic model selector with 4 mentions |
| ACCOUNT-TIED | 12 | 1 | a build script (cloud-content video) |
| LOGIC | 12 | 0 | |
| SCREEN | 12 | 0 | |
| PRESENTATION | 12 | 4 | all four in R18: they render data |
| PLATFORM | 12 | 0 | |
| HTML-ONLY | 12 | 0 | judged as parts of features the plan lists as not reproducible |
| TYPES | 12 | 0 | the first draw |
| TEST | 12 | 0 | |
| STRINGS | 3 | 3 | all 3 were code caught by the line ratio; the 3 locale tables (the whole class now) were not read |

Repair, made once: (1) STRINGS by ratio needs a file without function bodies;
(2) R03: an import fires only for a module whose path names the vendor, and text
needs 3 mentions per 100 lines. Justification from the sample: the correct text
bans stood at 3.2 to 15.4 per 100 lines, the wrong one at 2.3; (3) R04 (build)
before R05 (account); (4) translated-text detection now skips a line break after
`formatMessage(`; (5) new rule R17b.

After repair, ON THE SAME SAMPLE (so optimistic; no fresh sample was read):
PRESENTATION 0 wrong of the 8 that stay (4 moved to SCREEN), ACCOUNT-TIED 0 wrong,
STRINGS sample files now LOGIC, BANNED: 4 correct bans stay, all 6 wrong ones are
free, and 2 correct bans are LOST: root/accountConnectionLossSuggestion.ts
(1 mention in 136 lines, now LOGIC) and BrowserOAuthLoginButton.tsx (no mention,
now SCREEN). So R03 now errs toward keeping work, and account code of low vendor
density is inside LOGIC and SCREEN.

## 4. Tables

### Files / lines by package and class

| class | client | server | zcode-server-cli | desktop | ui | total |
|---|---|---|---|---|---|---|
| LOGIC | 5 / 535 | 50 / 12258 | 39 / 5908 | 47 / 11494 | 822 / 125741 | 963 / 155936 |
| SCREEN | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 555 / 171645 | 555 / 171645 |
| ACCOUNT-TIED | 6 / 990 | 0 / 0 | 0 / 0 | 20 / 3130 | 178 / 34016 | 204 / 38136 |
| BANNED | 0 / 0 | 0 / 0 | 0 / 0 | 2 / 909 | 34 / 11264 | 36 / 12173 |
| PLATFORM | 0 / 0 | 2 / 151 | 16 / 2383 | 355 / 83236 | 21 / 2295 | 394 / 88065 |
| PRESENTATION | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 119 / 15068 | 119 / 15068 |
| HTML-ONLY | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 135 / 19148 | 135 / 19148 |
| STRINGS | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 3 / 22542 | 3 / 22542 |
| TYPES | 1 / 17 | 4 / 91 | 1 / 13 | 5 / 146 | 72 / 2640 | 83 / 2907 |
| TEST | 6 / 1380 | 29 / 11141 | 33 / 7167 | 1134 / 275838 | 1204 / 277414 | 2406 / 572940 |

### Lines by area and class (files in brackets for SCREEN)

| area | LOGIC | SCREEN | ACCOUNT-TIED | BANNED | PLATFORM | PRESENTATION | HTML-ONLY | STRINGS | TYPES | TEST |
|---|---|---|---|---|---|---|---|---|---|---|
| Boot | 4441 | 5071 (20) | 0 | 370 | 736 | 146 | 96 | 0 | 204 | 1999 |
| Shell | 2176 | 4645 (5) | 173 | 0 | 16911 | 187 | 0 | 0 | 369 | 20045 |
| Sidebar | 10806 | 18208 (62) | 551 | 573 | 0 | 100 | 0 | 0 | 472 | 9715 |
| Header | 1266 | 4559 (15) | 0 | 0 | 0 | 42 | 0 | 0 | 113 | 1724 |
| Chat | 15280 | 23917 (45) | 6559 | 1172 | 0 | 221 | 0 | 0 | 470 | 28577 |
| Composer | 9542 | 10636 (24) | 1505 | 1304 | 0 | 0 | 1047 | 0 | 129 | 11548 |
| Dialogs | 814 | 5042 (11) | 129 | 0 | 338 | 40 | 84 | 0 | 16 | 6011 |
| Tool calls | 2280 | 9241 (42) | 297 | 0 | 0 | 63 | 7112 | 0 | 44 | 965 |
| Side panes | 8242 | 11854 (44) | 0 | 0 | 15394 | 2887 | 6036 | 0 | 171 | 29575 |
| Automations | 2506 | 5532 (8) | 87 | 0 | 237 | 182 | 0 | 0 | 99 | 7483 |
| Workflows | 12833 | 21462 (99) | 0 | 0 | 433 | 549 | 0 | 0 | 80 | 38744 |
| Plugin store | 1008 | 2289 (5) | 0 | 0 | 3461 | 32 | 0 | 0 | 0 | 10856 |
| Remote | 26589 | 10101 (34) | 8131 | 0 | 2321 | 117 | 0 | 0 | 283 | 66901 |
| Resources | 302 | 1272 (7) | 0 | 0 | 1387 | 0 | 0 | 0 | 0 | 2496 |
| Bots | 426 | 632 (5) | 0 | 2011 | 0 | 0 | 0 | 0 | 0 | 4026 |
| Settings | 6428 | 24702 (81) | 5471 | 5031 | 7272 | 141 | 0 | 0 | 9 | 10630 |
| Server | 7531 | 0 (0) | 0 | 0 | 2534 | 0 | 0 | 0 | 31 | 9595 |
| Shared | 42891 | 9869 (33) | 7919 | 440 | 263 | 10337 | 4085 | 22542 | 316 | 146868 |
| Unknown | 575 | 2613 (15) | 7314 | 1272 | 36778 | 24 | 688 | 0 | 101 | 165182 |

Unknown area: 941 files, 235 of them not tests (mostly desktop main/host and
build files). Areas are by path words and were NOT checked by reading.

### Files that mention the vendor and are not banned (tests left out)

They are ported; the mentions are left out line by line. 43 files, 52936 lines,
828 mentions (ACCOUNT-TIED files with mentions are in this count).

| area | files | lines | mentions |
|---|---|---|---|
| Boot | 3 | 914 | 15 |
| Shell | 2 | 976 | 8 |
| Sidebar | 1 | 143 | 3 |
| Chat | 5 | 6046 | 15 |
| Automations | 1 | 1964 | 3 |
| Remote | 3 | 1678 | 18 |
| Bots | 1 | 223 | 4 |
| Settings | 7 | 4673 | 42 |
| Server | 2 | 657 | 3 |
| Shared | 9 | 25871 | 622 |
| Unknown | 9 | 9791 | 95 |

The files: `awk -F'\t' '$22>0 && $18!="BANNED" && $18!="TEST"' L/gui.tsv`.

## 5. What the port already has (by module FILE NAMES only, not read)

crates/zc-tui holds 93 .rs files (the command line program's chat screen). Their
names cover: Chat (transcript, markdown, thought, tool calls, diff display,
compact timeline, streaming), Composer (input, history, file mentions, clipboard
image, queued inputs, mode/model/effort suggestions), Dialogs (permission,
approval, question, selection), a sidebar (MCP status, modified files,
subagents, shortcuts), workflow cards and subagent views. So those six areas of
the SCREEN column (Chat, Composer, Dialogs, Tool calls, Sidebar, Workflows) must
not be counted as new work without a file-by-file comparison, which was not done.

## 6. Against November

| item | November | this run |
|---|---|---|
| ui feature logic (ui LOGIC+SCREEN, no tests) | at most about 172000 | 297386 |
| ui that disappears, is dropped or account-tied, with locale tables | about 228000 | 104333 |
| ui lines without tests | 400398 | 404359 |
| desktop+server+server-cli+client feature lines (LOGIC) | about 23100 | 30195 |
| the same packages, plumbing (PLATFORM) | about 97500 | 85770 |

Command: the awk over gui.tsv that sums column 3 by package and class without
TEST. The first two differ by more than a fifth because November split each
.tsx file into a logic share (25 to 45 per cent) and markup, while this run
gives a whole file one class: a SCREEN file keeps all its markup and class-name
lines. So 297386 is the size of the files to be re-created, not of the logic in
them; November's guess of 40000 to 60000 lines of equivalent work is neither
confirmed nor refuted here. The LOGIC difference (31 per cent): this run counts
every file without JSX as logic, including process glue that November put under
plumbing.

## 7. The three sums (from report.awk)

| sum | lines |
|---|---|
| LOGIC | 155936 |
| SCREEN | 171645 |
| disappears or banned (PLATFORM + PRESENTATION + HTML-ONLY + BANNED), ACCOUNT-TIED NOT in it | 134454 |
| the same WITH ACCOUNT-TIED (its features dropped) | 172590 |
| ACCOUNT-TIED alone | 38136 |

STRINGS 22542, TYPES 2907 and TEST 572940 are in none of them. ACCOUNT-TIED files
are in neither LOGIC nor SCREEN: if the features are kept, those two sums rise by
up to 38136 together. LOGIC includes files of low vendor density whose account
branches are left out line by line.

## 8. Not done

Deliverable 2 (c), per area the SCREEN files largest first with the @zcode and
service modules they import and whether the port has each: NOT written.
L/imports.tsv holds the raw material (rows: path, specifier or SERVICE,
imported names).

## 9. Fresh sample of run 2 (6 files per class, not the sample that drove the repair)

Rule: L/sample2.awk (per class sorted by path, every Nth row from row N/2). Files
and verdicts with reasons: L/sample2.tsv. No rule was changed. Wrong out of 6:
BANNED 3, LOGIC 2, PRESENTATION 1, SCREEN 0, ACCOUNT-TIED 0, PLATFORM 0,
HTML-ONLY 0. Unclear, one each: BANNED, LOGIC, SCREEN, HTML-ONLY.

Class BANNED holds generic files with vendor branches (BotsDialog.tsx,
v4/composer/V4ComposerToolbar.tsx, an icon barrel), so its 12,173 lines are NOT
all to be dropped. What to drop there is the vendor branches.

## 10. Rules repaired (run 4)

This section replaces the class numbers of sections 1, 4 and 7, which stay as run 1 wrote them.
AREA-NEEDS.md and the services tables were made from the classes BEFORE this repair.

- R03 (ban): BANNED only when the PATH names the vendor, or the path carries an account
  word of R05 AND the text has 3 vendor mentions per 100 lines. Text or imports alone never
  ban. MARK: a file that is not BANNED and not TEST and has a vendor mention in its text or
  an import of a vendor module gets the value `mark:branches` first in the column
  `ban_evidence` (no new column): the file is ported, its vendor branches are left out.
- R09 (HTML-ONLY): the path list also holds `pptx` and `/presentation/`.
- R12 (PRESENTATION by primitive path): not for a file that holds logic, meaning 3 or more
  state hooks AND 40 or more function bodies (it then goes on to the later rules).

Commands: guicat.c, then assign.awk (writes column 23), then
`awk -F'\t' -v out=L/rules4-section.md -v moved=L/rules4-moved.tsv -f L/rules4.awk
L/gui.before.tsv L/gui.tsv L/sample1.tsv L/sample2.tsv`. gui.before.tsv is the unrepaired
tool's output, equal to run 1's gui.tsv in class, rule, ban_evidence and lines on all rows.

| class | files before | lines before | files after | lines after | marked files after | marked lines |
|---|---|---|---|---|---|---|
| LOGIC | 963 | 155936 | 961 | 156010 | 30 | 6705 |
| SCREEN | 555 | 171645 | 569 | 182264 | 49 | 37096 |
| ACCOUNT-TIED | 204 | 38136 | 205 | 38469 | 27 | 6835 |
| BANNED | 36 | 12173 | 8 | 1286 | 0 | 0 |
| PLATFORM | 394 | 88065 | 396 | 88974 | 20 | 18342 |
| PRESENTATION | 119 | 15068 | 116 | 10981 | 7 | 2507 |
| HTML-ONLY | 135 | 19148 | 152 | 22256 | 0 | 0 |
| STRINGS | 3 | 22542 | 3 | 22542 | 3 | 22542 |
| TYPES | 83 | 2907 | 82 | 2838 | 5 | 339 |
| TEST | 2406 | 572940 | 2406 | 572940 | 0 | 0 |
| all | 4898 | 1098560 | 4898 | 1098560 | 141 | 94366 |

Rows that changed class:

| old | new | files | lines |
|---|---|---|---|
| LOGIC | HTML-ONLY | 12 | 1778 |
| SCREEN | HTML-ONLY | 2 | 149 |
| BANNED | LOGIC | 9 | 1611 |
| BANNED | SCREEN | 13 | 7975 |
| BANNED | ACCOUNT-TIED | 1 | 333 |
| BANNED | PLATFORM | 2 | 909 |
| BANNED | PRESENTATION | 3 | 59 |
| PRESENTATION | LOGIC | 1 | 241 |
| PRESENTATION | SCREEN | 3 | 2793 |
| PRESENTATION | HTML-ONLY | 2 | 1112 |
| TYPES | HTML-ONLY | 1 | 69 |
| all changes | | 49 | 17029 |

Both samples under the new rules (counts of wrong):

| class | sample1 read | wrong before run 4 | wrong now | sample2 read | wrong before run 4 | wrong now | unclear |
|---|---|---|---|---|---|---|---|
| LOGIC | 12 | 0 | 0 | 6 | 2 | 0 | 1 |
| SCREEN | 12 | 0 | 0 | 6 | 0 | 0 | 1 |
| ACCOUNT-TIED | 12 | 0 | 0 | 6 | 0 | 0 | 0 |
| BANNED | 12 | 2 | 2 | 6 | 3 | 1 | 1 |
| PLATFORM | 12 | 0 | 0 | 6 | 0 | 0 | 0 |
| PRESENTATION | 12 | 0 | 1 | 6 | 1 | 0 | 0 |
| HTML-ONLY | 12 | 0 | 0 | 6 | 0 | 0 | 1 |
| TYPES | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| TEST | 12 | 0 | 0 | 0 | 0 | 0 | 0 |
| all | 108 | 2 | 3 | 42 | 6 | 1 | 4 |

Sampled files that are wrong now (or unclear and moved): sample, sampled class, new class, expected.

- sample1, PRESENTATION: now LOGIC, expected PRESENTATION: packages/ui/src/components/ui/smooth-metric-value.tsx
- sample1, BANNED: now LOGIC, expected BANNED: packages/ui/src/root/accountConnectionLossSuggestion.ts
- sample1, BANNED: now SCREEN, expected BANNED: packages/ui/src/settings/model-provider-section/BrowserOAuthLoginButton.tsx
- sample2, BANNED: now SCREEN, expected BANNED: packages/ui/src/login/LoginApiKeyForm.tsx
- sample2-unclear, BANNED: now LOGIC, expected -: packages/ui/src/settings/model-provider-section/constants.ts

Limits, not repaired a second time:

- smooth-metric-value.tsx (an animated number) passes the new R12 test and falls to R15
  LOGIC: a miss. A test on state hooks AND event handlers would keep it PRESENTATION.
- The two sample1 bans lost by run 1's repair stay lost, and LoginApiKeyForm.tsx is now
  only marked: account code whose path holds no vendor name and no account word of R05
  (login, credential, oauth, account are not in that list) is inside LOGIC and SCREEN.
- Both samples drove repairs, so these counts are optimistic; no file was read in run 4.

## 11. Screens beside crates/zc-tui (run 4)

The 10 largest SCREEN files (classes of section 10) of four areas, lanes/t25/names.c,
judged one by one: lanes/t25/screens-port.tsv. Made by lanes/t25/screens.awk. The
judgment is the lane's, not a tool's: 16 rows READ (first 60 lines of the original, port
files not read), 24 rows BY NAMES. A named module shows the same thing; it says nothing
about how complete it is.

| area | files | lines | with a module | lines | partly or generic only | lines | none | lines |
|---|---|---|---|---|---|---|---|---|
| Chat | 10 | 17472 | 5 | 11500 | 2 | 3985 | 3 | 1987 |
| Composer | 10 | 9453 | 8 | 7841 | 1 | 1024 | 1 | 588 |
| Dialogs | 10 | 4989 | 2 | 2201 | 1 | 417 | 7 | 2371 |
| Tool calls | 10 | 4159 | 4 | 1648 | 5 | 2192 | 1 | 319 |
| all | 40 | 36073 | 19 | 23190 | 9 | 7618 | 12 | 5265 |
