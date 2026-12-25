# Files of the original without a ledger row, and what each holds up

Made at commit 12d1c39 by lanes/t24/tools/norow10.c (command in lanes/t24/STATUS.md). The table: lanes/t24/NOROW-HOLDS.tsv. This page judges nothing: it gives numbers for a decision.

MOST LINES FREED by one row alone (paths without a ban word): packages/rpc/src/channels.shared.ts (495 lines), packages/zcode-cua/pip-session.js (355 lines), packages/zcode-cua/broker-server.js (53 lines).
MOST LINES HELD UP (waiting on it, not freed by it alone): packages/zcode-cua/pip-session.js (17527 lines), packages/zcode-cua/broker.js (11101 lines), packages/zcode-cua/broker-server.js (10548 lines).

## The three rows that would free the most lines (paths without a ban word)

"Free" here: service skeletons whose ONLY file without a row, direct or through other skeletons, is this one; its row removes their last wait of this kind (they may still wait on skeletons or modules).

| file | own lines | files freed | lines freed | files held up | lines held up |
|---|---|---|---|---|---|
| packages/rpc/src/channels.shared.ts | 67 | 4 | 495 | 7 | 4220 |
| packages/zcode-cua/pip-session.js | 1 | 2 | 355 | 9 | 17527 |
| packages/zcode-cua/broker-server.js | 197 | 1 | 53 | 8 | 10548 |

## Sums

- Files without a row that a service skeleton imports: 42; with a ban word in the path: 25; imported by a ledger file flagged zai?: 33.
- Service skeletons: 414, 103976 lines. Of them 27, 30926 lines, reach at least one of these files (direct or through skeletons).
- lanes/t25/proposed-rows-norow.tsv: 45 paths found in it, 6 of them have a row now, 0 are not imported by any service skeleton, 39 are in this table; 3 files of this table are not in it.
- Held up = direct + indirect service skeletons. One skeleton that reaches several files counts in each row, so the columns do not add up.

## All, by lines held up, files without a ban word first

| rank | file | lines | direct | indirect | held lines | freed lines | ban word | zai? importers | own no-row imports |
|---|---|---|---|---|---|---|---|---|---|
| 1 | packages/zcode-cua/pip-session.js | 1 | 4 | 5 | 17527 | 355 | - | 0 | 0 |
| 2 | packages/zcode-cua/broker.js | 96 | 6 | 4 | 11101 | 51 | - | 1 | 0 |
| 3 | packages/zcode-cua/broker-server.js | 197 | 6 | 2 | 10548 | 53 | - | 1 | 2 |
| 4 | packages/zcode-cua/broker-ports.js | 7 | 4 | 3 | 10305 | 0 | - | 1 | 0 |
| 5 | packages/zcode-cua/pip-session-node.js | 10 | 1 | 4 | 9992 | 0 | - | 0 | 0 |
| 6 | packages/zcode-cua/broker-helper-constants.js | 5 | 2 | 3 | 9750 | 0 | - | 1 | 0 |
| 7 | packages/rpc/src/network-telemetry-middleware.ts | 148 | 1 | 1 | 9106 | 0 | - | 0 | 1 |
| 8 | packages/rpc/src/channels.shared.ts | 67 | 6 | 1 | 4220 | 495 | - | 1 | 0 |
| 9 | packages/shared/src/workspaceFileEntriesCodec.ts | 82 | 2 | 1 | 3944 | 0 | - | 0 | 0 |
| 10 | packages/shared/src/workspaceFileSearch.ts | 272 | 2 | 1 | 3944 | 0 | - | 0 | 0 |
| 11 | packages/services/src/usage-stats/usageStats.ts | 43 | 3 | 0 | 3804 | 0 | - | 1 | 0 |
| 12 | packages/rpc/src/proxy-channel.ts | 213 | 1 | 2 | 3725 | 0 | - | 0 | 1 |
| 13 | packages/services/src/usage-stats/providers/providerBalanceTargetResolver.ts | 30 | 1 | 0 | 3261 | 0 | - | 1 | 1 |
| 14 | packages/services/src/usage-stats/usageStatsService.ts | 192 | 1 | 0 | 3261 | 0 | - | 1 | 4 |
| 15 | packages/zcode-cua/broker-helper-health.js | 1 | 1 | 0 | 3261 | 0 | - | 1 | 1 |
| 16 | packages/services/src/window-project-directory/contract.ts | 27 | 2 | 0 | 543 | 0 | - | 0 | 0 |
| 17 | packages/services/src/window-project-directory/index.ts | 15 | 1 | 0 | 416 | 0 | - | 0 | 1 |
| 18 | packages/services/src/bots/feishuChannelRuntime.ts | 347 | 1 | 1 | 13152 | 0 | feishu | 1 | 1 |
| 19 | packages/services/src/bots/providers/feishuAppRegistration.ts | 195 | 1 | 1 | 13152 | 0 | feishu | 1 | 0 |
| 20 | packages/services/src/bots/providers/feishuProvider.ts | 2911 | 1 | 1 | 13152 | 0 | feishu | 1 | 1 |
| 21 | packages/services/src/bots/providers/weixinProvider.ts | 756 | 1 | 1 | 13152 | 0 | weixin | 1 | 0 |
| 22 | packages/services/src/bots/providers/weixinRegistration.ts | 200 | 1 | 1 | 13152 | 0 | weixin | 1 | 1 |
| 23 | packages/services/src/bots/weixinChannelRuntime.ts | 330 | 1 | 1 | 13152 | 0 | weixin | 1 | 1 |
| 24 | packages/services/src/coding-plan-subscription/codingPlanSubscription.ts | 130 | 4 | 0 | 10568 | 0 | codingPlan+coding-plan | 1 | 0 |
| 25 | packages/services/src/official-mcp/officialMcpIssuanceAudit.ts | 22 | 1 | 1 | 10025 | 0 | official-mcp | 0 | 0 |
| 26 | packages/services/src/bigmodel/codingPlanEntitlement.ts | 139 | 1 | 2 | 4190 | 0 | bigmodel+codingPlan | 1 | 1 |
| 27 | packages/services/src/bigmodel/teamPlanApiKey.ts | 191 | 1 | 2 | 4190 | 0 | bigmodel | 1 | 0 |
| 28 | packages/services/src/coding-plan-subscription/bigmodelCodingPlanSubscriptionProvider.ts | 1570 | 1 | 2 | 4190 | 0 | bigmodel+codingPlan+coding-plan | 1 | 2 |
| 29 | packages/services/src/model-provider/bigmodelStartPlanZcodeJwt.ts | 27 | 1 | 2 | 4190 | 0 | bigmodel | 1 | 0 |
| 30 | packages/services/src/model-provider/zaiStartPlanBilling.ts | 192 | 1 | 2 | 4190 | 0 | zai | 1 | 0 |
| 31 | packages/services/src/oauth/oauth.ts | 80 | 4 | 0 | 4083 | 279 | oauth | 1 | 0 |
| 32 | packages/services/src/conversation-share/conversationShare.ts | 494 | 3 | 0 | 3804 | 0 | conversation-share | 1 | 1 |
| 33 | packages/services/src/coding-plan-subscription/codingPlanSubscriptionService.ts | 89 | 1 | 0 | 3261 | 0 | codingPlan+coding-plan | 1 | 3 |
| 34 | packages/services/src/conversation-share/conversationShareArtifactSource.ts | 332 | 1 | 0 | 3261 | 0 | conversation-share | 1 | 1 |
| 35 | packages/services/src/conversation-share/conversationShareConnectionScope.ts | 141 | 1 | 0 | 3261 | 0 | conversation-share | 1 | 2 |
| 36 | packages/services/src/conversation-share/conversationShareHttpClient.ts | 583 | 1 | 0 | 3261 | 0 | conversation-share | 1 | 1 |
| 37 | packages/services/src/conversation-share/conversationShareService.ts | 2591 | 1 | 0 | 3261 | 0 | conversation-share | 1 | 9 |
| 38 | packages/services/src/oauth/oauthProviderLogout.ts | 49 | 1 | 0 | 3261 | 0 | oauth | 1 | 0 |
| 39 | packages/services/src/oauth/oauthService.ts | 1270 | 1 | 0 | 3261 | 0 | oauth | 1 | 9 |
| 40 | packages/services/src/oauth/oauthUnauthorizedRequest.ts | 136 | 1 | 0 | 3261 | 0 | oauth | 1 | 2 |
| 41 | packages/services/src/oauth/repo/oauthCredentialRepo.ts | 471 | 1 | 0 | 3261 | 0 | oauth | 1 | 0 |
| 42 | packages/services/src/official-mcp/officialMcpCredentials.ts | 472 | 1 | 0 | 3261 | 0 | official-mcp | 1 | 0 |

## Rules of the tool

- Imports: the tool's own resolver, followed through re-exports to the file that declares the name; type imports count. An index file that only re-exports therefore does not appear.
- Indirect: a service skeleton that reaches the file over a chain of skeletons of any crate; a ported file ends a chain.
- Ban word: substring of the path, letter case ignored, of: bigmodel, zai, feishu, lark, weixin, codingPlan, coding-plan, conversation-share, oauth, official-mcp. It is a fact of the path and no statement that the file is banned.
- zai? importers: ledger files of any crate that import the file and carry the flag zai? in the ledger.
