// What real node answers for the names that core/src/tool/provider-visible-order.ts sorts.
// The names come out of the original's own source, the order out of the original's own function.
// Run once, with /usr/bin/node (HOME set to the scratch home): it writes provider_order_probe.out.
//   {"kind":"signs","left":NAME,"signs":[..]}  the sign of left.localeCompare(right) for every
//                                              name of the set as right, in the order of the set
//   {"kind":"order","name":CASE,"input":[..],"output":[..]}  names in, names out
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const source = new URL(
  "../../../Source_Examples/ZCodium/apps/zcode-cli/packages/core/src/tool/provider-visible-order.ts",
  import.meta.url,
);
const { orderProviderVisibleToolContracts } = await import(source.href);
const text = readFileSync(source, "utf-8");
const names = [...text.slice(0, text.indexOf("]);")).matchAll(/"([^"]+)"/g)].map((hit) => hit[1]);

const rows = names.map((left) => ({
  kind: "signs",
  left,
  signs: names.map((right) => Math.sign(left.localeCompare(right))),
}));
const order = (name, input) => {
  const output = orderProviderVisibleToolContracts(input.map((tool) => ({ name: tool })));
  rows.push({ kind: "order", name, input, output: output.map((tool) => tool.name) });
};
const backwards = [...names].reverse();
order("backwards", backwards);
// Every second name first, so that no run of neighbours survives.
order("every-second", [
  ...backwards.filter((_, index) => index % 2 === 1),
  ...backwards.filter((_, index) => index % 2 === 0),
]);
order("with-local-names", ["zeta", "Write", "agent", "Bash", "Zeta", "write", "Agent", "mcp__a__b"]);
order("a-name-twice", ["Write", "Agent", "Write", "Bash"]);
order("nothing", []);

const record = fileURLToPath(new URL("provider_order_probe.out", import.meta.url));
writeFileSync(record, rows.map((row) => JSON.stringify(row) + "\n").join(""));
console.log(`${names.length} names, ${rows.length} rows`);
