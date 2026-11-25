# Lane q1 status

Where I am: porting the 100 header files; the 8 files that blocked name resolution of the crate are
done; continuing with layer 0. Crate does not type-check yet (q2's `zcode_task_types` /
`subagent_profile_parser` items still unresolved). TS source used:
/path/to/polybius-dev/Source_Examples/ZCodium (the brief's path ZCodium/ does not
exist; identical to ref/ZCodium-build/packages/shared/src, checked with diff -rq).

"unverified: not compiled" = written completely with tests, no resolution errors in `./x mine`,
but type checking / tests have not run because the crate does not compile yet.

## Header files (ported by q1)

- e2e_test_bridge.rs: unverified: not compiled
- handshake.rs: unverified: not compiled
- account_provider_state.rs: unverified: not compiled
- providers.rs: unverified: not compiled
- execution_output_preview.rs: unverified: not compiled
- output_style.rs: unverified: not compiled
- execution_state.rs: unverified: not compiled
- background_bash_output.rs: unverified: not compiled
- sqlite_migrations/backup_volumes.rs: unverified: not compiled
- api.rs: unverified: not compiled (adds `SharedError::Api` in errors.rs)
- log_format.rs: unverified: not compiled
- openrouter_attribution.rs: unverified: not compiled
- process_diagnostic.rs: unverified: not compiled
- service_authority.rs: unverified: not compiled
- launch_marks.rs: unverified: not compiled
- intranet_defaults.rs: unverified: not compiled
- provider_balance.rs: unverified: not compiled
- skill_sync.rs: unverified: not compiled
- markdown_artifact_images.rs: unverified: not compiled
- cloud_content.rs: unverified: not compiled
- shortcut_commands.rs: unverified: not compiled
- feedback_privacy.rs: unverified: not compiled
- source_server/compatibility.rs: unverified: not compiled (localeCompare pinned: lanes/q1/pin_compat.ts)
- channel_mention.rs: unverified: not compiled
- project_access_token_client.rs: unverified: not compiled
- remote_environment_key.rs: unverified: not compiled
- conversation_share_tool_presentation.rs: unverified: not compiled

## Files written by earlier lanes (now q1's)

- errors.rs: edited (variant `SharedError::Api`)
- index.rs: edited (explicit re-exports resolve three glob clashes, see REQUESTS.md)
