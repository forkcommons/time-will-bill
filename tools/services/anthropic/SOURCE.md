# Anthropic (OpenAI SDK compatibility layer)

- Read: 2026-12-26.
- Doc: `https://platform.claude.com/docs/en/cli-sdks-libraries/libraries/openai-sdk`
- Base address: `https://api.anthropic.com/v1/` in the doc examples. Our preset stores
  `https://api.anthropic.com` and appends `/v1/chat/completions`.
- Auth: `Authorization: Bearer <Anthropic API key>` (the compatibility table says `authorization`
  is fully supported).

## What we use

`POST /v1/chat/completions` with `model` (Claude model name), `messages`, `temperature` 0.2 and
`max_tokens`. System messages are hoisted by the provider. Reply `choices[0].message.content`.

## Limits and error replies

- The compatibility layer is for Chat Completions; the Responses API is not supported.
- `max_tokens` is fully supported. `temperature` is 0..1; values above 1 are capped. On Claude 4.7
  and later models a temperature below 1 returns 400 and the docs say to omit it. We still send 0.2
  as the old program did; a model that rejects it shows the provider's 400.
- Audio and file content parts are not supported (400). Prompt caching and `response_format:
  json_object` are not supported.
- Rate limits follow Anthropic's standard `/v1/messages` limits.

## Doubts

- The old program sent `anthropic-version: 2023-06-01` (for other Anthropic OpenAI-compatible
  gateways). The current compatibility doc does not list that header; we keep sending it only for
  the `anthropic` provider with a key, as the old program and the planning area do.
- The doc example base URL includes `/v1/`; our URL join avoids doubling `/v1`.
