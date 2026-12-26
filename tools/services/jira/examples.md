# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET https://jira.example.test/rest/api/3/myself\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"displayName":"Jira User"}\n\nGET https://jira.example.test/rest/api/3/search?jql=assignee%20%3D%20currentUser()&maxResults=100&fields=summary,description,status,project\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"issues":[{"id":"10001","key":"PROJ-1","fields":{"summary":"Fix login","description":{"content":[{"content":[{"text":"Details"}]}]},"status":{"name":"In Progress"},"project":{"key":"PROJ"}}}]}\n\nPOST /api/v1/integrations/jira/webhook\nX-Hub-Signature-256: sha256=<hex>\nContent-Type: application/json\n\n{"webhookEvent":"jira:issue_updated","issue":{"key":"PROJ-1"}}\n\nHTTP/1.1 200 OK\n{"success":true,"results":[{"integration_id":1,"success":true,"message":"Synced issue PROJ-1"}]}
```
