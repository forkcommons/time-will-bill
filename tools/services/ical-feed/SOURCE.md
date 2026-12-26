# iCalendar ICS file and ICS feed

- Read: 2026-12-26.
- Doc: `https://www.rfc-editor.org/rfc/rfc5545.txt` (iCalendar, September 2009). There is no
  provider API for a feed: the address is one the office types (a URL that answers with iCalendar
  text) or a file an administrator uploads.
- Fetch: `GET <feed_url>` with `Accept: text/calendar, */*`, through `core::http` (TLS, timeouts,
  no private addresses unless the office allows them). A 200 answer is read as UTF-8 iCalendar text.

## What we use

The VEVENT properties `UID`, `RECURRENCE-ID`, `SUMMARY`, `DESCRIPTION`, `LOCATION`, `DTSTART`
(with `TZID` or `VALUE=DATE`), `DTEND`, `DURATION`, `STATUS`, `ATTENDEE` (`PARTSTAT`).
Content-line unfolding on a leading space/tab, text escapes `\n`, `\,`, `\;`, `\\`.
Feeds and files are read only: nothing is written back.

## Limits and error replies

- Upload: `.ics` only, at most 5 MB. Feed reply: at most 20 MB (`core::http` limit).
- Non-2xx or an empty body from a feed is reported as "The calendar feed returned HTTP N." /
  "The calendar feed is empty." 429 and 5xx are retried twice (`Retry-After`, at most 2 seconds).
- RFC 5545 line length: should not exceed 75 octets; we also read folded lines regardless of length.
  A repeating VEVENT (`RRULE`) is not expanded for feed/file reads (old program did the same); each
  `RECURRENCE-ID` VEVENT in the text is read as its own instance.
- No webhooks are used. Nothing to do for a repeated webhook or a wrong signature.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Result |
| --- | --- | --- |
| `GET <feed_url>` with `Accept: text/calendar, */*` | RFC 5545 1 / IANA `text/calendar` media type | Right. |
| Read `UID`, `RECURRENCE-ID`, `SUMMARY`, `DESCRIPTION`, `LOCATION`, `DTSTART`, `DTEND`, `DURATION` | RFC 5545 3.6.1 (VEVENT), 3.8.2 (date-time), 3.8.4 (text), 3.8.6 (time zone) | Right; `TZID` is resolved, floating times are UTC as before, `VALUE=DATE` is an all-day event with exclusive end. |
| Read `STATUS`, `ATTENDEE` (`PARTSTAT`) | RFC 5545 3.8.1.11, 3.8.4.1 | Added: cancelled meetings and a declined invitation for this person are left out. |
| `RECURRENCE-ID` key | RFC 5545 3.8.4.4 | Right: instance key is `UID#RECURRENCE-ID`, normalized to a UTC basic stamp when it can be read. |
| Text unescape/escape | RFC 5545 3.3.11 | Right (`\n`, `\,`, `\;`, `\\`). |
| Line unfolding | RFC 5545 3.1 | Right (space or tab continues the previous line). |
| Generated text (CalDAV export, shared with `../caldav/SOURCE.md`) folded at 74 characters | RFC 5545 3.1 (75 octets) | Wrong before repair; now 75 octets. |
