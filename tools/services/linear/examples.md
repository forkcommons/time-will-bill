# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://api.linear.app/graphql\nAuthorization: API_KEY\nContent-Type: application/json\n\n{"query":"query { viewer { id name } }","variables":{}}\n\nHTTP/1.1 200 OK\n{"data":{"viewer":{"id":"U1","name":"Lin User"}}}\n\nPOST https://api.linear.app/graphql\nAuthorization: API_KEY\nContent-Type: application/json\n\n{"query":"query SyncIssues($after: String) { issues(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { id identifier title url team { key name } state { name } } } }","variables":{"after":null}}\n\nHTTP/1.1 200 OK\n{"data":{"issues":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[{"id":"LIN1","identifier":"LIN-1","title":"Linear issue","url":"https://linear.app/x","team":{"key":"ENG","name":"Engineering"},"state":{"name":"Done"}}]}}}
```
