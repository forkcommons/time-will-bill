import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Card, DateText, ErrorBox, Form, Hours, Loading, Money, Num, PageHead, Stack, t, useCan, useToast } from "../../kit";
import { codes, listsApi, PriceLines } from "./parts.tsx";
import type { PrepaidState, PriceList } from "./types/index.ts";

function Prepaid({ clientId }: { clientId: string }) {
  const state = useQuery({ queryKey: ["prices-prepaid", clientId], queryFn: () => api.get<PrepaidState>(`/api/v1/clients/${clientId}/prepaid`) });
  const data = state.data;
  if (!data) return <ErrorBox error={state.error} />;
  return (
    <Card title={t("Prepaid hours")}>
      {!data.periods.length ? (
        <p className="muted">{t("This client has no prepaid hours.")}</p>
      ) : (
        <Stack>
          <p><Hours hours={data.plan_hours} /> {t("each month, starting on day")} <Num value={data.reset_day} /></p>
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr><th>{t("Month from")}</th><th className="end">{t("Plan")}</th><th className="end">{t("Used")}</th><th className="end">{t("Left")}</th></tr>
              </thead>
              <tbody>
                {data.periods.map((p) => (
                  <tr key={p.month}>
                    <td data-label={t("Month from")}><DateText value={p.month} /></td>
                    <td className="end" data-label={t("Plan")}><Hours hours={p.plan_hours} /></td>
                    <td className="end" data-label={t("Used")}><Hours hours={p.consumed_hours} /></td>
                    <td className="end" data-label={t("Left")}><Hours hours={p.remaining_hours} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </Stack>
      )}
    </Card>
  );
}

export default function ClientPrices() {
  const { id = "" } = useParams();
  const can = useCan();
  const toast = useToast();
  const client = useQueryClient();
  const list = useQuery({ queryKey: ["prices-client", id], queryFn: () => api.get<PriceList>(`${listsApi}/clients/${id}`) });
  const data = list.data;
  if (!data) return list.error ? <ErrorBox error={list.error} /> : <Loading />;
  return (
    <Stack gap="large">
      <PageHead title={data.name ?? ""} raw sub={t("Price list of this client")} back={{ to: "/prices", label: t("Prices and costs") }} />
      <Card title={t("Prices with dates")}>
        <Stack>
          {data.default_hourly_rate !== null && (
            <p className="muted">{t("Where no line holds, the price of the client applies:")} <Money value={data.default_hourly_rate} currency={data.currency_code} /></p>
          )}
          <PriceLines key={JSON.stringify(data.lines)} list={data} url={`${listsApi}/clients/${id}`} lineUrl={`${listsApi}/client-lines`} everybody queryKey="prices-client" />
        </Stack>
      </Card>
      {can("edit_clients") && (
        <Card title={t("Currency")}>
          <Form
            key={data.own_currency ?? ""}
            noGuard
            fields={[{ name: "currency_code", label: t("Currency of this client"), type: "choice", options: codes(data.currencies), help: t("Leave empty to use the currency of the office") }]}
            values={{ currency_code: data.own_currency }}
            onSubmit={async (values) => {
              await api.put(`/api/v1/clients/${id}/price-currency`, values);
              await client.invalidateQueries({ queryKey: ["prices-client"] });
              toast(t("Currency saved"));
            }}
          />
        </Card>
      )}
      <Prepaid clientId={id} />
    </Stack>
  );
}
