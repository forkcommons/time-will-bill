import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  DateText,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Row,
  Stack,
  StatTile,
  t,
  tn,
  today,
  useSettings,
  type Values,
} from "../../kit";
import { expensesApi, StatusBadge } from "./parts.tsx";
import type { Dashboard as DashboardData } from "./types/index.ts";

export default function ExpenseDashboard() {
  const settings = useSettings();
  const day = today(settings.timezone);
  const [range, setRange] = useState({ start_date: `${day.slice(0, 8)}01`, end_date: day });
  const query = useQuery({
    queryKey: ["expenses", "dashboard", range],
    queryFn: () => api.get<DashboardData>(`${expensesApi}/dashboard`, range),
  });
  const d = query.data;
  const currency = settings.currency ?? "EUR";
  const counts = d
    ? ([
        ["pending", d.pending_count],
        ["approved", d.approved_count],
        ["rejected", d.rejected_count],
        ["reimbursed", d.reimbursed_count],
      ] as const)
    : [];

  return (
    <Stack gap="large">
      <PageHead
        title={t("Expense Dashboard")}
        sub={t("Overview of your expenses")}
        back={{ to: "/expenses", label: t("Expenses") }}
        actions={<LinkButton to="/expenses">{t("View all expenses")}</LinkButton>}
      />
      <Card>
        <Form
          fields={[{ name: "range", label: t("Date Range"), type: "daterange" }]}
          values={{ range: { from: range.start_date, to: range.end_date } }}
          submitLabel={t("Update")}
          noGuard
          onSubmit={(values: Values) => {
            const chosen = values.range as { from?: string; to?: string };
            setRange({ start_date: chosen.from ?? "", end_date: chosen.to ?? "" });
          }}
        />
      </Card>
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {d && (
        <>
          <Grid min={11}>
            <StatTile label={t("Total Expenses")} value={<Num value={d.total_expenses} />} />
            <StatTile
              label={t("Total Amount")}
              value={<Money value={d.total_amount} currency={currency} />}
              tone="good"
            />
            <StatTile label={t("Pending Approval")} value={<Num value={d.pending_count} />} tone="warn" />
            <StatTile
              label={t("Pending Reimbursement")}
              value={<Num value={d.pending_reimbursement} />}
              tone="info"
            />
          </Grid>
          <Grid min={18}>
            <Card title={t("By Status")}>
              <Stack>
                {counts.map(([status, count]) => (
                  <Row key={status} between>
                    <StatusBadge status={status} />
                    <Num value={count} />
                  </Row>
                ))}
              </Stack>
            </Card>
            <Card title={t("By Category")}>
              {d.category_stats.length === 0 && <p className="muted">{t("No expenses in this period")}</p>}
              {d.category_stats.length > 0 && (
                <Stack>
                  {d.category_stats.map((row) => (
                    <Row key={row.category} between>
                      <Data>{row.category}</Data>
                      <span>
                        <Money value={row.total_amount} currency={currency} />{" "}
                        <span className="muted">{tn("{count} entry", "{count} entries", row.count)}</span>
                      </span>
                    </Row>
                  ))}
                </Stack>
              )}
            </Card>
          </Grid>
          <Card
            title={t("Recent Expenses")}
            actions={<LinkButton to="/expenses" small>{t("View all expenses")}</LinkButton>}
          >
            {d.recent_expenses.length === 0 && (
              <Stack>
                <p className="muted">{t("No expenses found")}</p>
                <div>
                  <LinkButton to="/expenses/new" variant="primary">
                    {t("Create your first expense")}
                  </LinkButton>
                </div>
              </Stack>
            )}
            {d.recent_expenses.length > 0 && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Date")}</th>
                      <th scope="col">{t("Title")}</th>
                      <th scope="col">{t("Category")}</th>
                      <th scope="col" className="end">
                        {t("Amount")}
                      </th>
                      <th scope="col">{t("Status")}</th>
                      <th scope="col">{t("Actions")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {d.recent_expenses.map((e) => (
                      <tr key={e.id}>
                        <td data-label={t("Date")}>
                          <DateText value={e.expense_date} />
                        </td>
                        <td data-label={t("Title")}>
                          <Data>{e.title}</Data>
                        </td>
                        <td data-label={t("Category")}>
                          <Data>{e.category}</Data>
                        </td>
                        <td data-label={t("Amount")} className="end">
                          <Money value={e.total_amount} currency={e.currency_code} />
                        </td>
                        <td data-label={t("Status")}>
                          <StatusBadge status={e.status} />
                        </td>
                        <td data-label={t("Actions")}>
                          <LinkButton to={`/expenses/${e.id}`} small>
                            {t("View")}
                          </LinkButton>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      )}
    </Stack>
  );
}
