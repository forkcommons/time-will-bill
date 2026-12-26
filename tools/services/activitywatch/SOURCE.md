# ActivityWatch aw-server REST API

- Read: 2026-12-26.
- Docs:
  - REST API (buckets, events, server info): `https://docs.activitywatch.net/en/latest/api/rest.html`

## API version and addresses

ActivityWatch aw-server REST API 0 (`{server_url}/api/0`), default local server `http://localhost:5600`. No authentication.

## What we use

- `GET /api/0/buckets/` returns an object mapping bucket id to metadata; used for the connection test, the bucket picker and bucket selection.
- `GET /api/0/buckets/{bucket_id}/events?start=<iso>&end=<iso>&limit=5000` returns events with `timestamp`, `duration` (seconds) and `data` (`app`, `title`, `url`).
- Events are filtered by minimum duration, merged when the same app/url/title follows within the merge gap, matched to ActivityWatch rules, and either become automatic time entries or queued pending activities in review mode.

## Limits and error replies

The doc lists 200, 400, 404 and 422 for bucket calls; a request to a missing bucket is 404. Events in `limit` pages are capped by the server (5000 asked). `start`/`end` are ISO timestamps with a trailing Z. The doc notes status codes and messages differ slightly between aw-server-python and aw-server-rust, so the client checks the HTTP status first.

## Where the docs leave a doubt

The REST doc describes bucket metadata, create and event endpoints; it does not fix the exact `duration` precision (float seconds) and `data` keys, which come from the watcher conventions (`app`, `title`, `url`) used by the old connector.
