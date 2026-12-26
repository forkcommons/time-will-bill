# Toggl Track API examples (made up, in the documented shape)

## Sign-in (Basic Auth with an API token)
```
Authorization: Basic <base64("made-up-token:api_token")>
Content-Type: application/json
```

## List time entries
Request:
```
GET /api/v9/me/time_entries?start_date=2026-01-01&end_date=2026-01-31
Authorization: Basic <base64("made-up-token:api_token")>
Content-Type: application/json
```
Reply `200`:
```json
[
  {
    "id": 1001,
    "workspace_id": 42,
    "project_id": 7,
    "project_name": "Example Project",
    "description": "Example work",
    "start": "2026-01-05T09:00:00+00:00",
    "stop": "2026-01-05T10:30:00+00:00",
    "duration": 5400,
    "tags": ["example", "work"],
    "billable": true,
    "user_id": 9,
    "at": "2026-01-05T10:30:05+00:00"
  },
  {
    "id": 1002,
    "workspace_id": 42,
    "project_id": 7,
    "project_name": "Example Project",
    "description": "Running timer",
    "start": "2026-01-06T09:00:00+00:00",
    "stop": null,
    "duration": -1,
    "tags": null,
    "billable": true,
    "user_id": 9,
    "at": "2026-01-06T09:05:00+00:00"
  }
]
```

## List projects in a workspace
Request:
```
GET /api/v9/workspaces/42/projects
Authorization: Basic <base64("made-up-token:api_token")>
Content-Type: application/json
```
Reply `200`:
```json
[
  {
    "id": 7,
    "workspace_id": 42,
    "name": "Example Project",
    "client_id": 3,
    "client_name": "Example Client",
    "billable": true,
    "active": true,
    "status": "active"
  }
]
```

## Documented errors
```json
403 "User does not have access to this resource."
500 "Internal Server Error"
```
(The body is text, not JSON.)
