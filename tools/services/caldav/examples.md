# Made-up examples (CalDAV and iCalendar shapes)

## PROPFIND current-user-principal

```http
PROPFIND /dav/ HTTP/1.1
Host: dav.example.test
Authorization: Basic ZXhhbXBsZTpleGFtcGxl
Depth: 0
Content-Type: application/xml; charset=utf-8

<?xml version="1.0" encoding="utf-8" ?><d:propfind xmlns:d="DAV:"><d:prop><d:current-user-principal/></d:prop></d:propfind>
```

Reply (207):
```xml
<?xml version="1.0" encoding="utf-8" ?>
<d:multistatus xmlns:d="DAV:">
  <d:response>
    <d:href>/dav/</d:href>
    <d:propstat>
      <d:prop><d:current-user-principal><d:href>/dav/principals/ann/</d:href></d:current-user-principal></d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>
```

## PROPFIND calendar list

```http
PROPFIND /dav/calendars/ann/ HTTP/1.1
Host: dav.example.test
Authorization: Basic ZXhhbXBsZTpleGFtcGxl
Depth: 1
Content-Type: application/xml; charset=utf-8

<?xml version="1.0" encoding="utf-8" ?><d:propfind xmlns:d="DAV:" xmlns:cs="urn:ietf:params:xml:ns:caldav"><d:prop><d:displayname/><d:resourcetype/></d:prop></d:propfind>
```

Reply (207):
```xml
<?xml version="1.0" encoding="utf-8" ?>
<d:multistatus xmlns:d="DAV:" xmlns:cs="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/dav/calendars/ann/</d:href>
    <d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
  <d:response>
    <d:href>/dav/calendars/ann/work/</d:href>
    <d:propstat><d:prop><d:displayname>Work Calendar</d:displayname><d:resourcetype><d:collection/><cs:calendar/></d:resourcetype></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat>
  </d:response>
</d:multistatus>
```

## calendar-query REPORT with expand

```http
REPORT /dav/calendars/ann/work/ HTTP/1.1
Host: dav.example.test
Authorization: Basic ZXhhbXBsZTpleGFtcGxl
Depth: 1
Content-Type: application/xml; charset=utf-8

<?xml version="1.0" encoding="utf-8" ?><c:calendar-query xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop><d:getetag/><c:calendar-data><c:expand start="20260301T000000Z" end="20260331T000000Z"/></c:calendar-data></d:prop><c:filter><c:comp-filter name="VCALENDAR"><c:comp-filter name="VEVENT"><c:time-range start="20260301T000000Z" end="20260331T000000Z"/></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>
```

Reply (207) with a repeating series expanded and one moved instance:
```xml
<?xml version="1.0" encoding="utf-8" ?>
<d:multistatus xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav">
  <d:response>
    <d:href>/dav/calendars/ann/work/series1.ics</d:href>
    <d:propstat>
      <d:prop>
        <d:getetag>"etag-1"</d:getetag>
        <c:calendar-data>BEGIN:VCALENDAR
VERSION:2.0
PRODID:-//Example Corp.//CalDAV Server//EN
BEGIN:VEVENT
UID:series1@example.test
DTSTAMP:20260301T100000Z
DTSTART:20260310T090000Z
DTEND:20260310T093000Z
SUMMARY:Weekly stand-up
END:VEVENT
BEGIN:VEVENT
UID:series1@example.test
RECURRENCE-ID:20260317T090000Z
DTSTAMP:20260301T100000Z
DTSTART:20260317T110000Z
DTEND:20260317T113000Z
SUMMARY:Weekly stand-up (moved)
END:VEVENT
END:VCALENDAR</c:calendar-data>
      </d:prop>
      <d:status>HTTP/1.1 200 OK</d:status>
    </d:propstat>
  </d:response>
</d:multistatus>
```

## PUT an event

```http
PUT /dav/calendars/ann/work/timetracker-1@timetracker.local.ics HTTP/1.1
Host: dav.example.test
Authorization: Basic ZXhhbXBsZTpleGFtcGxl
Content-Type: text/calendar; charset=utf-8

BEGIN:VCALENDAR
PRODID:-//Time Will Bill//CalDAV Integration//EN
VERSION:2.0
CALSCALE:GREGORIAN
BEGIN:VEVENT
UID:timetracker-1@timetracker.local
SUMMARY:Harbour - Review
DESCRIPTION:Time Will Bill: Created from time entry
DTSTART:20260303T080000Z
DTEND:20260303T090000Z
DTSTAMP:20260301T100000Z
CREATED:20260303T080000Z
LAST-MODIFIED:20260303T080000Z
STATUS:CONFIRMED
TRANSP:OPAQUE
END:VEVENT
END:VCALENDAR
```

Reply: `201 Created` (or `204 No Content`), with an `ETag` header.

## Errors

- 401: empty body, `WWW-Authenticate: Basic realm="caldav"`; we say the sign-in was refused.
- 403 with `<d:error xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><c:valid-calendar-data/></d:error>`.
- 404 on a stored href: retry the PUT at the standard URL.
- 409/412: conflict / precondition; reported on the connection.
- 429 with `Retry-After: 2` or 503: retried twice.
