import { Badge, Card, Data, Grid, Num, Stack, t, tn } from "../../kit";
import type { ReportView } from "./types/index.ts";

export function kindLabel(kind: string): string | null {
  switch (kind) {
    case "users": return t("People");
    case "clients": return t("Clients");
    case "contacts": return t("Contacts");
    case "projects": return t("Projects");
    case "tasks": return t("Tasks");
    case "rates": return t("Rates");
    case "time_entries": return t("Hours");
    case "expense_categories": return t("Expense types");
    case "expenses": return t("Expenses");
    case "invoices": return t("Bills");
    case "payments": return t("Payments");
    case "fees": return t("Fees");
    case "roles": return t("Roles");
    case "estimates": return t("Estimates");
    case "pto_types": return t("Time off types");
    case "pto_balances": return t("Time off balances");
    default: return null;
  }
}

function KindName({ kind }: { kind: string }) {
  const label = kindLabel(kind);
  return label ? <>{label}</> : <Data>{kind}</Data>;
}

function KindList({ rows }: { rows: { kind: string; count: number }[] }) {
  if (!rows.length) return <p className="muted">{t("None")}</p>;
  return (
    <ul>
      {rows.map((row) => (
        <li key={row.kind}>
          <KindName kind={row.kind} />: <Num value={row.count} />
        </li>
      ))}
    </ul>
  );
}

function InvoiceTable({ rows }: { rows: ReportView["invoice_rows_harvest"] }) {
  if (!rows.length) return <p className="muted">{t("None")}</p>;
  return (
    <div className="table-wrap" tabIndex={0}>
      <table className="cards">
        <thead>
          <tr>
            <th>{t("Currency")}</th>
            <th>{t("State")}</th>
            <th>{t("Count")}</th>
            <th>{t("Total")}</th>
            <th>{t("Tax")}</th>
            <th>{t("Paid")}</th>
            <th>{t("Owed")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={`${row.currency}-${row.state}`}>
              <td><Data>{row.currency}</Data></td>
              <td><Data>{row.state}</Data></td>
              <td><Num value={row.count} /></td>
              <td><Num value={row.total} decimals={2} /></td>
              <td><Num value={row.tax} decimals={2} /></td>
              <td><Num value={row.harvest_paid} decimals={2} /></td>
              <td><Num value={row.owed} decimals={2} /></td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ExpenseTable({ rows }: { rows: ReportView["expense_rows_harvest"] }) {
  if (!rows.length) return <p className="muted">{t("None")}</p>;
  return (
    <div className="table-wrap" tabIndex={0}>
      <table className="cards">
        <thead>
          <tr>
            <th>{t("Currency")}</th>
            <th>{t("Count")}</th>
            <th>{t("Total")}</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <tr key={row.currency}>
              <td><Data>{row.currency}</Data></td>
              <td><Num value={row.count} /></td>
              <td><Num value={row.total} decimals={2} /></td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export function ReportPanel({ view, saved }: { view: ReportView; saved: boolean }) {
  const banner = view.ok
    ? saved ? t("All checks passed.") : t("All checks passed. Nothing is saved yet.")
    : saved ? t("Some checks did not pass.") : t("Some checks did not pass. Nothing is saved yet.");
  return (
    <Stack gap="large">
      <p><Badge tone={view.ok ? "good" : "warn"}>{banner}</Badge></p>

      {view.not_saved_lines.length > 0 && (
        <Card title={t("Fix these first:")}>
          <ul>
            {view.not_saved_lines.map((line) => <li key={line}><Data>{line}</Data></li>)}
          </ul>
        </Card>
      )}

      {view.created_users_notice && (
        <p><Data>{view.created_users_notice}</Data></p>
      )}

      {view.wrong_rates.length > 0 && (
        <Card title={t("Check before you bill")}>
          <Stack>
            <p>{t("These unbilled hours use a different rate in Harvest and here.")}</p>
            <div className="table-wrap" tabIndex={0}>
              <table className="cards">
                <thead>
                  <tr>
                    <th>{t("Project")}</th>
                    <th>{t("Hours")}</th>
                    <th>{t("Harvest")}</th>
                    <th>{t("Here")}</th>
                    <th>{t("Difference")}</th>
                  </tr>
                </thead>
                <tbody>
                  {view.wrong_rates.map((row) => (
                    <tr key={row.name}>
                      <td><Data>{row.name}</Data></td>
                      <td><Num value={row.hours} /></td>
                      <td><Num value={row.harvest_value} decimals={2} /></td>
                      <td><Num value={row.local_value} decimals={2} /></td>
                      <td><Num value={row.difference} decimals={2} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p>{t("Total difference")}: <Num value={view.wrong_total} decimals={2} /></p>
          </Stack>
        </Card>
      )}

      <Grid min={14}>
        <div>
          <h3>{t("Made new")}</h3>
          <KindList rows={view.created_rows} />
        </div>
        <div>
          <h3>{t("Already here")}</h3>
          <KindList rows={view.already_there_rows} />
        </div>
        <div>
          <h3>{t("Skipped")}</h3>
          <KindList rows={view.skipped_rows} />
        </div>
      </Grid>

      <section>
        <h3>{t("Hours by year")}</h3>
        {view.hours_rows.length ? (
          <div className="table-wrap" tabIndex={0}>
            <table className="cards">
              <thead>
                <tr>
                  <th>{t("Year")}</th>
                  <th>{t("Harvest")}</th>
                  <th>{t("Here")}</th>
                  <th>{t("Difference")}</th>
                </tr>
              </thead>
              <tbody>
                {view.hours_rows.map((row) => (
                  <tr key={row.year}>
                    <td><Data>{row.year}</Data></td>
                    <td><Num value={row.harvest} /></td>
                    <td><Num value={row.here} /></td>
                    <td><Num value={row.difference} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : <p className="muted">{t("No hours.")}</p>}
        {!view.hours_ok && (
          <p><strong>{t("Hours differ for")}:</strong> <Data>{view.differing_years.join(", ")}</Data></p>
        )}
        <p>
          {t("Uninvoiced billable hours")}: {t("Harvest")} <Num value={view.uninvoiced_hours.file} />,{" "}
          {t("Here")} <Num value={view.uninvoiced_hours.database} />
          {!view.uninvoiced_hours.ok && <> — <strong>{t("These differ.")}</strong></>}
        </p>
      </section>

      {view.amount_rows.length > 0 && (
        <section>
          <h3>{t("Billable amount by year")}</h3>
          <div className="table-wrap" tabIndex={0}>
            <table className="cards">
              <thead>
                <tr>
                  <th>{t("Year")}</th>
                  <th>{t("Harvest")}</th>
                  <th>{t("Here")}</th>
                  <th>{t("Difference")}</th>
                </tr>
              </thead>
              <tbody>
                {view.amount_rows.map((row) => (
                  <tr key={row.year}>
                    <td><Data>{row.year}</Data></td>
                    <td><Num value={row.harvest} decimals={2} /></td>
                    <td><Num value={row.here} decimals={2} /></td>
                    <td><Num value={row.difference} decimals={2} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {!view.amount_ok && <p><strong>{t("The billable amounts differ.")}</strong></p>}
        </section>
      )}

      <section>
        <h3>{t("Rate differences")}</h3>
        <p>
          <Num value={view.rate_difference_count} /> ({t("Here minus Harvest")}:{" "}
          <Num value={view.rate_difference_money} decimals={2} />)
        </p>
        {view.rate_examples.length > 0 && (
          <details>
            <summary>{t("Show examples")}</summary>
            <div className="table-wrap" tabIndex={0}>
              <table className="cards">
                <thead>
                  <tr>
                    <th>{t("Date")}</th>
                    <th>{t("Hours")}</th>
                    <th>{t("Harvest rate")}</th>
                    <th>{t("Here rate")}</th>
                    <th>{t("Difference")}</th>
                  </tr>
                </thead>
                <tbody>
                  {view.rate_examples.map((row, index) => (
                    <tr key={`${row.spent_date}-${index}`}>
                      <td><Data>{row.spent_date}</Data></td>
                      <td><Num value={row.hours} /></td>
                      <td><Num value={row.harvest_rate} decimals={2} /></td>
                      <td><Num value={row.local_rate} decimals={2} /></td>
                      <td><Num value={row.money_difference} decimals={2} /></td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </details>
        )}
      </section>

      <section>
        <h3>{t("Bills")}</h3>
        <Grid min={34}>
          <div>
            <h4>{t("From Harvest")}</h4>
            <InvoiceTable rows={view.invoice_rows_harvest} />
          </div>
          <div>
            <h4>{t("Here")}</h4>
            <InvoiceTable rows={view.invoice_rows_here} />
          </div>
        </Grid>
        {!view.invoices_ok && <p><strong>{t("Bills differ.")}</strong></p>}
      </section>

      <section>
        <h3>{t("Closed bills")}</h3>
        <p>
          {t("From Harvest")}: <Num value={view.closed_harvest.count} />, {t("owed")}{" "}
          <Num value={view.closed_harvest.owed} decimals={2} />. {t("Here")}:{" "}
          <Num value={view.closed_here.count} />, {t("owed")} <Num value={view.closed_here.owed} decimals={2} />.
        </p>
        {!view.closed_ok && <p><strong>{t("Closed bills differ.")}</strong></p>}
      </section>

      <section>
        <h3>{t("Expenses")}</h3>
        <Grid min={16}>
          <div>
            <h4>{t("From Harvest")}</h4>
            <ExpenseTable rows={view.expense_rows_harvest} />
          </div>
          <div>
            <h4>{t("Here")}</h4>
            <ExpenseTable rows={view.expense_rows_here} />
          </div>
        </Grid>
        <p>
          {t("Uninvoiced billable expenses")}: {t("From Harvest")}{" "}
          <Num value={view.expense_uninvoiced_file.count} /> /{" "}
          <Num value={view.expense_uninvoiced_file.total} decimals={2} />, {t("Here")}{" "}
          <Num value={view.expense_uninvoiced_here.count} /> /{" "}
          <Num value={view.expense_uninvoiced_here.total} decimals={2} />
          {!view.expense_uninvoiced_ok && <> — <strong>{t("These differ.")}</strong></>}
        </p>
        {!view.expenses_ok && <p><strong>{t("Expenses differ.")}</strong></p>}
      </section>

      <Grid min={16}>
        <section>
          <h3>{t("Receipts")}</h3>
          <p>{t("Copied")}: <Num value={view.receipts_copied} />. {t("Missing")}: <Num value={view.receipts_missing} />.</p>
        </section>
        <section>
          <h3>{t("Fees")}</h3>
          <p>
            {t("From Harvest")}: <Num value={view.fee_file.count} /> /{" "}
            <Num value={view.fee_file.total} decimals={2} />. {t("Here")}:{" "}
            <Num value={view.fee_database.count} /> /{" "}
            <Num value={view.fee_database.total} decimals={2} />, {t("unbilled")}{" "}
            <Num value={view.fee_database.unbilled} />.
          </p>
          {!view.fees_ok && <p><strong>{t("Fees differ.")}</strong></p>}
        </section>
      </Grid>

      <section>
        <h3>{t("Retainers")}</h3>
        <p>
          {tn("{count} bill names a retainer.", "{count} bills name a retainer.", view.retainers_count, { count: view.retainers_count })}{" "}
          <Data>{view.retainers_note}</Data>
        </p>
      </section>

      {view.different_rows.length > 0 && (
        <section>
          <h3>{t("Different")}</h3>
          <div className="table-wrap" tabIndex={0}>
            <table className="cards">
              <thead>
                <tr>
                  <th>{t("Kind")}</th>
                  <th>{t("Harvest ID")}</th>
                  <th>{t("Bill")}</th>
                  <th>{t("Field")}</th>
                  <th>{t("Harvest")}</th>
                  <th>{t("Here")}</th>
                </tr>
              </thead>
              <tbody>
                {view.different_rows.map((row, index) => (
                  <tr key={`${row.kind}-${row.harvest_id}-${row.field}-${index}`}>
                    <td><KindName kind={row.kind} /></td>
                    <td><Data>{row.harvest_id}</Data></td>
                    <td>{row.bill_number ? <Data>{row.bill_number}</Data> : <span className="muted">{t("None")}</span>}</td>
                    <td><Data>{row.field}</Data></td>
                    <td>{row.harvest_value !== null ? <Data>{row.harvest_value}</Data> : <span className="muted">{t("None")}</span>}</td>
                    <td>{row.stored_value !== null ? <Data>{row.stored_value}</Data> : <span className="muted">{t("None")}</span>}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </section>
      )}

      {view.not_loaded_rows.length > 0 && (
        <section>
          <h3>{t("Not brought in yet")}</h3>
          <KindList rows={view.not_loaded_rows} />
        </section>
      )}

      {view.running_timers_count > 0 && (
        <p>{t("Running timers not copied")}: <Num value={view.running_timers_count} /></p>
      )}

      {view.warnings.length > 0 && (
        <section>
          <h3>{t("Warnings")} (<Num value={view.warnings.length} />)</h3>
          <ul>
            {view.warnings.map((warning, index) => (
              <li key={index}><Data>{warning}</Data></li>
            ))}
          </ul>
        </section>
      )}
    </Stack>
  );
}
