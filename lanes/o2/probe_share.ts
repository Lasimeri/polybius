// Lane o2: pins conversation-share-content.ts behaviour for the Rust tests.
import {
  conversationShareContentBlockSchema,
  decodeConversationShareContentBlocks,
  shareWorkflowRunSchema,
  supportsConversationShareContent,
} from "/path/to/polybius-dev/ZCodium/packages/shared/src/conversation-share-content.ts";

const block = {
  id: "share-content-1",
  type: "workflow",
  version: 1,
  product_turn_id: "share-product-turn-1",
  fallback_row_id: 3,
  captured_at: 1,
  resource_ids: [],
  payload: { name: "n", completion: true, artifacts: [] },
};
const ok = (v: unknown) => conversationShareContentBlockSchema.safeParse(v).success;
const run = {
  truncated: true,
  lastEventSequence: 4,
  nodes: [{ phaseName: "P", ordinal: 0, siteId: "a", phase: "settled" }],
  actors: [{ status: "completed", ordinal: 0, siteId: "a" }],
  status: "completed",
  usage: { nodesUsed: 1, spentTokens: 2 },
  phases: [{ name: "P", rounds: 1 }],
};
console.log("run order", JSON.stringify(shareWorkflowRunSchema.parse(run)));
console.log("plain", ok(block));
const board = (item: unknown) => ({
  ...block,
  payload: {
    ...block.payload,
    artifacts: [{ id: "b", title: "t", kind: "board", version: 1, items: [{ sequence: 1, siteId: "r", ordinal: 1, item }] }],
  },
});
const deep = (n: number): unknown => (n === 0 ? 1 : [deep(n - 1)]);
console.log("depth16", ok(board(deep(15))), "depth17", ok(board(deep(16))));
console.log("long-s", ok(board("javaſcript:x")), "upper", ok(board("DATA:x")), "mid", ok(board("x file:y")));
console.log("proto", ok(board({ constructor: 1 })), "nan-like", ok(board({ a: 1.5 })));
console.log("bytes", ok(board("中".repeat(10000))), ok(board("中".repeat(11000))));
const tool = {
  ...block,
  type: "tool-presentation",
  payload: { tool_name: "Read", images: [] },
};
console.log("tool", JSON.stringify(conversationShareContentBlockSchema.safeParse(tool).error?.issues?.map((i) => i.message)));
console.log("decode", decodeConversationShareContentBlocks([block, { ...block, version: 99 }, 3]).length);
console.log(
  "supports",
  supportsConversationShareContent({}),
  supportsConversationShareContent({ content_block_versions: { workflow: 2 } }, "workflow", 2),
  supportsConversationShareContent({ content_block_versions: { workflow: 1 } }, "workflow", 2),
);
