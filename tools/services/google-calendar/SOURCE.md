# Google Calendar API v3

- Read: 2026-12-26.
- Doc: discovery document `https://calendar-json.googleapis.com/$discovery/rest?version=v3` (name `calendar`, version `v3`, revision `20261216`).
- Reference pages read: `https://developers.google.com/calendar/api/v3/reference/events/list`, `https://developers.google.com/calendar/api/v3/reference/events`, `https://developers.google.com/calendar/api/guides/sync`, `https://developers.google.com/calendar/api/auth`.
- Base address: `https://www.googleapis.com/calendar/v3/`.
- Auth: `Authorization: Bearer <access token>` on every call (OAuth: see `../google-oauth/SOURCE.md`).

## What we use

Calendar list to choose a calendar (`calendarList.list`), events list (full and incremental sync),
events insert/update/delete, and the event fields `id`, `summary`, `description`, `location`,
`start.dateTime`/`start.date`/`start.timeZone`, `end.*`, `status`, `attendees[].self`,
`attendees[].responseStatus`, `colorId`, plus `nextPageToken` and `nextSyncToken`.

## Limits and error replies

- `events.list`: `maxResults` default 250, never more than 2500. Pages have `nextPageToken`; only the
  last page has `nextSyncToken`. `orderBy=startTime` needs `singleEvents=true`.
- With `syncToken`, these parameters may NOT be sent: `iCalUID`, `orderBy`, `privateExtendedProperty`,
  `q`, `sharedExtendedProperty`, `timeMin`, `timeMax`, `updatedMin`. All other parameters must stay the
  same as the first sync. `showDeleted` cannot be false during incremental sync.
- `timeMin` and `timeMax` are RFC 3339 with a mandatory offset (we send UTC `Z`). `timeMin` is
  exclusive on an event's end, `timeMax` exclusive on an event's start; `timeMin` must be smaller.
- Sync token expired: HTTP 410 Gone. The client clears the token and does a full sync.
- Errors are JSON `{"error": {"code": ..., "message": ..., "errors": [...], "status": ...}}`:
  400 bad query or filter combination, 401 bad/expired token, 403 permission or quota
  (`rateLimitExceeded`), 404 unknown calendar/event, 409 duplicate event id, 410 gone token,
  429 too many requests with `Retry-After`, 5xx server error. We retry 429 and 5xx twice
  (waiting for `Retry-After`, at most 2 seconds).
- No webhooks are used. Nothing to do for a repeated webhook or a wrong signature.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `GET /calendar/v3/users/me/calendarList?maxResults=100[&pageToken]` | discovery `calendarList.list` | Right after repair: the old code read only the first page; it now follows `nextPageToken`. |
| Reply `items[].id`, `summary`, `primary`, `nextPageToken` | discovery `CalendarList` / `CalendarListEntry` | Right (types string/boolean). |
| `GET /calendars/{id}/events` full: `timeMin`, `timeMax`, `singleEvents=true`, `orderBy=startTime`, `maxResults=100` | discovery `events.list` params; sync guide | Right params; wrong before repair: `nextPageToken` was ignored, so more than 100 events were lost. Now paged. |
| `GET /calendars/{id}/events` incremental: `syncToken`, `singleEvents=true`, `maxResults=100` | discovery `syncToken` rules; sync guide | Was missing (always full window). Now sends no forbidden param with `syncToken`, follows pages, stores `nextSyncToken`, and retries a full sync on 410. |
| Reply `nextSyncToken` from last page | `Events.nextSyncToken` | Right; now stored and sent as `syncToken` on the next sync. Was unused. |
| Reply `items[].status == "cancelled"` | `Event.status` | Was ignored (cancelled meetings came back as proposals). Now removes the pending proposal / skips it. |
| Reply `attendees[].self` and `responseStatus == "declined"` | `EventAttendee.self`, `responseStatus` | Was ignored. Now a declined meeting is skipped and its pending proposal removed. |
| Reply `start.dateTime` with `start.timeZone` and no offset | `EventDateTime.dateTime` ("offset required unless timeZone specified") | Was wrong: a missing offset was read as UTC. Now read in `timeZone`. |
| Reply `start.date` / `end.date` (`YYYY-MM-DD`) | `EventDateTime.date` | Right for all-day events (kept as all-day, not proposed). |
| `POST /calendars/{id}/events` body `summary`, `description`, `start`/`end` `{dateTime, timeZone:"UTC"}` or `{date}`, `colorId` | discovery `events.insert` request `Event`; `Event.colorId` | Right shape and types; returns `Event.id` (200 or 201). |
| `PUT /calendars/{id}/events/{eventId}` same body | discovery `events.update` | Right. |
| `DELETE /calendars/{id}/events/{eventId}` | discovery `events.delete` | Right: 204 on success, 404 treated as already gone. |
| `POST /revoke?token=...` | Google OAuth web server guide, "Revoking a token" | Right (token query parameter, form content type). |
| `GET /v1/userinfo` (`email`) | Google OIDC discovery `userinfo_endpoint` (see `../google-oauth/SOURCE.md`) | Right. |

## Doubts

- `colorId` 9 (blueberry) and 11 (tomato) are ids of the default event colour palette; a calendar
  with a custom palette could show another colour or ignore them. Kept as the old connector used
  them.
- Google's sync guide says cancelled exceptions of a repeating series may only have `id`,
  `recurringEventId` and `originalStartTime`. We use `id`, which is enough for our proposal key.
