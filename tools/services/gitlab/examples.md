# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://gitlab.example.test/oauth/token\nContent-Type: application/x-www-form-urlencoded\n\nclient_id=CLIENT&client_secret=SECRET&code=AUTH_CODE&grant_type=authorization_code&redirect_uri=...\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":7200,"token_type":"Bearer"}\n\nGET https://gitlab.example.test/api/v4/projects/10/issues?state=opened&per_page=100\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n[{"id":100,"iid":1,"title":"GL issue","description":"desc","state":"opened","web_url":"https://gitlab.example.test/grp/proj/-/issues/1"}]
```
