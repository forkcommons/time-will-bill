# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://github.com/login/oauth/access_token\nAccept: application/json\nContent-Type: application/x-www-form-urlencoded\n\nclient_id=CLIENT&client_secret=SECRET&code=AUTH_CODE&redirect_uri=...\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","token_type":"bearer","scope":"repo"}\n\nGET https://api.github.com/user\nAuthorization: token ACCESS\nAccept: application/vnd.github+json\n\nHTTP/1.1 200 OK\n{"login":"ghuser","name":"GH User"}\n\nPOST /api/integrations/github/webhook\nX-GitHub-Event: issues\nX-Hub-Signature-256: sha256=<hex>\n\n{"action":"opened","issue":{"number":7,"title":"Fix it","body":"details"}}\n\nHTTP/1.1 200 OK\n{"ok":true,"task_id":1}
```
