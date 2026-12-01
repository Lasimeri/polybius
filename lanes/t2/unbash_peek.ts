// Prints the syntax tree of unbash 4.0.1 for each argument (exploration helper).
// The getters of ArithmeticCommand (expression) and ArithmeticFor (initialize, test, update) are
// included; JSON.stringify alone leaves them out.
// Run: ./x js lanes/t2/unbash_peek.ts 'ls -la' 'toString'
const U = "/path/to/polybius-dev/ref/ZCodium-build/apps/zcode-cli/packages/core/node_modules/unbash/dist";
const { parse } = await import(`${U}/parser.js`);

export function replacer(this: unknown, _key: string, value: unknown): unknown {
  if (value && typeof value === "object") {
    const v = value as Record<string, unknown>;
    if (v.type === "ArithmeticCommand" && !Object.prototype.hasOwnProperty.call(v, "expression")) {
      return { type: v.type, pos: v.pos, end: v.end, body: v.body, expression: v.expression };
    }
    if (v.type === "ArithmeticFor" && !Object.prototype.hasOwnProperty.call(v, "initialize")) {
      return { type: v.type, pos: v.pos, end: v.end, body: v.body, initialize: v.initialize, test: v.test, update: v.update };
    }
  }
  return value;
}

for (const input of process.argv.slice(2)) {
  console.log(JSON.stringify(input));
  console.log(JSON.stringify(parse(input), replacer, 1));
}
