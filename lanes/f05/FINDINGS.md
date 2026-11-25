# Lane f05 findings: how ZCodium builds tool JSON Schemas

(Written by the coordinator from lane f05's final report; the lane's own Write of this file was refused by the harness.)

- The emitter is `toToolJsonSchema` in `apps/zcode-cli/packages/contracts/src/tools/json-schema.ts:23-33`: zod-to-json-schema 3.25.2 run on zod 3.25.76 (`contracts/package.json` pins `zod ^3.24.0`; the other packages pin zod 4.6.5).
- Call chain: `zodToJsonSchema(schema, {$refStrategy:"none", effectStrategy:"input", target:"jsonSchema7"})`, then `normalizeToolJsonSchema` (json-schema.ts:35-98), then `$schema` set to draft 2020-12 as the last key.
- Variants: `deferred-tool-call.ts:12` calls the library with defaults; `tool-search.ts:54` and `task-output.ts:36` override `required` after the call; `ask-user-question.ts:189` pushes `multiSelect` into the question item's `required`.
- The only `z.toJSONSchema` (zod 4 native) caller is `core/src/tool/handlers/reply-to-channel.ts:115`.
- Property order is JS object order (integer-like keys first). Wrappers (`optional`, `nullable`, `default`, `catch`, `transform`) copy descriptions. `startsWith`, `endsWith`, `includes` escape every character outside the library's alphabet (which lacks `W` and `w`). `z.literal(null)` is `{type:"object"}`. A shared schema becomes `$ref:"#/properties/a"` under `$refStrategy:"root"`.
- Observation harness: a Bun `onLoad` hook that rewrites `from "zod"` to the 3.25.76 copy (`lanes/f05/obs-tools.mjs`).

OPEN (coordinator): the CLI build script (`cli/scripts/build.mjs`, `readZodBuildVersion`) insists on one exact zod v4 version for the bundle. Which zod the shipped bundle really runs `toToolJsonSchema` on must be settled against the built reference (`ref/ZCodium-build/.../dist/zcode.cjs`): capture the `tools` array it sends to a mock provider and compare with `zc_schema::to_tool_json_schema`.
