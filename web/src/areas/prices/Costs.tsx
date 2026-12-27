import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, DateText, Dialog, ErrorBox, Facts, Form, Hours, Loading, Money, Num, PageHead, Stack, t, useMe, useToast } from "../../kit";
import { people } from "./parts.tsx";
import type { CostChange, CostEffect, CostRow } from "./types/index.ts";

/** Cost per person with start dates: every change first shows how many hours it reaches. */
export default function Costs() {
  const client = useQueryClient();
  const toast = useToast();
  const seeCosts = useMe().permissions.includes("see_costs");
  const [chosen, setChosen] = useState("");
  const [asked, setAsked] = useState<{ change: CostChange; effect: CostEffect } | null>(null);
  const [error, setError] = useState<unknown>(null);
  const persons = useQuery({ queryKey: ["prices-people"], queryFn: () => api.get<{ people: { id: number; name: string }[] }>("/api/v1/price-lists/people") });
  const user = chosen || String(persons.data?.people[0]?.id ?? "");
  const base = `/api/v1/users/${user}/cost-rates`;
  const rows = useQuery({ queryKey: ["prices-costs", user], queryFn: () => api.get<{ cost_rates: CostRow[] }>(base), enabled: user !== "" });

  const ask = async (change: CostChange) => {
    setError(null);
    setAsked({ change, effect: await api.post<CostEffect>(`${base}/preview`, change) });
  };
  const apply = async () => {
    try {
      const done = await api.post<CostEffect>(`${base}/apply`, asked!.change);
      const removed = asked!.change.action === "delete";
      setAsked(null);
      await client.invalidateQueries({ queryKey: ["prices-costs"] });
      toast(removed ? t("Cost row removed. {count} time entries updated.", { count: done.changed_entries }) : t("Cost rate saved. {count} time entries updated.", { count: done.changed_entries }));
    } catch (e) {
      setError(e);
    }
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Cost per person")} sub={t("What an hour of a person costs the office, from a start date on.")} back={{ to: "/prices", label: t("Prices and costs") }} />
      <ErrorBox error={persons.error ?? rows.error ?? error} />
      {!persons.data ? <Loading /> : (
        <Card>
          <Stack>
            <label className="field">
              <span>{t("Person")}</span>
              <select data-raw="" value={user} onChange={(e) => setChosen(e.target.value)}>
                {people(persons.data.people).map((p) => <option key={p.value} value={p.value}>{p.label}</option>)}
              </select>
            </label>
            {rows.data && !rows.data.cost_rates.length && <p className="muted">{t("No cost is set for this person. Their hours have an unknown cost.")}</p>}
            {!!rows.data?.cost_rates.length && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr><th>{t("Valid from")}</th><th className="end">{t("Cost per hour")}</th><th className="end">{t("Actions")}</th></tr>
                  </thead>
                  <tbody>
                    {rows.data.cost_rates.map((row) => (
                      <tr key={row.id}>
                        <td data-label={t("Valid from")}>{row.start_date ? <DateText value={row.start_date} /> : t("Always")}</td>
                        <td className="end" data-label={t("Cost per hour")}><Money value={row.cost_rate} /></td>
                        <td className="end" data-label={t("Actions")}>
                          {seeCosts && <Button small variant="danger" onClick={() => void ask({ action: "delete", row_id: row.id }).catch(setError)}>{t("Delete")}</Button>}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Stack>
        </Card>
      )}
      {seeCosts && user !== "" && (
        <Card title={t("Set a cost")}>
          <Form
            key={user}
            noGuard
            submitLabel={t("Show what would change")}
            fields={[
              { name: "cost_rate", label: t("Cost per hour"), type: "money", required: true },
              { name: "start_date", label: t("Valid from"), type: "date", help: t("Leave empty for all days") },
            ]}
            onSubmit={(values) => ask({ action: "save", cost_rate: String(values.cost_rate), start_date: (values.start_date as string | null) ?? "" })}
          />
        </Card>
      )}
      <Dialog
        title={t("Change hours?")}
        open={asked !== null}
        onClose={() => setAsked(null)}
        actions={<><Button onClick={() => setAsked(null)}>{t("Cancel")}</Button><Button variant="primary" onClick={() => void apply()}>{t("Confirm")}</Button></>}
      >
        <Stack>
          <p>{t("The cost of these hours is saved again, also of hours on a bill. No price and no bill changes.")}</p>
          {asked && <Facts items={[[t("Time entries"), <Num value={asked.effect.changed_entries} />], [t("Hours"), <Hours hours={asked.effect.changed_hours} />]]} />}
        </Stack>
      </Dialog>
    </Stack>
  );
}
