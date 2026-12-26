# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://app.asana.com/api/1.0/oauth_token\nContent-Type: application/x-www-form-urlencoded\n\ngrant_type=authorization_code&client_id=CLIENT&client_secret=SECRET&code=AUTH_CODE&redirect_uri=...\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"bearer"}\n\nGET https://app.asana.com/api/1.0/projects?workspace=W1&opt_fields=name,notes,archived\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"data":[{"gid":"AP1","name":"Asana Project","notes":"notes","archived":false}]}\n\nGET https://app.asana.com/api/1.0/tasks/AT1?opt_fields=name,notes,completed,due_on,assignee\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"data":{"gid":"AT1","name":"Asana Task","notes":"n","completed":false}}
```
