// Lane f05 observation script: zod 4.6.5 z.toJSONSchema, the emitter used by exactly one
// ZCodium caller (apps/zcode-cli/packages/core/src/tool/handlers/reply-to-channel.ts:115, which
// passes channelReplyResultSchema from packages/shared/src/channel-mention.ts, a zod 4 schema).
// The schema below is a verbatim copy of channelReplyResultSchema and what it needs.
//
// usage: ./x js lanes/f05/obs-native.mjs

import { z } from "zod";

const channelDeliveryResultSchema = z
  .object({
    status: z.enum(["sent", "failed", "unknown", "invalidated"]),
    deliveryId: z.string(),
    providerMessageId: z.string().optional(),
    error: z.string().optional(),
  })
  .strict();
const channelMentionClarificationSchema = z
  .object({
    status: z.literal("needs_clarification"),
    unresolved: z
      .array(
        z
          .object({
            name: z.string().max(200),
            reason: z.enum(["ambiguous", "not_found", "unavailable", "selection_expired"]),
            candidates: z
              .array(
                z
                  .object({
                    ref: z.string().max(200),
                    name: z.string().max(200),
                    label: z.string().max(250),
                    kind: z.enum(["user", "bot", "unknown"]),
                  })
                  .strict(),
              )
              .max(10),
            truncated: z.boolean(),
          })
          .strict(),
      )
      .min(1)
      .max(50),
  })
  .strict();
const channelReplyResultSchema = z.union([
  channelDeliveryResultSchema,
  channelMentionClarificationSchema,
]);

console.log("zod version marker:", typeof z.toJSONSchema);
console.log(JSON.stringify(z.toJSONSchema(channelReplyResultSchema)));

// Small probes of what zod 4 does for the combinators the native emitter has to cover.
const probes = {
  plainObject: z.object({ a: z.string(), b: z.number().optional() }),
  strictObject: z.object({ a: z.string() }).strict(),
  looseObject: z.object({ a: z.string() }).passthrough(),
  describe: z.object({ a: z.string().describe("A text"), b: z.boolean().default(true) }).strict(),
  nullable: z.object({ a: z.string().nullable(), b: z.number().int().nullable().optional() }).strict(),
  ints: z.object({ a: z.number().int(), b: z.number().int().min(1).max(5), c: z.number().positive(), d: z.number().nonnegative() }).strict(),
  strings: z.object({ a: z.string().min(1).max(5), b: z.string().regex(/^a+$/u), c: z.string().url(), d: z.string().email(), e: z.string().uuid(), f: z.string().datetime() }).strict(),
  arrays: z.object({ a: z.array(z.string()).min(1).max(3), b: z.array(z.number()).nonempty() }).strict(),
  records: z.object({ a: z.record(z.string(), z.number()), b: z.record(z.string(), z.unknown()) }).strict(),
  literals: z.object({ a: z.literal("x"), b: z.literal(3), c: z.literal(true), d: z.literal(null) }).strict(),
  enums: z.object({ a: z.enum(["a", "b"]) }).strict(),
  unions: z.object({ a: z.union([z.string(), z.number()]), b: z.union([z.literal("a"), z.literal("b")]) }).strict(),
  tuple: z.object({ a: z.tuple([z.string(), z.number()]) }).strict(),
  unknownAny: z.object({ a: z.unknown(), b: z.any() }).strict(),
  dateString: z.object({ a: z.iso.datetime() }).strict(),
  catchall: z.object({ a: z.string() }).catchall(z.number()),
  intersection: z.intersection(z.object({ a: z.string() }), z.object({ b: z.number() })),
  readonly: z.object({ a: z.string().readonly() }).strict(),
  catchv: z.object({ a: z.string().catch("x") }).strict(),
};
for (const [name, schema] of Object.entries(probes)) {
  try {
    console.log(name, JSON.stringify(z.toJSONSchema(schema)));
  } catch (error) {
    console.log(name, "THROWS", error.message);
  }
}
