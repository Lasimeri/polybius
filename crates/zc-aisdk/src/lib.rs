//! `zc-aisdk`: hand-written replacement of the part of the Vercel AI SDK that ZCodium uses
//! (`ai` 6.0.193, `@ai-sdk/anthropic` 3.0.81, `@ai-sdk/openai` 3.0.65,
//! `@ai-sdk/openai-compatible` 2.0.60): request building, stream parsing and the text loop.

pub mod anthropic_messages;
pub mod anthropic_prompt;
pub mod anthropic_provider;
pub mod anthropic_stream;
pub mod anthropic_tools;
pub mod compat_chat;
pub mod compat_prompt;
pub mod compat_provider;
pub mod compat_stream;
pub mod error;
pub mod fetch;
pub mod generate_text;
pub mod http;
pub mod openai_chat;
pub mod openai_chat_prompt;
pub mod openai_chat_stream;
pub mod openai_provider;
pub mod openai_responses;
pub mod openai_responses_prompt;
pub mod openai_responses_stream;
pub mod output;
pub mod prompt;
pub mod retry;
pub mod stream_text;
pub mod tools;
pub mod types;
pub mod usage;
pub mod util;
