# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://login.microsoftonline.com/common/oauth2/v2.0/token\nContent-Type: application/x-www-form-urlencoded\n\nclient_id=CLIENT&client_secret=SECRET&code=AUTH_CODE&redirect_uri=...&grant_type=authorization_code&scope=ChannelMessage.Send%20Chat.ReadWrite%20offline_access%20User.Read\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"Bearer"}\n\nGET https://graph.microsoft.com/v1.0/me/joinedTeams\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n{"value":[{"id":"team1"}]}\n\nPOST /api/integrations/teams/bot/messages\nAuthorization: Bearer BOT_TOKEN\nContent-Type: application/json\n\n{"type":"message","id":"a1","conversation":{"id":"conv-1"},"from":{"email":"member1@example.test"},"text":"<at>Time Will Bill</at> /tt status"}\n\nHTTP/1.1 200 OK\n{"type":"message","text":"No active timer.","attachments":[{"contentType":"application/vnd.microsoft.card.adaptive","content":{"type":"AdaptiveCard","version":"1.4","body":[{"type":"TextBlock","text":"No active timer.","wrap":true}]}}]}
```
