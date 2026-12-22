# Lane t21, run 1: the project level of ruling R-ROOT-1

The names are defined once in `crates/zc-shared/src/project_names.rs` (macros
`project_dir_name!`, `original_project_dir_name!`, `project_config_file_name!`,
`original_project_config_file_name!`; constants; helpers `read_dir_names`,
`read_dir_names_with_home`, `read_config_file_names`, `candidates`, `first_existing`,
`first_existing_config_file`, `listed_directories`, `write_path`, `write_config_file`,
`port_path`, `seed_from_original`, `seed_dir_from_original`, `is_home_directory`).
The home-level `.zcode` (official client) got its own macro `legacy_data_root_dir_name!` in
`data_root.rs`. Rule test `crates/zc-shared/tests/data_root_names.rs`: rule 5 added.

Rules: R1f = single file, polybius first; R1d = listed directory, union, polybius replaces
same name; R2w = writes only to polybius names; R3 = write of an original-only file seeds the
polybius file; R-ROOT-2 = no fallback in the home directory (applied in every helper).

## Survey of production sites

| site | what is read or written | rule | state |
|---|---|---|---|
| zc-shared/src/workspace_hook_config.rs `build_workspace_hook_candidate_paths` | per directory (git root down to cwd): top config file and project-dir `config.json` (hooks, MCP, all project config) | R1f per slot (`polybius.json` else `zcode.json`; `.polybius/config.json` else `.zcode/config.json`) | done |
| zc-shared/src/workspace_hook_config.rs `create_workspace_hook_source_input` | base dir, config file kind, editable | both names; editable = cwd's `.polybius/config.json` or `.zcode/config.json` | done |
| zc-shared/src/workspace_hook_config.rs `WorkspaceHookConfigFileKind` | serialized kind in trust records and snapshots | values kept (`zcode.json`, `.zcode/config.json`, `explicit`), added `polybius.json`, `.polybius/config.json` (manual serde) | done |
| zc-shared/src/workspace_hook_mutation.rs toggle | writes a hook's `enabled` | R2w + R3: read the source, write `port_path(source)` | done |
| zc-contracts/src/hooks/workspace_hook_trust.rs snapshot schema | enum of config file kinds | built from `WorkspaceHookConfigFileKind::ALL` | done |
| zc-adapters/src/config/project_config_adapter.rs `get_project_config_base_dir` | base dir of a project file | both dir names | done |
| zc-adapters/src/config/config_factory.rs | loads project files through the discovery above | inherits R1f | done (no change needed) |
| polybius/src/chat_config.rs `save_locale` | `/locale` writes `ui.locale` | R2w + R3 (seed `polybius.json` / `.polybius/config.json` from the original's file, then change) | done |
| polybius/src/chat_mcp.rs | project MCP servers from the loaded config | inherits R1f | done (no change needed) |
| polybius/src/chat_store.rs | workspace server approvals (no project name) | none | no change needed |
| zc-adapters/src/commands/roots.rs | `.zcode/commands` per project dir | R1d (`.polybius/commands` same priority, before, only when it exists; first name wins in discovery) | done |
| zc-adapters/src/skills/roots.rs + skills/index.rs | `.zcode/skills` per project dir | R1d (same priority, before, only when it exists; `discover_skills` drops a `.zcode` skill whose name a sibling `.polybius` skill has) | done |
| zc-core/src/subagent/profile.rs | `.zcode/agents` of cwd and added dirs | R1d (`.polybius/agents` then `.zcode/agents`; same-named `.zcode` profile dropped) | done |
| zc-core/src/subagent/persistent_memory.rs | agent memory root `.zcode/agent-memory[-local]/<agent>` | R2w root `.polybius/...`; R3 for a directory: original root copied once when the polybius root is missing | done |
| zc-core/src/runtime/helpers/plan_file_continuity.rs | approved plan file | R2w write path `.polybius/plans`; read path R1f | done |
| zc-core/src/memory/memory_file_path.rs | sensitive path segments | both names | done |
| zc-contracts/src/tools/saved_workflow.rs | `SAVED_WORKFLOW_PROJECT_DIR`, `WORKFLOW_DRAFTS_DIR` | write names `.polybius/...`; `ORIGINAL_*` constants for reads | done |
| zc-core/src/tool/handlers/saved_workflows/store.rs | saved workflow roots, exists, shadowing | R1d (project scope: `.polybius/workflows` then `.zcode/workflows`; first wins) + R2w | done |
| zc-core/src/tool/handlers/workflow_drafts.rs | draft writes | R2w (via the constant) | done |
| zc-core/src/permission/workflow_draft_path.rs | pre-approved draft writes | both names | done |
| zc-core/src/tool/handlers/list_saved_workflows.rs, save_workflow.rs, fill_workflow_hole.rs | texts and paths via the constants | R2w | done |
| zc-core/src/tool/handlers/agent.rs | tool description text | original's text kept byte for byte (golden definitions, request pins in chat_tools.rs / agent_loop.rs), name from `original_project_dir_name!` | done |
| zc-contracts/src/tools/workflow.rs | tool schema description text | same as agent.rs | done |
| zc-shared/src/zcode_agent_runtime.rs | home-level `.zcode/cli` (official client) | not project level; built from `legacy_data_root_dir_name!` | done |
| zc-core/src/hooks/*.rs | use the kinds and sources above | inherit | no change needed |

## Tests

- project_names unit tests (first existing, union order, home rule, port_path, seeding).
- rule test rule 5 (21 lines broke it before the sweep, 0 after).
- skills: `a_polybius_skill_replaces_the_same_named_zcode_skill`.
- hook toggle: the original's `.zcode/config.json` keeps its bytes, the change is in
  `.polybius/config.json`.
- runtime_screen: `a_projects_names_are_read_polybius_first_and_written_polybius_only_on_both_paths`.
- Rows of the original that name a write path are compared after `port_path` / constant mapping.

## Gates (run 1, end)

- `./x mine`: whole build: 0 errors and 0 warnings in all files.
- `./x clippy-mine`: no clippy findings in lane t21's files. `./x fmt-mine`: exit 0.
- `./x test --workspace --no-fail-fast`: 48 binaries (75 result lines incl. doc tests),
  4200 passed, 0 failed.

## Open

- Path B (`--runtime`) passes no project agent profiles to its runtime
  (`crates/polybius/src/chat_runtime.rs:974`, `subagent_profiles: None`, not a t21 file).
- Ledger row for `crates/zc-shared/src/project_names.rs` (coordinator file).
