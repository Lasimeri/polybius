// Observes duplicate named groups (ES2025: allowed in different alternatives).
const cases = [
  ["(?<a>x)|(?<a>y)", "y"], ["(?<a>x)|(?<a>y)", "x"], ["(?<a>x)(?<a>y)", "xy"], ["(?:(?<a>x)|y)(?<a>z)", "xz"],
  ["(?<a>x)|(?<b>y)|(?<a>z)", "z"], ["(?:(?<a>x)|(?<a>y))(?<b>z)", "yz"], ["(?:(?<a>x)|(?<a>y))(?<a>z)", "yz"],
  ["(?<a>x(?<b>1))|(?<a>y(?<b>2))", "y2"], ["(?<a>x)|(?:(?<a>y)|(?<a>z))", "z"], ["(?:(?<a>x)|(?<b>y))|(?<a>z)", "z"],
  ["((?<a>x)|(?<a>y))((?<a>z)|(?<a>w))", "yw"],
];
for (const [pattern, text] of cases) {
  try {
    const m = new RegExp(pattern).exec(text);
    console.log(JSON.stringify(pattern), JSON.stringify(text), m ? JSON.stringify({ index: m.index, groups: [...m], named: m.groups }) : "null");
  } catch (e) {
    console.log(JSON.stringify(pattern), JSON.stringify(text), "ERR", e.message);
  }
}
