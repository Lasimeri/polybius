//! Port of `apps/zcode-cli/packages/dynamic-workflow/src/projections.ts` (110 lines): the
//! browser-safe projection barrel `@zcode/dynamic-workflow/projections`.
//!
//! Not ported, by docs/PORTING.md section 7: every item this barrel re-exports is part of the
//! JavaScript workflow analyzer (the `AnalysisCore` types and its JSON codec, the site, causality,
//! control-flow, handoff and actor graph projections, their reducers, Mermaid and text
//! serializers, the facade `.d.ts` texts and the artifact registry). The analyzer stays
//! JavaScript under bun, and no Rust code consumes these projections (the only TypeScript
//! consumers are the browser GUI bundles). The journal and run types the Rust host needs live in
//! `index.rs`.
