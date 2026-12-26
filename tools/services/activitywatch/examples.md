# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET http://127.0.0.1:5600/api/0/buckets/\n\nHTTP/1.1 200 OK\n{"aw-watcher-window_host":{"client":"aw-watcher-window","type":"currentwindow","hostname":"host"}}\n\nGET http://127.0.0.1:5600/api/0/buckets/aw-watcher-window_host/events?start=2026-03-04T09%3A00%3A00.000Z&end=2026-03-04T10%3A00%3A00.000Z&limit=5000\n\nHTTP/1.1 200 OK\n[{"timestamp":"2026-03-04T09:00:00Z","duration":600,"data":{"app":"VS Code","title":"main.rs"}}]
```
