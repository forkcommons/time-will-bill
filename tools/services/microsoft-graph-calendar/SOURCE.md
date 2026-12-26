# Microsoft Graph v1.0: calendar and mail

- Read: 2026-12-26.
- Docs:
  - Machine-readable: `https://raw.githubusercontent.com/microsoftgraph/msgraph-metadata/master/openapi/v1.0/openapi.yaml`
    (Microsoft Graph v1.0 OpenAPI; 45 MB — only the paths we use were read).
  - `https://learn.microsoft.com/en-us/graph/api/user-list-calendarview?view=graph-rest-1.0`
  - `https://learn.microsoft.com/en-us/graph/api/calendar-list-events?view=graph-rest-1.0`
  - `https://learn.microsoft.com/en-us/graph/delta-query-events` (Get incremental changes to events in a calendar view)
  - `https://learn.microsoft.com/en-us/graph/api/resources/event?view=graph-rest-1.0`
  - `https://learn.microsoft.com/en-us/graph/api/resources/datetimetimezone?view=graph-rest-1.0`
  - `https://learn.microsoft.com/en-us/graph/api/resources/responsestatus?view=graph-rest-1.0`
  - Windows time zone names -> IANA: `https://raw.githubusercontent.com/unicode-org/cldr/main/common/supplemental/windowsZones.xml`
    (Unicode CLDR; territory `001` rows, 142 names).
- Base: `https://graph.microsoft.com/v1.0`.
- Auth: `Authorization: Bearer <access token>` (scopes in `../microsoft-oauth/SOURCE.md`).

## What we use

- `GET /me/calendars` — list the calendars to pick one (paged).
- `GET /me/calendar/calendarView` for the default calendar, `GET /me/calendars/{calendar-id}/calendarView`
  for a chosen one — replaced by the delta form below for sync.
- `GET /me/calendar/calendarView/delta?startDateTime&endDateTime` (default) or
  `GET /me/calendars/{calendar-id}/calendarView/delta?...`, then the returned `@odata.deltaLink`
  URL on later syncs — incremental sync with `@odata.nextLink` paging, `@odata.deltaLink`,
  `@removed` items and 410 Gone handling.
- `POST /me/calendar/events` or `POST /me/calendars/{calendar-id}/events` — create an event.
- `PATCH /me/calendar/events/{event-id}` or `PATCH /me/calendars/{calendar-id}/events/{event-id}` — update.
- `DELETE` on the same event path — delete.
- Event fields: `id`, `subject`, `body.content`, `body.contentType`, `location.displayName`,
  `start.dateTime`, `start.timeZone`, `end.dateTime`, `end.timeZone`, `isAllDay`, `isCancelled`,
  `responseStatus.response`.
- Mail (Outlook email connector): `GET /me` (`mail`, `userPrincipalName`) and
  `GET /me/messages?$top=..&$orderby=receivedDateTime desc&$select=id,conversationId,subject,bodyPreview,from,toRecipients,receivedDateTime,body`,
  reading `value[].id`, `conversationId`, `subject`, `bodyPreview`,
  `from.emailAddress.address`, `toRecipients[].emailAddress.address`, `receivedDateTime`,
  `body.contentType`, `body.content`.

The default calendar id we store from the old program is `calendar` (or `primary`): it maps to the
documented `/me/calendar/...` paths, never to `/me/calendars/calendar/...` (that path was wrong
before repair). A real id from `/me/calendars` maps to `/me/calendars/{id}/...`.

## Limits and error replies

- `calendarView` needs `startDateTime` and `endDateTime` (ISO 8601; we send UTC `Z`). A time zone
  offset in the value is honoured; without one it is UTC. `Prefer: outlook.timezone` sets the zone
  of the returned `start`/`end` (we do not rely on it; event `timeZone` names are honoured on read).
- Delta: a round is one or more GETs. `@odata.nextLink` means more pages; `@odata.deltaLink` means
  the round is done and is saved for the next round. Tokens encode the time range and query; later
  rounds use the link URL as-is. `$select` is not supported on delta. Deleted events carry
  `@removed: {"reason": "deleted"}` and an `id`. An expired state token returns 410 Gone: do a full
  first round again. We send `Prefer: odata.maxpagesize=100`.
- Times: Graph sends wall-clock `dateTime` (up to 7 fractional digits) plus a `timeZone` name, often
  a Windows name such as `Pacific Standard Time` or `W. Europe Standard Time`. We map the name with
  the CLDR table and read the wall time in that IANA zone. Unknown names fall back to UTC.
- `$top` maximum for messages is 1000; we ask for the number wanted (at most `max_results`).
- Errors are JSON `{"error": {"code": "...", "message": "...", "innerError": {...}}}`:
  400 bad request / invalid time zone, 401 invalid token, 403 `ErrorAccessDenied` (permission
  removed), 404 `ErrorItemNotFound`, 409 `ErrorItemNotFound`/duplicate, 410 `SyncStateNotFound` or
  `SyncStateInvalid` on delta, 429 with `Retry-After`, 5xx. We retry 429 and 5xx twice (waiting for
  `Retry-After`, at most 2 seconds).
- No webhooks are used. Nothing to do for a repeated webhook or a wrong signature.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `GET /me/calendars` (Bearer) and reply `value[].id`, `name`, `isDefaultCalendar` | OpenAPI `/me/calendars`; calendar resource | Right; was wrong before repair: `@odata.nextLink` ignored. Now paged. |
| `GET /me/calendarView?startDateTime&endDateTime&$orderby=start/dateTime&$top=100` with `Prefer: outlook.timezone="UTC"` | `user-list-calendarview` | Right params and header, but always used the default calendar; replaced by the calendar-scoped paths below so a second calendar works. |
| `GET /me/calendar/calendarView/delta?startDateTime&endDateTime`, `GET /me/calendars/{calendar-id}/calendarView/delta?...`; later the `@odata.deltaLink` URL; `Prefer: odata.maxpagesize=100` | `delta-query-events`; OpenAPI `/me/calendar/calendarView/delta()` and `/me/calendars/{calendar-id}/calendarView/delta()` | Added (was missing): paging through `@odata.nextLink`, saving `@odata.deltaLink`, reading `@removed`, full round again on 410. |
| Reply event `id`, `subject`, `body.content`, `location.displayName`, `start`/`end` `dateTime`+`timeZone`, `isAllDay` | OpenAPI `microsoft.graph.event`; `datetimetimezone` | Right fields and types. Was wrong: `timeZone` passed as an IANA-only name, so Windows names were read as UTC; now mapped through CLDR. |
| Reply `isCancelled` and `responseStatus.response == "declined"` | event resource; `responsestatus` | Was ignored; now skipped and any pending proposal removed (cancelled meetings and declined invitations). |
| `POST /me/calendars/calendar/events` | OpenAPI `/me/calendar/events`, `/me/calendars/{calendar-id}/events` | Wrong path before repair (`calendar` is not a calendar id). Now `/me/calendar/events` for the default, `/me/calendars/{id}/events` for a chosen calendar. Body fields `subject`, `body{contentType,content}`, `start`/`end` `{dateTime,timeZone:"UTC"}`, `isAllDay` are documented `event` fields; reply 201 with `id`. |
| `PATCH /me/calendars/calendar/events/{id}` | OpenAPI `/me/calendar/events/{event-id}`, `/me/calendars/{calendar-id}/events/{event-id}` | Wrong path before repair; fixed the same way. Reply 200. |
| `DELETE /me/calendars/calendar/events/{id}` | same paths | Wrong path before repair; fixed; 204 on success, 404 treated as gone. |
| `GET /me/messages?$top=25&$orderby=receivedDateTime desc&$select=id,conversationId,subject,bodyPreview,from,toRecipients,receivedDateTime,body` | OpenAPI `/me/messages`; message resource | Right: all selected fields are documented; `$orderby` and `$top` are supported OData parameters. |
| `GET /me` reply `mail`, `userPrincipalName` | user resource | Right. |
