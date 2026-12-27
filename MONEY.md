# Money rules where the new program is right and the old one was not
The old program is the reference, except for these faults that tools/compare found (Dec 26 2026). Each gets an entry in tools/compare/known.json with exact values.
1. Half values: always half-up, away from zero, also for hours on a bill line and for prepaid hours. (Old: hours were rounded half-even on bills but half-up in reports, so a report and a bill could differ.)
2. No rounding through float. 2.675 becomes 2.68. A quantity keeps four decimals (1.005 stays 1.005); the line amount is rounded once, after quantity x price.
3. Money reports count only the part of an hour that is billed, not the part paid by prepaid hours.
4. Amounts are rounded to the decimals of their currency: JPY 0, EUR 2, BHD 3.
5. Tax is rounded once per rate group; the tax total is the sum of the printed rows. If that differs from the old total, the printed rows win, so a reader can add up the bill by hand.
6. A milestone changes its status when its tasks are done.
7. Time rounded down to zero stays as the old one does it (0 hours, not on a bill), but the timesheet says so.
8. Clock change nights: hours are the time that really passed. 01:30 to 03:30 in the night the clock goes forward is 1 hour, in the night it goes back 3 hours. (Old: 2 hours both; a running timer and a typed entry must agree.)
9. A cancelled or written-off bill owes nothing: its outstanding amount is 0. Its stored totals stay as they were printed. (Old: kept the old amount in its reply.)
10. Money paid over a bill never shows as a negative amount to pay (a minus bill stays negative): show 0 to pay and say "Paid more than the bill: X" to the office and the client (bill, list, totals, client page, portal, PDF); totals of open money never go down because of it. (Old: an overpaid bill showed a negative outstanding amount.)
