# LiteLLM (OpenAI-compatible proxy)

- Read: 2026-12-26.
- Docs:
  - `https://docs.litellm.ai/docs/providers/openai`
  - LiteLLM proxy quick start on the same page: `litellm --model ...` serves on
    `http://0.0.0.0:4000`; the OpenAI SDK is pointed at `base_url="http://host:4000"`.
- Doc example request: `POST http://host:4000/chat/completions` with `model` and `messages`
  (OpenAI client sends `/chat/completions` under the base URL; our URL join with base
  `http://host:4000` gives `/v1/chat/completions`, which is the OpenAI SDK path the proxy serves).
- Auth: proxy key when the proxy is protected (`Authorization: Bearer <key>`); optional in the doc.

## What we use

`POST {base_url}/v1/chat/completions` (or `/chat/completions` when the base already ends in `/v1`)
with `model`, `messages`, `temperature` 0.2, `max_tokens`. Reply
`choices[0].message.content`.

## Limits and error replies

- The proxy maps upstream errors to HTTP statuses; 401 invalid key, 429 rate limit,
  500/503 server errors (the LiteLLM docs list these troubleshooting pages).
- We do not stream. A proxy address is required.

## Doubts

- The old program called the `litellm` Python SDK with `drop_params: true` and let it read provider
  keys from environment variables (`OPENAI_API_KEY`, AWS credentials, ...). The new program has no
  loose environment variables and no Python runtime, so `litellm` here means an OpenAI-compatible
  LiteLLM proxy at the address the office enters; the model string is passed as typed (for example
  `openai/gpt-4o-mini`). `drop_params` is an SDK option and is not sent as an HTTP field.
- A proxy can be put on the same computer (`127.0.0.1:4000`); `core::http` then needs the office
  setting `allow_private_addresses` on.
