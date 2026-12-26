# Made-up examples (Sentry envelope shapes)

## One error report

Request:
```http
POST /api/42/envelope/ HTTP/1.1
Host: sentry.example.com
Content-Type: application/x-sentry-envelope
X-Sentry-Auth: Sentry sentry_version=7, sentry_client=twb-monitoring/0.1.0, sentry_key=publickey, sentry_secret=s3cret
User-Agent: TimeWillBill

{"dsn":"https://publickey:s3cret@sentry.example.com/42","sdk":{"name":"twb-monitoring","version":"0.1.0"},"sent_at":"2026-03-04T10:00:00Z"}
{"type":"event","length":312}
{"event_id":"9ec79c33ec9942ab8353589fcb2e04dc","timestamp":"2026-03-04T10:00:00Z","platform":"rust","level":"warning","release":"0.1.0","environment":"production","logentry":{"formatted":"The database answered late","message":"The database answered late"},"exception":{"values":[{"type":"database","value":"The database answered late"}]},"tags":{"error_type":"database"},"extra":{"page":"/reports"},"sdk":{"name":"twb-monitoring","version":"0.1.0"}}
```

Reply (200):
```json
{"id":"9ec79c33ec9942ab8353589fcb2e04dc"}
```

## Rate limited

Reply (429):
```http
HTTP/1.1 429 Too Many Requests
Retry-After: 5
Content-Type: application/json

{"detail":"rate limit exceeded"}
```

## Wrong key (not retried)

Reply (403):
```http
HTTP/1.1 403 Forbidden
Content-Type: application/json

{"detail":"invalid api key"}
```

## Server error (kept for the next try)

Reply (503):
```http
HTTP/1.1 503 Service Unavailable
Content-Type: application/json

{"detail":"temporarily unavailable"}
```
