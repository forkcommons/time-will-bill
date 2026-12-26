# Made-up example (iCalendar feed shapes)

## Request

```http
GET /feed.ics HTTP/1.1
Host: feed.example.test
Accept: text/calendar, */*
```

## Reply (200, `Content-Type: text/calendar; charset=utf-8`)

```ics
BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Example Team//Feed//EN
CALSCALE:GREGORIAN
BEGIN:VEVENT
UID:feed-1@example.test
DTSTAMP:20260301T100000Z
DTSTART:20260303T140000Z
DTEND:20260303T150000Z
SUMMARY:Feed meeting
DESCRIPTION:Line one\nLine two\, with a comma
LOCATION:Room 2
END:VEVENT
BEGIN:VEVENT
UID:feed-2@example.test
DTSTAMP:20260301T100000Z
DTSTART;VALUE=DATE:20260305
DTEND;VALUE=DATE:20260306
SUMMARY:All day thing
END:VEVENT
BEGIN:VEVENT
UID:feed-3@example.test
DTSTAMP:20260301T100000Z
DTSTART;TZID=Europe/Berlin:20260304T090000
DURATION:PT1H30M
SUMMARY:Call in Berlin time
END:VEVENT
BEGIN:VEVENT
UID:feed-4@example.test
DTSTAMP:20260301T100000Z
DTSTART:20260306T090000Z
DTEND:20260306T100000Z
STATUS:CANCELLED
SUMMARY:Cancelled meeting
END:VEVENT
END:VCALENDAR
```

## Errors

- `500 Internal Server Error` text body: reported as "The calendar feed returned HTTP 500."
- Empty 200 body: reported as "The calendar feed is empty."
- `429 Too Many Requests` with `Retry-After: 2`: retried twice.
