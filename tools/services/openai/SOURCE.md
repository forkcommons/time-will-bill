# OpenAI Chat Completions

- Read: 2026-12-26.
- Doc: `https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create`
- Also covers the settings provider `openai_compatible` (and the old name `custom`), which uses the
  same path `/v1/chat/completions` on the address the office types.
- Base address: `https://api.openai.com`; chat path: `/v1/chat/completions`.
- Auth: `Authorization: Bearer <API key>` on every call.

## What we use

`POST /v1/chat/completions` with `model`, `messages` (array of `{role, content}`; string content or,
for a receipt picture, an array with `{"type":"text","text":...}` and
`{"type":"image_url","image_url":{"url":"data:image/png;base64,..."}}`), `temperature` (0.2) and
`max_tokens`. Reply `choices[0].message.content`. Errors have the shape
`{"error":{"message":...,"type":...,"code":...}}`.

## Limits and error replies

- Status codes: 400 bad input, 401 bad key, 403 forbidden, 404 unknown model/route, 429 rate limit
  (may carry `Retry-After`), 5xx server error. The AI helper keeps the provider status code and uses
  the code `ai_provider_error`.
- `max_tokens` is deprecated in the current reference; newer reasoning models reject it and ask for
  `max_completion_tokens`. The old program sent `max_tokens`; we keep it (a user can choose a model
  that accepts it).
- Image input uses `image_url` with a data URL; PDF input is not accepted by this door, the screen
  asks for a picture or pasted text.

## Doubts

- Old preset `openai_compatible` had an empty base address; we require the office to type one.
