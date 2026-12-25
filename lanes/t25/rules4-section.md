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
