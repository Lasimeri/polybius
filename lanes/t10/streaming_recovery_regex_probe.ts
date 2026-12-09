// Probe (lane t10): the regex literals of streaming-recovery.ts (lines 328, 336, 345) and of
// turn-model-step.ts (line 815), copied verbatim, over their edge cases: word boundaries on one
// side only (the alternation binds loosest), case, an underscore as a word character, Han.
const patterns: Record<string, RegExp> = {
  timeout: /\btimeout|timed out|stalled\b/i,
  network: /\bECONNRESET|EPIPE|ETIMEDOUT\b/i,
  transient: /\b(stream idle|stream stalled|timeout|timed out|ECONNRESET|EPIPE|ETIMEDOUT)\b/i,
  han: /\p{Script=Han}/u,
};
const inputs = [
  "Request TIMEOUT",
  "requesttimeout",
  "timeouts",
  "_timeout",
  "it timed out",
  "xtimed outx",
  "stalledx",
  "xstalled",
  "Stream Idle for 30s",
  "read ECONNRESET",
  "xECONNRESETx",
  "ECONNRESETx",
  "EPIPEx",
  "xepipe",
  "etimedout",
  "xETIMEDOUT",
  "ETIMEDOUTx",
  "",
  "汉字",
  "々",
  "ア",
  "가",
  "\u{20000}",
];
for (const input of inputs) {
  const row = Object.entries(patterns).map(([name, re]) => `${name}=${re.test(input) ? 1 : 0}`);
  console.log(JSON.stringify(input), row.join(" "));
}
