# Made-up examples (Slack attendance shapes)

All values are made up. The host `slack.example.test` is a stand-in; nothing is sent to Slack.

## Incoming slash command

```http
POST /api/integrations/slack/attendance HTTP/1.1
Host: time.example.test
Content-Type: application/x-www-form-urlencoded
X-Slack-Signature: v0=5f2a...c9
X-Slack-Request-Timestamp: 1772618400

command=%2Fin&team_id=T0001&channel_id=C_ATTEND&user_id=U0001&text=
```

Reply (200, normal in-channel answer):

```json
{"response_type": "in_channel", "text": ":white_check_mark: *Ann* clocked in at 10:00"}
```

Reply (200, error in the body, not an HTTP error):

```json
{"response_type": "ephemeral", "text": "This command can only be used in the configured attendance channel."}
```

Reply (401, signature is missing, wrong, made with another secret, or more than 300 s old):

```json
{"ok": false, "error": "Invalid signature"}
```

## users.info (email fallback)

```http
GET /api/users.info?user=U0001 HTTP/1.1
Host: slack.example.test
Authorization: Bearer xoxb-example-token
```

Reply (200):

```json
{
  "ok": true,
  "user": {
    "id": "U0001",
    "team_id": "T0001",
    "name": "ann",
    "profile": {"email": "ann@example.test"}
  }
}
```

Error reply (still HTTP 200, `ok` false):

```json
{"ok": false, "error": "user_not_found"}
```

Wrong token:

```json
{"ok": false, "error": "invalid_auth"}
```

## chat.postMessage (admin test message)

```http
POST /api/chat.postMessage HTTP/1.1
Host: slack.example.test
Authorization: Bearer xoxb-example-token
Content-Type: application/json

{"channel": "C_ATTEND", "text": ":wave: Time Will Bill Slack attendance test message."}
```

Reply (200):

```json
{"ok": true, "channel": "C_ATTEND", "ts": "1772618400.000100", "message": {"text": ":wave: Time Will Bill Slack attendance test message."}}
```

Error reply (200, `ok` false):

```json
{"ok": false, "error": "channel_not_found"}
```

Rate-limited reply:

```http
HTTP/1.1 429 Too Many Requests
Retry-After: 30
Content-Type: application/json

{"ok": false, "error": "ratelimited"}
```

## auth.test (token check)

```http
POST /api/auth.test HTTP/1.1
Host: slack.example.test
Authorization: Bearer xoxb-example-token
```

Reply (200):

```json
{"ok": true, "url": "https://example.slack.com/", "team": "Example", "user": "timewillbill", "team_id": "T0001", "user_id": "U_BOT"}
```
