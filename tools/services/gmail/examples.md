# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET https://gmail.googleapis.com/gmail/v1/users/me/threads?maxResults=25\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"threads":[{"id":"T1"}]}\n\nGET https://gmail.googleapis.com/gmail/v1/users/me/threads/T1?format=metadata&metadataHeaders=From&metadataHeaders=To&metadataHeaders=Subject&metadataHeaders=Date\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"messages":[{"id":"M1","snippet":"Hello","payload":{"headers":[{"name":"From","value":"Client <client@example.test>"},{"name":"To","value":"me@example.test"},{"name":"Subject","value":"Hello there"},{"name":"Date","value":"Wed, 04 Mar 2026 09:00:00 +0000"}]}}]}
```
