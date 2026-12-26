# Made-up examples (OTLP/HTTP JSON shapes)

## Export metrics

Request:
```http
POST /v1/metrics HTTP/1.1
Host: otel.example.com
Content-Type: application/json
Authorization: Basic dXNlcjpwYXNz
User-Agent: TimeWillBill

{
  "resourceMetrics": [{
    "resource": {"attributes": [
      {"key": "service.name", "value": {"stringValue": "timetracker"}},
      {"key": "service.version", "value": {"stringValue": "0.1.0"}},
      {"key": "deployment.environment", "value": {"stringValue": "production"}}
    ]},
    "scopeMetrics": [{
      "scope": {"name": "timetracker", "version": "0.1.0"},
      "metrics": [
        {
          "name": "http.server.duration",
          "unit": "s",
          "description": "HTTP server request duration in seconds",
          "histogram": {
            "dataPoints": [{
              "attributes": [
                {"key": "environment", "value": {"stringValue": "production"}},
                {"key": "http.method", "value": {"stringValue": "GET"}},
                {"key": "status_class", "value": {"stringValue": "2xx"}}
              ],
              "startTimeUnixNano": "1772618400000000000",
              "timeUnixNano": "1772618460000000000",
              "count": "1",
              "sum": 0.12,
              "bucketCounts": ["0", "0", "1", "0", "0", "0", "0", "0", "0"],
              "explicitBounds": [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0]
            }],
            "aggregationTemporality": 2
          }
        },
        {
          "name": "timetracker.active_timers",
          "unit": "1",
          "description": "Count of time entries with no end_time (active timers)",
          "gauge": {
            "dataPoints": [{
              "attributes": [{"key": "environment", "value": {"stringValue": "production"}}],
              "timeUnixNano": "1772618460000000000",
              "asInt": "1"
            }]
          }
        }
      ]
    }]
  }]
}
```

Reply (200):
```json
{}
```

## Export traces

Request:
```http
POST /v1/traces HTTP/1.1
Host: otel.example.com
Content-Type: application/json
Authorization: Basic dXNlcjpwYXNz
User-Agent: TimeWillBill

{
  "resourceSpans": [{
    "resource": {"attributes": [
      {"key": "service.name", "value": {"stringValue": "timetracker"}},
      {"key": "service.version", "value": {"stringValue": "0.1.0"}},
      {"key": "deployment.environment", "value": {"stringValue": "production"}}
    ]},
    "scopeSpans": [{
      "scope": {"name": "timetracker.business", "version": "0.1.0"},
      "spans": [{
        "traceId": "5b8efff798038103d269b633813fc60c",
        "spanId": "eee19b7ec3c1b174",
        "name": "invoice.create",
        "kind": 1,
        "startTimeUnixNano": "1772618400000000000",
        "endTimeUnixNano": "1772618400000000000",
        "attributes": [
          {"key": "install_id", "value": {"stringValue": "0123456789abcdef0123456789abcdef"}},
          {"key": "page", "value": {"stringValue": "/invoices"}},
          {"key": "ok", "value": {"boolValue": true}},
          {"key": "count", "value": {"intValue": "3"}}
        ]
      }]
    }]
  }]
}
```

Reply (200):
```json
{}
```

## Retryable and not retryable replies

```http
HTTP/1.1 429 Too Many Requests
Retry-After: 5
Content-Type: application/json

{"code": 8, "message": "rate limited"}
```

```http
HTTP/1.1 503 Service Unavailable
Content-Type: application/json

{"code": 14, "message": "unavailable"}
```

```http
HTTP/1.1 400 Bad Request
Content-Type: application/json

{"code": 3, "message": "invalid OTLP JSON"}
```
