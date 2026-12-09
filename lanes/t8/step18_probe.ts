// Lane t8, fourth brief addendum: the inputs `locale_compare` of tool/search/exposure.rs is
// pinned on (String.prototype.localeCompare with the runtime's default locale).
// Run (working directory lanes/t8/scratch): ../../../x js <absolute path of this file>
const names = ["mcp__b", "Read", "read", "_x", "a1", "a_b", "aB", "ab", "Ab", "9z", "-x", "mcp__A__x", "Bash", "bash2", "glob", "a-b", "a.b", "a", "A", "Glob", "10", "9"];
console.log(`sorted\t${JSON.stringify([...names].sort((a, b) => a.localeCompare(b)))}`);
const punct = [];
for (let c = 0x21; c < 0x7f; c++) { const s = String.fromCharCode(c); if (!/[0-9A-Za-z]/.test(s)) punct.push(s); }
console.log(`punct\t${JSON.stringify(punct.sort((a, b) => a.localeCompare(b)).join(""))}`);
console.log(`ties\t${JSON.stringify(punct.filter((a, i) => i > 0 && a.localeCompare(punct[i - 1]) === 0))}`);
console.log(`locale\t${JSON.stringify(Intl.DateTimeFormat().resolvedOptions().locale)}`);
