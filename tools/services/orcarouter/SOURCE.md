# OrcaRouter API

- Read: 2026-12-26.
- Docs:
  - `https://docs.orcarouter.ai/introduction`
  - `https://docs.orcarouter.ai/openapi.yaml` (OpenAPI 3.1, API version `2026.04`, server
    `https://api.orcarouter.ai/v1`)
- Auth: `Authorization: Bearer sk-orca-...` (security scheme `bearerAuth`).

## What we use

`POST /chat/completions` (full URL `https://api.orcarouter.ai/v1/chat/completions`) with `model`
(provider-prefixed or `orcarouter/auto`), `messages`, `temperature` 0.2, `max_tokens`. Reply is the
OpenAI `ChatCompletionResponse` shape; we read `choices[0].message.content`.

## Limits and error replies

- Documented responses of `/chat/completions`: 200 (JSON or SSE), 400 `BadRequest`, 401
  `Unauthorized`, 402 `InsufficientQuota`, 429 `RateLimited`, 502 `UpstreamError`.
- `temperature` is 0..2, `max_tokens` is an integer >= 1 in the request schema.
- The OpenAPI defines a `X-OrcaRouter-Include-Cost` request header; we do not ask for cost.

## Doubts

- The old program sent `x-routing-strategy: cost|quality|balanced` for OrcaRouter, and the AI
  settings page still has that choice. The current OpenAPI does not mention that header (it
  documents fallback `extra_body.models` instead). We keep sending the header as the old program
  did so the setting keeps its effect; the stand-in accepts it for this provider only.
- The old default model `auto` is documented as the named router `orcarouter/auto`; we keep the
  old default and let the office type any model name.
