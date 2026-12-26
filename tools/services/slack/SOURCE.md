# Slack attendance connector (Slack Web API and request signing)

- Read: 2026-12-26.
- Docs:
  - Verifying requests from Slack (`X-Slack-Signature`, `X-Slack-Request-Timestamp`):
    `https://docs.slack.dev/authentication/verifying-requests-from-slack/`
  - `auth.test`: `https://docs.slack.dev/reference/methods/auth.test`
  - `users.info`: `https://docs.slack.dev/reference/methods/users.info`
  - `chat.postMessage`: `https://docs.slack.dev/reference/methods/chat.postMessage`
  - Implementing slash commands (request form and JSON reply):
    `https://docs.slack.dev/interactivity/implementing-slash-commands/`
- API version: Slack Web API (base `https://slack.com/api/`); request signing version `v0`. The docs
  do not publish a dated API version number for these methods.
- Auth: bot token in `Authorization: Bearer <token>`. Scopes used by the methods: `users:read` and
  `users:read.email` for the e-mail lookup by `users.info`; `chat:write` for `chat.postMessage`.
  `auth.test` needs no scope. No OAuth flow: the administrator pastes a bot token and the app's
  signing secret (old `SlackAttendanceConnector`).
- Our calls:
  1. Incoming slash command `POST /api/integrations/slack/attendance` —
     `application/x-www-form-urlencoded` with `command`, `user_id`, `channel_id`, `team_id`, `text`.
     Check `X-Slack-Signature` = `v0=` + lowercase hex HMAC-SHA256(secret, `v0:{timestamp}:{raw
     body}`), and refuse a timestamp more than five minutes from now.
     Reply HTTP 200 with JSON `{"response_type": "in_channel"|"ephemeral", "text": "..."}`.
  2. `GET https://slack.com/api/users.info?user=<slack_user_id>` with the bot token: reads
     `ok` and `user.profile.email`. Used only when no user has that `slack_user_id`.
  3. `POST https://slack.com/api/chat.postMessage` with JSON body `{"channel": ..., "text": ...}`:
     the test message of the admin settings card.
  4. `POST https://slack.com/api/auth.test` (kept in the crate as `auth_test`): checks the token,
     reads `ok` and `user`.

## Limits and error replies (from the docs)

- Request signing: the raw request body must be used before parsing; use a constant-time compare;
  reject a timestamp whose absolute difference from now is more than `60 * 5` seconds. The docs do
  not name an HTTP status for a bad signature; our route answers 401
  `{"ok": false, "error": "Invalid signature"}` (the old program did the same).
- Slash commands: acknowledge within 3000 ms. Errors still use HTTP 200 with an ephemeral reply
  (`response_type: "ephemeral"`), which is what the old connector did.
- `auth.test` and `users.info` return HTTP 200 with `ok: false` and an `error` such as
  `invalid_auth`, `not_authed`, `token_expired`, `token_revoked`, `missing_scope`,
  `user_not_found`, `user_not_visible`, `ratelimited`, `internal_error`, `service_unavailable`.
  For `ratelimited`, the `Retry-After` header gives the wait.
- `chat.postMessage` returns `{"ok": true, "channel": ..., "ts": ..., "message": ...}` or
  `ok: false` with `channel_not_found`, `not_in_channel`, `invalid_auth`, `missing_scope`,
  `no_text`, `is_archived`, `ratelimited`, `rate_limited`. The docs note about one message per
  second per channel and workspace limits; a `429` with `Retry-After` is the HTTP rate-limit reply.
- Slack sends header names case-insensitively; our lookups are case-insensitive through the HTTP
  header map.

## Where the docs leave a doubt

- `users.info` lists `user` as optional, but the doc says a missing or bad value returns
  `user_not_found`; we always send `user`.
- `chat.postMessage` docs allow `application/json` or `application/x-www-form-urlencoded`; we send
  JSON with the token in the `Authorization` header.
- `auth.test` is not used by any route of the old program (the old test button posted a
  `chat.postMessage`); it stays only as the connector's documented token test.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `POST /api/integrations/slack/attendance`, form body, verify `v0:` + hex HMAC-SHA256 of `v0:{timestamp}:{raw body}` with the signing secret | verifying-requests-from-slack | Right; uses the raw body and a constant-time compare; window 300 s. |
| Slash reply `{"response_type": "in_channel"|"ephemeral", "text": "..."}` with HTTP 200 for errors | implementing-slash-commands | Right. |
| `GET https://slack.com/api/users.info?user=...` with `Authorization: Bearer` | users.info | Right; reads `ok` and `user.profile.email`; needs `users:read` and `users:read.email`. |
| `POST https://slack.com/api/chat.postMessage` JSON `{"channel","text"}` with `Authorization: Bearer` | chat.postMessage | Right; checks HTTP 200 and `ok: true`. |
| `POST https://slack.com/api/auth.test` with `Authorization: Bearer` | auth.test | Right; reads `ok` and `user`. |
| Sealing of `bot_token` and `signing_secret` in the `integrations` config | not in Slack docs (our program rule) | Right: never stored in plain text. |

## Slack OAuth connector, bot connector and sync (links area)

- Read: 2026-12-26.
- Docs:
  - OAuth v2 access (`oauth.v2.access`): `https://docs.slack.dev/reference/methods/oauth.v2.access`
  - `conversations.list`: `https://docs.slack.dev/reference/methods/conversations.list`
  - `users.list`: `https://docs.slack.dev/reference/methods/users.list`
  - `auth.test`: `https://docs.slack.dev/reference/methods/auth.test`
  - `chat.postMessage`: `https://docs.slack.dev/reference/methods/chat.postMessage`
  - Verifying requests from Slack (`v0` signature): `https://docs.slack.dev/authentication/verifying-requests-from-slack/`
- API version: Slack Web API (`https://slack.com/api/`). No dated API version for these methods.
- What we use:
  1. OAuth connector (`provider = "slack"`): authorize at `https://slack.com/oauth/v2/authorize` with
     scopes `chat:write,chat:write.public,users:read,channels:read,groups:read` and `state`; exchange
     the code at `https://slack.com/api/oauth.v2.access` (form body) and refresh with `grant_type=refresh_token`.
  2. Sync: `GET conversations.list?types=public_channel,private_channel&exclude_archived=true` and
     `GET users.list` with `Authorization: Bearer <token>`; channels and users are stored on the
     integration configuration.
  3. Bot connector (`provider = "slack_connector"`): bot token and signing secret; slash commands
     arrive at `POST /api/integrations/slack/events` (form body, `v0` signature verified); replies are
     HTTP 200 JSON `{"response_type":"ephemeral","text":"..."}`. URL verification challenges are JSON
     `{"type":"url_verification","challenge":"..."}` and the reply is `{"challenge":"..."}`.
  4. Timer start/stop notices and the daily summary post to `chat.postMessage` with JSON
     `{"channel":"C1","text":"..."}` and `Authorization: Bearer`.
- Limits and error replies: Web API methods return HTTP 200 with `{"ok":false,"error":"..."}` for
  `invalid_auth`, `not_authed`, `token_expired`, `token_revoked`, `missing_scope`, `channel_not_found`,
  `not_in_channel`, `ratelimited`, `internal_error`; a 429 with `Retry-After` is also possible. The
  connector treats any non-200 or `ok:false` as failure and retries 429/5xx through the shared helper.
  Signatures older than 300 seconds are refused with 401 `{"ok":false,"error":"Invalid signature"}`.
- Doubt: the bot connector's slash command reply shape is the old program's ephemeral JSON; Slack's
  slash-command page also allows plain text and blocks; JSON is documented and kept.
