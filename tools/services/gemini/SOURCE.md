# Gemini API (OpenAI compatibility)

- Read: 2026-12-26.
- Doc: `https://ai.google.dev/gemini-api/docs/openai`
- Base address: `https://generativelanguage.googleapis.com/v1beta/openai/`.
  Chat path: `/chat/completions`. Our preset base has no trailing slash so the URL is
  `.../v1beta/openai/chat/completions`.
- Auth: `Authorization: Bearer <Gemini API key>`.

## What we use

`POST /chat/completions` with `model`, `messages`, `temperature` 0.2, `max_tokens`. Reply
`choices[0].message.content`. REST example in the docs uses the same JSON body.

## Limits and error replies

- The OpenAI library support is in beta; some parameters are not supported. Unsupported reasoning
  levels return `400 INVALID_ARGUMENT` (documented for `reasoning_effort` values).
- Vision: the docs show base64 image parts for image understanding.
- Streaming is supported (`stream: true`); we do not stream.
- Error replies follow HTTP status codes (400 bad input, 401/403 key or permission, 429 quota).

## Doubts

- The docs page shows current model names that differ from the old default `gemini-2.0-flash`; we
  keep the old preset default and let the office type another model name.
