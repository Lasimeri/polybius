# Lane m1 (zc-aisdk): status

Resume point: read this file, then lanes/m1/API.md.

## Findings that shape the design (from the sources, 2026-11-25)

- Callers use `createOpenAICompatible` (kind openai-compatible: name, baseURL, apiKey, fetch,
  headers, includeUsage: true, supportsStructuredOutputs), `createOpenAI(...).responses` (kind
  openai) and `createAnthropic(...)` (kind anthropic). `createOpenAI(...).chat` is never used, so
  the openai_chat* slots stay empty.
- `@ai-sdk/openai-compatible` 2.0.60 resolves its OWN nested `@ai-sdk/provider-utils` 4.0.39 and
  `@ai-sdk/provider` 3.0.14 (node_modules/@ai-sdk/openai-compatible/node_modules), not the
  top-level 4.0.27 / 3.0.10. The compat path is ported from 4.0.39.
- Patch `patches/@ai-sdk__openai-compatible@2.0.60.patch`: video/* file part -> `video_url`
  (applied in the reference build, twice, identical, so one branch). Anthropic patch: video block.
- streamText/generateText options used: model, messages, tools, toolChoice, temperature, topP,
  topK, presencePenalty, frequencyPenalty, stopSequences, seed, output (Output.object, generate
  only), providerOptions, abortSignal, headers, allowSystemInMessages: true, maxRetries: 0,
  includeRawChunks (stream), experimental_include {requestBody, responseBody}. No stopWhen (one
  step), no callbacks, no onError (SDK default logs to console).
- Golden req-001 body keys after `stream_options` (thinking, enable_thinking, reasoning_effort,
  reasoning, max_completion_tokens) are added by the model-option-map fetch wrapper, not the SDK.

## Files

(updated as files are written)

## Probes

(updated as probes are written)
