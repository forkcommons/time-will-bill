# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET https://api.trello.com/1/members/me/boards?key=KEY&token=TOKEN&filter=open\n\nHTTP/1.1 200 OK\n[{"id":"B1","name":"Trello Board","desc":"d"}]\n\nGET https://api.trello.com/1/boards/B1/cards?key=KEY&token=TOKEN&filter=open\n\nHTTP/1.1 200 OK\n[{"id":"CARD1","name":"Card one","desc":"d","idList":"L1"}]\n\nPOST https://api.trello.com/1/cards?key=KEY&token=TOKEN\nContent-Type: application/json\n\n{"name":"Task","desc":"","idList":"L1"}\n\nHTTP/1.1 200 OK\n{"id":"CARD2"}
```
