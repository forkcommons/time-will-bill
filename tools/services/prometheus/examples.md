# Made-up examples (Prometheus text 0.0.4 shapes)

## Scrape

Request:
```http
GET /metrics HTTP/1.1
Host: billing.example.com
X-Metrics-Token: example-scrape-key
```

Reply (200):
```http
HTTP/1.1 200 OK
Content-Type: text/plain; version=0.0.4; charset=utf-8

# HELP tt_requests_total Total requests
# TYPE tt_requests_total counter
tt_requests_total{endpoint="/metrics",http_status="200",method="GET"} 2
# HELP tt_request_latency_seconds Request latency seconds
# TYPE tt_request_latency_seconds histogram
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.005"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.01"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.025"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.05"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.1"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.25"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="0.5"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="1.0"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="2.5"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="5.0"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="10.0"} 2
tt_request_latency_seconds_bucket{endpoint="/metrics",le="+Inf"} 2
tt_request_latency_seconds_sum{endpoint="/metrics"} 0.004
tt_request_latency_seconds_count{endpoint="/metrics"} 2
# HELP tt_scheduler_job_success_total Scheduled jobs completed without raising
# TYPE tt_scheduler_job_success_total counter
tt_scheduler_job_success_total{job_id="monitoring.export"} 1
```

## Wrong key

Reply (401):
```http
HTTP/1.1 401 Unauthorized
Content-Type: application/json

{"error":"The metrics key is missing or wrong.","code":"unauthorized","fields":{}}
```
