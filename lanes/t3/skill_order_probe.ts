// Lane t3: the order `localeCompare` gives skill names (adapters/src/skills/index.ts sorts the
// discovery by `a.name.localeCompare(b.name)`, core/src/context/sections/skills.ts the listing by
// the display name). Prints the printable ASCII characters in collation order, grouped where
// they compare equal at the first level, and the order of a set of names with the characters
// skill names carry. Pinned in crates/zc-adapters/src/skills/index.rs and
// crates/zc-core/src/context/sections/skills.rs.
// Run: ./x js lanes/t3/skill_order_probe.ts
const ascii: string[] = [];
for (let code = 0x20; code < 0x7f; code += 1) ascii.push(String.fromCharCode(code));
const sorted = [...ascii].sort((a, b) => a.localeCompare(b));
console.log("ascii\t" + JSON.stringify(sorted.join("")));
const primary = new Intl.Collator(undefined, { sensitivity: "base" });
const groups: string[][] = [];
for (const character of sorted) {
  const last = groups[groups.length - 1];
  if (last && primary.compare(last[0] ?? "", character) === 0) last.push(character);
  else groups.push([character]);
}
console.log("groups\t" + JSON.stringify(groups.map((group) => group.join(""))));
const E_ACUTE = String.fromCodePoint(0xe9);
const names = ["a-b", "a_b", "a:b", "a.b", "a b", "a1", "ab", "aB", "Ab", "AB", "a", "A", "a-", "a--b", "a-B", "a_", "b", "B-a", "b-a", "zcode-guide:x", "plugin-creator:y", "x/y", "x~y", "a+b", "a@b", "a#b", "a$b", "a'b", "a(b", "a!b", "a?b", "a,b", "a;b", "a\"b", "a&b", "a*b", "a=b", "a%b", "a^b", "a|b", "a\\b", "a`b", "a<b", "a>b", "a[b", "a{b", "a0", "a9", "a10", "a2", E_ACUTE, "e", "f", `${E_ACUTE}a`, "eb"];
console.log("names\t" + JSON.stringify([...names].sort((a, b) => a.localeCompare(b))));
const pairs: [string, string][] = [["ab", "aB"], ["aB", "Ab"], ["Ab", "AB"], ["a-b", "a-B"], ["a-B", "ab"], ["aB-", "ab-"], ["Ab", "ab-"]];
console.log("pairs\t" + JSON.stringify(pairs.map(([a, b]) => [a, b, a.localeCompare(b)])));
