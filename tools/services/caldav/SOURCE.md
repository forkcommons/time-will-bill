# CalDAV (RFC 4791, RFC 6578, RFC 6764) and iCalendar (RFC 5545)

- Read: 2026-12-26.
- Docs:
  - `https://www.rfc-editor.org/rfc/rfc4791.txt` — CalDAV: Calendar Extensions to WebDAV (March 2007).
  - `https://www.rfc-editor.org/rfc/rfc6578.txt` — WebDAV Collection Sync (September 2012).
  - `https://www.rfc-editor.org/rfc/rfc5545.txt` — iCalendar (September 2009).
  - `https://www.rfc-editor.org/rfc/rfc6764.txt` — Locating CalDAV and CardDAV Services (`.well-known`).
  - Nextcloud user manual, Synchronizing with Android (`https://docs.nextcloud.com/server/stable/user_manual/en/groupware/sync_android.html`)
    and Synchronizing with iOS (`.../groupware/sync_ios.html`), and developer manual WebDAV page — read 2026-12-26.
  - Apple Support: "Sign in to apps with your Apple Account using app-specific passwords"
    (`https://support.apple.com/en-us/102654`) and "Access your iCloud Mail, Calendar, and Contacts in
    third-party apps" (`https://support.apple.com/en-us/121539`) — read 2026-12-26.
- Auth: HTTP Basic (`username:password`), on every request. TLS through `core::http`.

## What we use

1. Three PROPFINDs of discovery: `current-user-principal` (Depth 0) on the server URL,
   `calendar-home-set` (Depth 0) on the principal, `displayname` + `resourcetype` (Depth 1) on the
   home set. If the first answer has no principal, RFC 6764 says to try the host's
   `/.well-known/caldav`.
2. `REPORT` `CALDAV:calendar-query` (Depth 1) with `getetag` + `calendar-data`, a `VCALENDAR` /
   `VEVENT` / `time-range` filter, and `CALDAV:expand` inside `calendar-data` so repeating events
   come back as one VEVENT per instance (instances have `RECURRENCE-ID`, no RRULE/EXDATE/RDATE).
3. `PUT` a VEVENT (`text/calendar; charset=utf-8`) to `{calendar}/ {uid}.ics`; on a 404 of a stored
   href one retry at the standard URL. `DELETE` the stored href (404 = already gone).
4. iCalendar text written by us: `BEGIN:VCALENDAR`, `PRODID`, `VERSION:2.0`, `CALSCALE:GREGORIAN`,
   `BEGIN:VEVENT`, `UID`, `SUMMARY`, `DESCRIPTION`, `DTSTART`/`DTEND` (UTC or `VALUE=DATE`),
   `DTSTAMP`, `CREATED`, `LAST-MODIFIED`, `STATUS:CONFIRMED`, `TRANSP:OPAQUE`.

## Nextcloud and iCloud differences (from their public docs)

- Nextcloud: the DAV base address is `https://<host>/remote.php/dav` (calendars under
  `/remote.php/dav/calendars/<user>/`; principals under `/remote.php/dav/principals/users/<user>/`);
  the user name is the Nextcloud login and the password should be a dedicated **app password**
  when 2FA is on (the normal password then fails with "Unknown resource"). The Calendar app must
  be enabled. SSL is required.
- iCloud: the CalDAV server is `caldav.icloud.com` (mainland China: `caldav.icloud.com.cn`), HTTPS
  port 443, user name is the Apple Account e-mail, password is an **app-specific password**
  (two-factor authentication is required to make one; up to 25 are active at once; changing the
  Apple Account password revokes all of them). Discovery starts with `/.well-known/caldav`, and the
  calendar home may live on a shard host such as `p67-caldav.icloud.com`, so always use the hrefs
  the server gives back instead of a fixed calendar URL. Newer Apple accounts can authorize an app
  with the Apple Account prompt instead; if the app does not do that, use an app-specific password.
- Our code only needs the base address and credentials: discovery follows the server's hrefs, so
  both work. We do not hard-code either host.

## Limits and error replies

- RFC 4791: a calendar object resource MUST NOT contain the iCalendar `METHOD` property (4.1). We
  remove `METHOD:PUBLISH` (the old program sent it).
- RFC 5545: lines should not exceed 75 octets; a fold is CRLF + one space/tab. Content lines are
  UTF-8. Text values escape `\` `;` `,` and newline. `DTSTAMP` is required and is UTC. All-day
  `DTEND` is exclusive. A `RECURRENCE-ID` identifies one instance of a series.
- REPORT `calendar-query` uses `Depth: 1` and UTC basic times (`YYYYMMDDTHHMMSSZ`) for `time-range`
  and `expand`; `end` must be after `start`.
- HTTP errors: 207 Multi-Status for PROPFIND/REPORT (each propstat has its own status); 201/204 for
  PUT; 204/200 for DELETE; 400/403 (forbidden, valid-calendar-data, supported-calendar-data),
  404 (not found — a stored href is retried at the standard URL), 409 (conflict), 412 (If-Match
  precondition; we do not send If-Match), 429 with `Retry-After`, 5xx, 507 insufficient storage for
  an oversized sync report. 401/403 are reported to the person with a clear message; 429/5xx are
  retried twice (`Retry-After`, at most 2 seconds).
- RFC 6578 `DAV:sync-collection` is read and noted here, but not used: the old connector works with
  a time-range `calendar-query`, and the expanded query plus our window reconciliation already gives
  moved/deleted instances. A sync-collection token would return whole-calendar changes without a
  date window. Written as an idea in the report, not built.
- No webhooks are used. Nothing to do for a repeated webhook or a wrong signature.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `PROPFIND {server_url}` Depth 0 body `<d:prop><d:current-user-principal/></d:prop>` | RFC 4791 6.2 / RFC 5397; RFC 6764 for well-known | Right request. Wrong before repair: fallback `/.well-known/caldav` was joined under the server path instead of the host; now host root, and a missing principal is an error. |
| `PROPFIND {principal}` Depth 0 `<cs:calendar-home-set/>` | RFC 4791 6.2.1 | Right. |
| `PROPFIND {home}` Depth 1 `<d:displayname/><d:resourcetype/>` | RFC 4791 6.2 / 5.2; WebDAV | Right; reads `response/href`, `resourcetype/calendar`, `displayname`. |
| `REPORT {calendar}` Depth 1 `calendar-query`: `getetag`, `calendar-data`, `VEVENT` `time-range` | RFC 4791 7.8, 9.5–9.9 | Right filter and props. Was missing `CALDAV:expand`, so repeating events were not expanded; added per 9.6.5 (`expand start/end` UTC, instances get `RECURRENCE-ID`). |
| Reply `calendar-data` VEVENT fields: `UID`, `RECURRENCE-ID`, `SUMMARY`, `DESCRIPTION`, `LOCATION`, `DTSTART`, `DTEND`, `DURATION`, `STATUS`, `ATTENDEE` | RFC 5545 3.6.1, 3.8.2, 3.8.4, 3.8.6 | Right; added `STATUS:CANCELLED` and `ATTENDEE;PARTSTAT=DECLINED` handling (were ignored). `RECURRENCE-ID` is normalized to a UTC basic stamp when possible. |
| `PUT {calendar}/{uid}.ics` `Content-Type: text/calendar; charset=utf-8` | RFC 4791 5.3.2, 5.3.4; RFC 5545 | Right. Was wrong: generated calendars had `METHOD:PUBLISH`, forbidden by RFC 4791 4.1; removed. |
| Generated content lines folded at 74 characters | RFC 5545 3.1 (75 octets, CRLF + space/tab) | Wrong before repair: counted characters, cut UTF-8; now folds at 75 octets without splitting a character. |
| `DELETE {href}` | RFC 4791 / WebDAV | Right: 2xx done, 404 already gone. |
| Relative/absolute stored `href` resolution | RFC 4791 5.3 / WebDAV | Wrong before repair for an href starting with `/` (the slash was stripped and joined under the calendar URL). Now joined against the URL origin. |
| Basic auth header `Basic base64(user:password)` | RFC 7617 / RFC 4791 5.1 | Right. |
