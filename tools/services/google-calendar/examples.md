# Made-up examples (Google Calendar API v3 shapes)

## Full list, first page

Request:
```http
GET /calendar/v3/calendars/primary/events?timeMin=2026-03-01T00:00:00Z&timeMax=2026-03-31T00:00:00Z&singleEvents=true&orderBy=startTime&maxResults=100 HTTP/1.1
Host: www.googleapis.com
Authorization: Bearer example-access-token
```

Reply (200):
```json
{
  "kind": "calendar#events",
  "summary": "Example calendar",
  "timeZone": "Europe/Berlin",
  "nextPageToken": "page-two",
  "items": [
    {
      "kind": "calendar#event",
      "id": "evt0001",
      "status": "confirmed",
      "summary": "Client review",
      "description": "Agenda in the shared folder",
      "location": "Room 1",
      "start": {"dateTime": "2026-03-03T09:00:00Z", "timeZone": "UTC"},
      "end": {"dateTime": "2026-03-03T10:00:00Z", "timeZone": "UTC"}
    },
    {
      "kind": "calendar#event",
      "id": "evt0002",
      "status": "confirmed",
      "summary": "Team day",
      "start": {"date": "2026-03-05"},
      "end": {"date": "2026-03-06"}
    }
  ]
}
```

## Last page with a sync token

Reply (200):
```json
{
  "kind": "calendar#events",
  "nextSyncToken": "CPDAlvWDx70CEPDAlvWDx70CGAU=",
  "items": [
    {
      "id": "evt0003",
      "status": "confirmed",
      "summary": "Call with supplier",
      "start": {"dateTime": "2026-03-04T13:00:00", "timeZone": "Europe/Berlin"},
      "end": {"dateTime": "2026-03-04T13:30:00", "timeZone": "Europe/Berlin"}
    }
  ]
}
```

## Incremental sync: one moved, one deleted, one declined

Request:
```http
GET /calendar/v3/calendars/primary/events?singleEvents=true&maxResults=100&syncToken=CPDAlvWDx70CEPDAlvWDx70CGAU%3D HTTP/1.1
Host: www.googleapis.com
Authorization: Bearer example-access-token
```

Reply (200):
```json
{
  "kind": "calendar#events",
  "nextSyncToken": "CN3AlvWDx70CEN3AlvWDx70CGAU=",
  "items": [
    {
      "id": "series1_20260310T090000Z",
      "recurringEventId": "series1",
      "status": "confirmed",
      "summary": "Weekly stand-up (moved)",
      "start": {"dateTime": "2026-03-10T11:00:00Z"},
      "end": {"dateTime": "2026-03-10T11:30:00Z"}
    },
    {
      "id": "series1_20260317T090000Z",
      "recurringEventId": "series1",
      "status": "cancelled"
    },
    {
      "id": "evt0009",
      "status": "confirmed",
      "summary": "Invitation",
      "start": {"dateTime": "2026-03-12T08:00:00Z"},
      "end": {"dateTime": "2026-03-12T09:00:00Z"},
      "attendees": [
        {"email": "someone@example.test", "self": true, "responseStatus": "declined"},
        {"email": "other@example.test", "responseStatus": "accepted"}
      ]
    }
  ]
}
```

## Expired sync token

Reply (410):
```json
{
  "error": {
    "code": 410,
    "message": "Sync token is no longer valid, a full sync is required.",
    "errors": [{"domain": "global", "reason": "fullSyncRequired", "message": "Sync token is no longer valid, a full sync is required."}],
    "status": "GONE"
  }
}
```

## Create an event

Request:
```http
POST /calendar/v3/calendars/primary/events HTTP/1.1
Host: www.googleapis.com
Authorization: Bearer example-access-token
Content-Type: application/json

{"summary":"Harbour - Review","description":"Time Will Bill: Created from time entry\n\nNotes","start":{"dateTime":"2026-03-03T08:00:00Z","timeZone":"UTC"},"end":{"dateTime":"2026-03-03T09:00:00Z","timeZone":"UTC"},"colorId":"9"}
```

Reply (200):
```json
{"kind":"calendar#event","id":"evtnew1","status":"confirmed","summary":"Harbour - Review","start":{"dateTime":"2026-03-03T08:00:00Z","timeZone":"UTC"},"end":{"dateTime":"2026-03-03T09:00:00Z","timeZone":"UTC"}}
```

## Errors

401:
```json
{"error":{"code":401,"message":"Invalid Credentials","errors":[{"reason":"authError","message":"Invalid Credentials"}],"status":"UNAUTHENTICATED"}}
```

403:
```json
{"error":{"code":403,"message":"The caller does not have permission","errors":[{"reason":"forbidden","message":"The caller does not have permission"}],"status":"PERMISSION_DENIED"}}
```

404:
```json
{"error":{"code":404,"message":"Not Found","errors":[{"reason":"notFound","message":"Not Found"}],"status":"NOT_FOUND"}}
```

409:
```json
{"error":{"code":409,"message":"The requested identifier already exists.","errors":[{"reason":"duplicate","message":"The requested identifier already exists."}],"status":"ALREADY_EXISTS"}}
```

429 (with `Retry-After: 2`):
```json
{"error":{"code":429,"message":"Rate Limit Exceeded","errors":[{"reason":"rateLimitExceeded","message":"Rate Limit Exceeded"}],"status":"RESOURCE_EXHAUSTED"}}
```
