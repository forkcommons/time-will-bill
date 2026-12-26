# Ollama (OpenAI compatibility)

- Read: 2026-12-26.
- Doc: `https://docs.ollama.com/api/openai-compatibility`
- Base address: `http://127.0.0.1:11434` (local server). Chat path: `/v1/chat/completions`.
- Auth: the OpenAI client wants an API key value, but Ollama ignores it; we send no `Authorization` header.

## What we use

`POST /v1/chat/completions` with `model`, `messages`, `temperature`, `max_tokens`. Reply
`choices[0].message.content`. Ollama supports a subset of the OpenAI API: text and image content
parts (`{"type":"image_url","image_url":{"url":"data:image/png;base64,..."}}`), streaming, JSON
mode. We do not stream.

## Limits and error replies

- It is a local server at `127.0.0.1`: `core::http` refuses private addresses unless the office
  setting `allow_private_addresses` is on. The AI settings page shows that switch with a plain
  explanation.
- Connection refused / timeout: `ai_unreachable` (502) or `ai_timeout` (504) in the AI helper.
- No documented rate limit or key scope for a local server.

## Doubts

- The docs say the API key is required by the OpenAI client but ignored by Ollama. Our old code and
  the new one send none for `ollama`; if a local proxy in front of Ollama needs one, use
  `openai_compatible` instead.
