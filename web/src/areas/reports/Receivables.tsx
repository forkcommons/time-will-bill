import { useQuery } from "@tanstack/react-query";
import {
  api,
  Card,
  Data,
  DateText,
  ErrorBox,
  Grid,
  Loading,
  Money,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  type Field,
  type Values,
} from "../../kit";
import {
  choiceOptions,
  ExportLinks,
  FilterCard,
  REPORTS_API,
  SavedViews,
  useAddressFilters,
  useOptions,
} from "./parts.tsx";
import type { AgingBucket, ReceivablesInvoice, ReceivablesReport } from "./types/index.ts";

const KEYS = ["as_of", "client_id", "currency"];

function bucketLabel(bucket: AgingBucket): string {
  switch (bucket) {
    case "not_due":
      return t("Not due");
    case "days1_to30":
      return t("1-30 days");
    case "days31_to60":
      return t("31-60 days");
    case "days61_to90":
      return t("61-90 days");
    case "over90":
      return t("Over 90 days");
  }
}

function InvoiceRow({ invoice }: { invoice: ReceivablesInvoice }) {
  return (
    <tr>
      <td data-label={t("Bill")}><Data>{invoice.invoice_number}</Data></td>
      <td data-label={t("Client")}><Data>{invoice.client_name}</Data></td>
      <td data-label={t("Due")}><DateText value={invoice.due_date} /></td>
      <td data-label={t("Currency")}><Data>{invoice.currency}</Data></td>
      <td data-label={t("Total")} className="end"><Money value={invoice.total_amount} currency={invoice.currency} /></td>
      <td data-label={t("Paid")} className="end"><Money value={invoice.paid_amount} currency={invoice.currency} /></td>
      <td data-label={t("Credited")} className="end"><Money value={invoice.credited_amount} currency={invoice.currency} /></td>
      <td data-label={t("Open")} className="end"><Money value={invoice.open_amount} currency={invoice.currency} /></td>
      <td data-label={t("Age")}>{bucketLabel(invoice.bucket)}</td>
    </tr>
  );
}

export default function ReceivablesPage() {
  const options = useOptions();
  const { params, query, setFilters } = useAddressFilters(KEYS);
  const report = useQuery({
    queryKey: ["reports", "receivables", query],
    queryFn: () => api.get<ReceivablesReport>(`${REPORTS_API}/receivables`, params),
  });
  const o = options.data;
  const fields: Field[] = [
    { name: "as_of", label: t("As of"), type: "date" },
    ...(o
      ? [
          { name: "client_id", label: t("Client"), type: "choice", options: choiceOptions(o.clients) } as Field,
          {
            name: "currency",
            label: t("Currency"),
            type: "choice",
            options: o.currencies.map((code) => ({ value: code, label: code })),
          } as Field,
        ]
      : []),
  ];
  const data = report.data;
  const apply = (values: Values) => setFilters(values);
  const multiCurrency = (data?.currencies.length ?? 0) > 1;
  return (
    <Stack gap="large">
      <PageHead title={t("Receivables Aging")} sub={t("Who owes money, and how old the debt is")} back={{ to: "/reports", label: t("Reports") }} />
      <FilterCard fields={fields} params={params} onApply={apply} />
      <ErrorBox error={report.error ?? options.error} retry={() => void report.refetch()} />
      {report.isPending && <Loading />}
      {data && (
        <>
          <Grid min={10}>
            <StatTile
              label={t("Total open")}
              value={
                data.total_open_amount === null && multiCurrency
                  ? <span className="muted">{t("Mixed currencies")}</span>
                  : <Money value={data.total_open_amount} />
              }
              hint={t("On the chosen date")}
            />
            <StatTile label={t("Clients")} value={<Num value={data.rows.length} />} />
            <StatTile label={t("Open bills")} value={<Num value={data.invoices.length} />} />
            <StatTile label={t("Currencies")} value={<Num value={data.currencies.length} />} />
          </Grid>
          <Card title={t("Open amounts by client")} actions={<ExportLinks base={`${REPORTS_API}/receivables`} query={query} />}>
            {data.rows.length === 0 ? (
              <p className="muted">{t("No open bills on this date.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col">{t("Currency")}</th>
                      <th scope="col" className="end">{t("Not due")}</th>
                      <th scope="col" className="end">{t("1-30 days")}</th>
                      <th scope="col" className="end">{t("31-60 days")}</th>
                      <th scope="col" className="end">{t("61-90 days")}</th>
                      <th scope="col" className="end">{t("Over 90 days")}</th>
                      <th scope="col" className="end">{t("Total open")}</th>
                      <th scope="col" className="end">{t("Bills")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.rows.map((row) => (
                      <tr key={`${row.client_id}-${row.currency}`}>
                        <td data-label={t("Client")}><Data>{row.client_name}</Data></td>
                        <td data-label={t("Currency")}><Data>{row.currency}</Data></td>
                        <td data-label={t("Not due")} className="end"><Money value={row.not_due_amount} currency={row.currency} /></td>
                        <td data-label={t("1-30 days")} className="end"><Money value={row.days_1_30_amount} currency={row.currency} /></td>
                        <td data-label={t("31-60 days")} className="end"><Money value={row.days_31_60_amount} currency={row.currency} /></td>
                        <td data-label={t("61-90 days")} className="end"><Money value={row.days_61_90_amount} currency={row.currency} /></td>
                        <td data-label={t("Over 90 days")} className="end"><Money value={row.over_90_amount} currency={row.currency} /></td>
                        <td data-label={t("Total open")} className="end"><Money value={row.total_open_amount} currency={row.currency} /></td>
                        <td data-label={t("Bills")} className="end"><Num value={row.invoice_count} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          {data.totals.length > 0 && (
            <Card title={t("Totals by currency")}>
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Currency")}</th>
                      <th scope="col" className="end">{t("Not due")}</th>
                      <th scope="col" className="end">{t("1-30 days")}</th>
                      <th scope="col" className="end">{t("31-60 days")}</th>
                      <th scope="col" className="end">{t("61-90 days")}</th>
                      <th scope="col" className="end">{t("Over 90 days")}</th>
                      <th scope="col" className="end">{t("Total open")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.totals.map((total) => (
                      <tr key={total.currency}>
                        <td data-label={t("Currency")}><Data>{total.currency}</Data></td>
                        <td data-label={t("Not due")} className="end"><Money value={total.not_due_amount} currency={total.currency} /></td>
                        <td data-label={t("1-30 days")} className="end"><Money value={total.days_1_30_amount} currency={total.currency} /></td>
                        <td data-label={t("31-60 days")} className="end"><Money value={total.days_31_60_amount} currency={total.currency} /></td>
                        <td data-label={t("61-90 days")} className="end"><Money value={total.days_61_90_amount} currency={total.currency} /></td>
                        <td data-label={t("Over 90 days")} className="end"><Money value={total.over_90_amount} currency={total.currency} /></td>
                        <td data-label={t("Total open")} className="end"><Money value={total.total_open_amount} currency={total.currency} /></td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Card>
          )}
          <Card title={t("Open bills")}>
            {data.invoices.length === 0 ? (
              <p className="muted">{t("No open bills on this date.")}</p>
            ) : (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Bill")}</th>
                      <th scope="col">{t("Client")}</th>
                      <th scope="col">{t("Due")}</th>
                      <th scope="col">{t("Currency")}</th>
                      <th scope="col" className="end">{t("Total")}</th>
                      <th scope="col" className="end">{t("Paid")}</th>
                      <th scope="col" className="end">{t("Credited")}</th>
                      <th scope="col" className="end">{t("Open")}</th>
                      <th scope="col">{t("Age")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.invoices.map((invoice) => <InvoiceRow key={invoice.id} invoice={invoice} />)}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
          <SavedViews report="receivables" params={params} onApply={setFilters} />
        </>
      )}
    </Stack>
  );
}
