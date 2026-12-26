# Made-up examples (Microsoft Graph v1.0 shapes)

## List calendars (paged)

```http
GET /v1.0/me/calendars HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
```

Reply (200):
```json
{
  "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/calendars?$skiptoken=page-2",
  "value": [
    {"id": "cal-default-id", "name": "Calendar", "isDefaultCalendar": true},
    {"id": "cal-work-id", "name": "Work", "isDefaultCalendar": false}
  ]
}
```

## Delta, first round (page 1)

```http
GET /v1.0/me/calendar/calendarView/delta?startDateTime=2026-03-01T00%3A00%3A00Z&endDateTime=2026-03-31T00%3A00%3A00Z HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
Prefer: odata.maxpagesize=100
```

Reply (200), times in a Windows time zone name:
```json
{
  "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#Collection(event)",
  "@odata.nextLink": "https://graph.microsoft.com/v1.0/me/calendar/calendarView/delta?$skiptoken=page-2",
  "value": [
    {
      "id": "evt-1",
      "subject": "Plan review",
      "body": {"contentType": "text", "content": "Bring the plan"},
      "location": {"displayName": "Room 3"},
      "start": {"dateTime": "2026-03-03T09:00:00.0000000", "timeZone": "W. Europe Standard Time"},
      "end": {"dateTime": "2026-03-03T10:00:00.0000000", "timeZone": "W. Europe Standard Time"},
      "isAllDay": false,
      "isCancelled": false,
      "responseStatus": {"response": "accepted", "time": "2026-03-01T10:00:00Z"}
    }
  ]
}
```

## Delta, next round with a delta link (moved, removed, cancelled, declined)

```http
GET /v1.0/me/calendar/calendarView/delta?$deltatoken=example-delta-token HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
Prefer: odata.maxpagesize=100
```

Reply (200):
```json
{
  "@odata.context": "https://graph.microsoft.com/v1.0/$metadata#Collection(event)",
  "@odata.deltaLink": "https://graph.microsoft.com/v1.0/me/calendar/calendarView/delta?$deltatoken=example-delta-token-2",
  "value": [
    {
      "id": "evt-1_20260310",
      "subject": "Weekly stand-up (moved)",
      "start": {"dateTime": "2026-03-10T11:00:00.0000000", "timeZone": "UTC"},
      "end": {"dateTime": "2026-03-10T11:30:00.0000000", "timeZone": "UTC"},
      "isAllDay": false,
      "isCancelled": false
    },
    {
      "id": "evt-1_20260317",
      "@removed": {"reason": "deleted"}
    },
    {
      "id": "evt-2",
      "subject": "Cancelled thing",
      "isCancelled": true,
      "start": {"dateTime": "2026-03-12T08:00:00.0000000", "timeZone": "UTC"},
      "end": {"dateTime": "2026-03-12T09:00:00.0000000", "timeZone": "UTC"}
    },
    {
      "id": "evt-3",
      "subject": "Invitation I said no to",
      "responseStatus": {"response": "declined", "time": "2026-03-02T09:00:00Z"},
      "start": {"dateTime": "2026-03-13T08:00:00.0000000", "timeZone": "UTC"},
      "end": {"dateTime": "2026-03-13T09:00:00.0000000", "timeZone": "UTC"}
    }
  ]
}
```

## Delta link expired (410)

```json
{
  "error": {
    "code": "SyncStateNotFound",
    "message": "The sync state generation is not found; the delta token has expired.",
    "innerError": {"date": "2026-12-26T10:00:00", "request-id": "example-request-id", "client-request-id": "example-client-request-id"}
  }
}
```

## Create an event

```http
POST /v1.0/me/calendar/events HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
Content-Type: application/json

{"subject":"Harbour - Review","body":{"contentType":"text","content":"Time Will Bill: Created from time entry\n\nNotes"},"start":{"dateTime":"2026-03-03T08:00:00","timeZone":"UTC"},"end":{"dateTime":"2026-03-03T09:00:00","timeZone":"UTC"},"isAllDay":false}
```

Reply (201):
```json
{"@odata.context":"https://graph.microsoft.com/v1.0/$metadata#users('id')/calendar/events/$entity","id":"evt-new-1","subject":"Harbour - Review"}
```

## Errors

400:
```json
{"error":{"code":"ErrorInvalidRequest","message":"The request is invalid.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

401:
```json
{"error":{"code":"InvalidAuthenticationToken","message":"Access token has expired or is not yet valid.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

403:
```json
{"error":{"code":"ErrorAccessDenied","message":"Access is denied. Check credentials and try again.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

404:
```json
{"error":{"code":"ErrorItemNotFound","message":"The specified object was not found in the store.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

409:
```json
{"error":{"code":"ErrorItemNotFound","message":"The specified object was not found in the store.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

429 (with `Retry-After: 2`):
```json
{"error":{"code":"ApplicationThrottled","message":"Application is over its MailboxConcurrency limit.","innerError":{"date":"2026-12-26T10:00:00","request-id":"example-request-id"}}}
```

## Mail

```http
GET /v1.0/me/messages?$top=25&$orderby=receivedDateTime%20desc&$select=id,conversationId,subject,bodyPreview,from,toRecipients,receivedDateTime,body HTTP/1.1
Host: graph.microsoft.com
Authorization: Bearer example-access-1
```

Reply (200):
```json
{
  "value": [
    {
      "id": "msg-1",
      "conversationId": "conv-1",
      "subject": "Hello",
      "bodyPreview": "First mail",
      "from": {"emailAddress": {"address": "one@example.test"}},
      "toRecipients": [{"emailAddress": {"address": "two@example.test"}}],
      "receivedDateTime": "2026-03-03T09:00:00Z",
      "body": {"contentType": "text", "content": "Full body"}
    }
  ]
}
```
