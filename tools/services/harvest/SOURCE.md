# Harvest API v2 (read from the public docs)

Read on 2026-12-26. No account was made and no request was sent to Harvest itself.

## Docs read
- https://help.getharvest.com/api-v2/ (index of resources)
- https://help.getharvest.com/api-v2/introduction/overview/general/
- https://help.getharvest.com/api-v2/introduction/overview/pagination/
- https://help.getharvest.com/api-v2/authentication-api/authentication/authentication/
- https://help.getharvest.com/api-v2/company-api/company/company/
- https://help.getharvest.com/api-v2/users-api/users/users/
- https://help.getharvest.com/api-v2/users-api/users/billable-rates/
- https://help.getharvest.com/api-v2/users-api/users/cost-rates/
- https://help.getharvest.com/api-v2/clients-api/clients/clients/
- https://help.getharvest.com/api-v2/clients-api/clients/contacts/
- https://help.getharvest.com/api-v2/projects-api/projects/projects/
- https://help.getharvest.com/api-v2/projects-api/projects/user-assignments/
- https://help.getharvest.com/api-v2/projects-api/projects/task-assignments/
- https://help.getharvest.com/api-v2/tasks-api/tasks/tasks/
- https://help.getharvest.com/api-v2/roles-api/roles/roles/
- https://help.getharvest.com/api-v2/timesheets-api/timesheets/time-entries/
- https://help.getharvest.com/api-v2/expenses-api/expenses/expense-categories/
- https://help.getharvest.com/api-v2/expenses-api/expenses/expenses/
- https://help.getharvest.com/api-v2/invoices-api/invoices/invoices/
- https://help.getharvest.com/api-v2/invoices-api/invoices/invoice-payments/
- https://help.getharvest.com/api-v2/estimates-api/estimates/estimates/
- https://help.getharvest.com/api-v2/pto-api/pto/time-off-balances/ (and the pto/types page linked from the index)

API version: v2, base address `https://api.harvestapp.com/v2`.

## What we use
- Read-only GET requests only. This program never changes Harvest.
- Personal access token in `Authorization: Bearer <token>`, the account number in `Harvest-Account-Id`, and a `User-Agent`. The docs also allow the token in the query string; we do not use that.
- `GET /users/me` first: the token must belong to an administrator (`access_roles` has `administrator`, or the old `is_admin` true). We stop before writing files when it does not.
- `GET /company`, `/users`, `/users/{id}/billable_rates`, `/users/{id}/cost_rates`, `/clients`, `/contacts`, `/projects`, `/user_assignments`, `/task_assignments`, `/tasks`, `/roles`, `/time_entries`, `/expense_categories`, `/expenses`, `/invoices`, `/invoices/{id}/payments`, `/estimates`, `/pto/types`, `/pto/balances`.
- Lists ask for `per_page=2000` (the documented maximum). The next page is taken from `links.next`; we never build a page address ourselves, and we refuse a link that leaves the API address, or repeats.
- Invoice PDF: the docs say to add `.pdf` to the public web invoice address, built from the company `base_uri` and the invoice `client_key`. Expense receipts: the `receipt.url` and `receipt.file_name` of the expense. File downloads send no token and no account header, as in the old program.

## Limits and errors in the docs
- General requests: 100 requests per 15 seconds. Reports: 100 per 15 minutes.
- 200 / 201 success, 403 forbidden, 404 not found, 422 bad parameters (for example `per_page` too large), 429 throttled with the wait time in the `Retry-After` header, 500 server error.
- The docs do not name 401 in the status table, but authentication fails with 401 when the token or account number is wrong; we treat 401 as a wrong account number or token. 403/404 on an optional list (roles, estimates, expenses, cost rates, expense categories, time off) is kept as "not available" and the copy goes on.
- Missing or unusual `User-Agent` can get 400 or connection trouble. The docs ask for an app name and a way to contact the maker. The old program sent `time-will-bill-move-in`; this area sends the same text, so it does not carry an e-mail address.

## Doubts
- The docs say the token may also go in the query string. We keep it in the header only so it does not appear in logs or copied addresses.
- The docs do not promise a fixed list of roles or that `/pto/types` and `/pto/balances` keep their names, so both are optional: a 403/404 is recorded in the manifest and is not a failed copy.
- The docs describe cursor links (`links.next`). Our page walk follows any link in `links.next` with the same scheme, host and port; it does not read `next_page` or `page`.
- `core::http` follows up to 5 redirects itself and has no switch to refuse a redirect. The old program refused redirects and allowed at most 3 for bill files. This area checks each address before it calls, but it cannot see and count a redirect that `core::http` follows. Listed under SHARED in the report.
- `core::http` has a 20 MB reply limit; the old file limit was 25 MB. A reply over the limit comes back as a bad reply and is reported as a file that is too large.
