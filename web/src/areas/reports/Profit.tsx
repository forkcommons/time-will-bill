import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  ErrorBox,
  Hours,
  Loading,
  Money,
  PageHead,
  Row,
  Stack,
  t,
  type Field,
  type Values,
} from "../../kit";
import {
  dateFields,
  ExportLinks,
  FilterCard,
  REPORTS_API,
  SavedViews,
  useAddressFilters,
  useOptions,
} from "./parts.tsx";
import type { ProfitReport, ProfitRow } from "./types/index.ts";

const KEYS = ["start_date", "end_date"];

function MoneyOrMixed({
  value,
  currency,
  mixed,
  fallbackCurrency,
}: {
  value: number | null;
  currency: string | null;
  mixed: boolean;
  fallbackCurrency: string;
}) {
  if (mixed) return <span className="muted">{t("Mixed currencies")}</span>;
  return <Money value={value} currency={currency || fallbackCurrency} />;
}

function ProfitTableRow({ row, defaultCurrency }: { row: ProfitRow; defaultCurrency: string }) {
  const cellClass = row.margin !== null && row.margin < 0 ? "end" : "end";
  return (
    <tr>
      <td data-label={t("Project")}><Data>{row.project_name}</Data></td>
      <td data-label={t("Value of Work")} className="end"><Money value={row.work_value} currency={defaultCurrency} /></td>
      <td data-label={t("Payments Received")} className="end">
        <MoneyOrMixed
          value={row.revenue}
          currency={row.revenue_currency}
          mixed={row.revenue_mixed_currencies}
          fallbackCurrency={defaultCurrency}
        />
      </td>
      <td data-label={t("Cost of People")} className="end"><Money value={row.labor_cost} currency={defaultCurrency} /></td>
      <td data-label={t("Expenses")} className="end">
        <MoneyOrMixed
          value={row.expenses}
          currency={row.expenses_currency}
          mixed={row.expenses_mixed_currencies}
          fallbackCurrency={defaultCurrency}
        />
      </td>
      <td data-label={t("Other Costs")} className="end">
        <MoneyOrMixed
          value={row.project_costs}
          currency={row.project_costs_currency}
          mixed={row.project_costs_mixed_currencies}
          fallbackCurrency={defaultCurrency}
        />
      </td>
      <td data-label={t("Profit")} className={cellClass}>
        <MoneyOrMixed
          value={row.margin}
          currency={row.margin_currency}
          mixed={row.mixed_currencies}
          fallbackCurrency={defaultCurrency}
        />
      </td>
      <td data-label={t("Profit %")} className="end">
        {row.margin_percent === null ? (
          <span className="muted">—</span>
        ) : (
          <span data-fmt="">{row.margin_percent}%</span>
        )}
      </td>
    </tr>
  );
}

export default function ProfitPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "profit", query],
    queryFn: () => api.get<ProfitReport>(`${REPORTS_API}/profit`, params),
  });
  const fields: Field[] = dateFields(options.data);
  const data = report.data;
  const apply = (values: Values) => setFilters(values);
  return (
    <Stack gap="large">
      <PageHead
        title={t("Profit Report")}
        sub={t("Value of work minus the cost of people, expenses and other project costs")}
        back={{ to: "/reports", label: t("Reports") }}
      />
      <FilterCard fields={fields} params={params} onApply={apply} />
      <ErrorBox error={report.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          {data.unknown_cost_hours > 0 && (
            <div className="error-box" role="status">
              <Row>
                <Hours hours={data.unknown_cost_hours} />
                <span>{t("hours have no known cost, so the real profit is lower")}</span>
              </Row>
            </div>
          )}
          {data.mixed_currency && (
            <div className="error-box" role="status">
              <span>
                {t("Amounts use different currencies ({currencies}). Amounts in different currencies are not added together.", {
                  currencies: data.currencies.join(", "),
                })}
              </span>
            </div>
          )}
          <Card title={t("Profit by project")} actions={<ExportLinks base={`${REPORTS_API}/profit`} query={query} />}>
            {data.rows.length === 0 ? (
              <p className="muted">{t("No data for the selected period.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Project")}</th>
                      <th scope="col" className="end">{t("Value of Work")}</th>
                      <th scope="col" className="end">{t("Payments Received")}</th>
                      <th scope="col" className="end">{t("Cost of People")}</th>
                      <th scope="col" className="end">{t("Expenses")}</th>
                      <th scope="col" className="end">{t("Other Costs")}</th>
                      <th scope="col" className="end">{t("Profit")}</th>
                      <th scope="col" className="end">{t("Profit %")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.rows.map((row) => (
                      <ProfitTableRow key={row.project_id ?? "none"} row={row} defaultCurrency={data.default_currency} />
                    ))}
                  </tbody>
                  <tfoot>
                    <tr>
                      <td data-label={t("Totals")}><strong>{t("Totals")}</strong></td>
                      <td data-label={t("Value of Work")} className="end">
                        <MoneyOrMixed
                          value={data.totals.work_value}
                          currency={data.totals.work_value_currency}
                          mixed={data.totals.work_value === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Payments Received")} className="end">
                        <MoneyOrMixed
                          value={data.totals.revenue}
                          currency={data.totals.revenue_currency}
                          mixed={data.totals.revenue === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Cost of People")} className="end">
                        <MoneyOrMixed
                          value={data.totals.labor_cost}
                          currency={data.totals.labor_cost_currency}
                          mixed={data.totals.labor_cost === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Expenses")} className="end">
                        <MoneyOrMixed
                          value={data.totals.expenses}
                          currency={data.totals.expenses_currency}
                          mixed={data.totals.expenses === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Other Costs")} className="end">
                        <MoneyOrMixed
                          value={data.totals.project_costs}
                          currency={data.totals.project_costs_currency}
                          mixed={data.totals.project_costs === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Profit")} className="end">
                        <MoneyOrMixed
                          value={data.totals.margin}
                          currency={data.totals.margin_currency}
                          mixed={data.totals.margin === null && data.mixed_currency}
                          fallbackCurrency={data.default_currency}
                        />
                      </td>
                      <td data-label={t("Profit %")} className="end">
                        {data.totals.margin_percent === null ? (
                          <span className="muted">—</span>
                        ) : (
                          <span data-fmt="">{data.totals.margin_percent}%</span>
                        )}
                      </td>
                    </tr>
                  </tfoot>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="profit" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
