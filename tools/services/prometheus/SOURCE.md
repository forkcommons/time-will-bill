# Prometheus text exposition format

- Read: 2026-12-26.
- Doc read: `https://prometheus.io/docs/instrumenting/exposition_formats/`.
- Format: Prometheus text format version `0.0.4`, `Content-Type: text/plain; version=0.0.4; charset=utf-8`.
- This program serves the text at `GET /metrics`; it does not call Prometheus. When the office setting
  `metrics_token` is set, the reader sends `X-Metrics-Token: <key>` or `?token=<key>`; otherwise the
  reply is 401. Without the setting the address is open, as in the old program.

## What we emit

- `tt_requests_total{method,endpoint,http_status}` (counter)
- `tt_request_latency_seconds{endpoint}` (histogram)
- `tt_scheduler_job_success_total{job_id}` and `tt_scheduler_job_failure_total{job_id}` (counter)
- `tt_scheduler_job_duration_seconds{job_id}` (histogram)
- `tt_outbound_http_requests_total{host,outcome}` (counter)
- `tt_outbound_http_latency_seconds{host}` (histogram)

Every family has `# HELP` and `# TYPE` lines, also before its first sample. Histograms emit
`_bucket{le=...}` with `le="+Inf"` last and the cumulative count, then `_sum` and `_count`. Label
values escape `\`, `"` and newline.

## Limits and rules

- UTF-8, `\n` line endings; the last line ends with `\n`.
- One `HELP` and one `TYPE` per family, before its samples. Samples of one metric are grouped.
- Each metric name plus label set is unique.
- No request paging, no tokens/refresh, no webhooks, no signatures.

## Doubts

- Python's `prometheus_client` also emitted its own process metrics (`python_gc_*`, `process_*`,
  `python_info`). The new program is Rust and emits only the families above.
