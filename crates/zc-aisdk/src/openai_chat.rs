//! `openai_chat`: unused slot. ZCodium never calls `createOpenAI(...).chat` (its `openai` kind uses `.responses`; chat completions go through `compat_chat.rs`); see lanes/m1/API.md.
