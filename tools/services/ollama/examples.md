# Ollama example (made up)

Request:

```http
POST http://127.0.0.1:11434/v1/chat/completions
Content-Type: application/json

{
  "model": "llama3.1",
  "messages": [
    {"role": "system", "content": "Reply with a short confirmation only."},
    {"role": "user", "content": "Say Time Will Bill AI helper is connected."}
  ],
  "temperature": 0.2,
  "max_tokens": 40
}
```

Reply:

```json
{
  "id": "chatcmpl-ollama-1",
  "object": "chat.completion",
  "created": 1741569952,
  "model": "llama3.1",
  "choices": [
    {
      "index": 0,
      "message": {"role": "assistant", "content": "Connected."},
      "finish_reason": "stop"
    }
  ]
}
```

Vision part of a receipt request (one content part of `messages[1].content`):

```json
{"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw0KGgo="}}
```
