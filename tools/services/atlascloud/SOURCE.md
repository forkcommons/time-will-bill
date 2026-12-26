# Atlas Cloud (OpenAI Chat Completions format)

- Read: 2026-12-26.
- Docs:
  - `https://www.atlascloud.ai/docs/llms.txt`
  - `https://www.atlascloud.ai/docs/models/llm.md`
  - `https://www.atlascloud.ai/docs/errors.md`
  - `https://www.atlascloud.ai/docs/createChatCompletion.md` (operation `post /v1/chat/completions`)
- Base address: `https://api.atlascloud.ai`; chat path `/v1/chat/completions`.
- Auth: `Authorization: Bearer <API key>`.

## What we use

`POST /v1/chat/completions` with `model`, `messages`, `temperature` (0.0-2.0), `max_tokens`. The
docs' curl example uses the same fields. Reply is the OpenAI chat completion shape; we read
`choices[0].message.content`.

## Limits and error replies

- Error shapes: LLM and media endpoints return `{"error": {"message": ..., "type": ..., "code": ...}}`.
- Status codes from the errors page: 400 bad input, 401 bad key, 402 balance/quota, 403 forbidden,
  404 unknown model/route, 429 rate limit, 451 moderation/legal, 500/503/504 server errors.
- LLM and media endpoints do **not** return `X-RateLimit-*` or `Retry-After`; the docs say to back
  off on the client. The AI helper keeps the provider's status code; it does not retry by itself.
- Retryable statuses per docs: 429, 500, 503, 504. Not retryable: 400, 401, 402, 403, 404, 451.
- Streaming errors can arrive mid-stream; we do not stream.

## Doubts

- The docs list several wire formats (OpenAI, Anthropic Messages, Gemini); we use only the OpenAI
  Chat Completions format at `/v1/chat/completions`, as the old preset did.
