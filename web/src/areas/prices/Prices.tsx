import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Button, Card, Dialog, ErrorBox, Facts, Form, LinkButton, Loading, Money, Num, PageHead, Row, Stack, t, useToast, type Values } from "../../kit";
import { listsApi, PriceLines } from "./parts.tsx";
import type { PriceList, Repriced } from "./types/index.ts";

/** "Use today's prices for hours not billed yet": first what would change, then the change. */
function Reprice() {
  const toast = useToast();
  const client = useQueryClient();
  const [asked, setAsked] = useState<{ body: Values; result: Repriced } | null>(null);
  const [error, setError] = useState<unknown>(null);
  const apply = async () => {
    try {
      const done = await api.post<Repriced>("/api/v1/prices/reprice", { ...asked!.body, dry_run: false });
      setAsked(null);
      await client.invalidateQueries();
      toast(t("{count} entries repriced", { count: done.changed }));
    } catch (e) {
      setError(e);
    }
  };
  return (
    <Card title={t("Reprice hours not billed yet")}>
      <Form
        noGuard
        submitLabel={t("Show what would change")}
        fields={[
          { name: "only_missing", label: t("Only hours that have no price yet"), type: "switch" },
          { name: "from", label: t("From this day"), type: "date", help: t("Leave empty for all days"), showIf: (values) => !values.only_missing },
        ]}
        values={{ only_missing: true }}
        onSubmit={async (values) => {
          setError(null);
          setAsked({ body: values, result: await api.post<Repriced>("/api/v1/prices/reprice", { ...values, dry_run: true }) });
        }}
      />
      <Dialog
        title={t("Reprice hours?")}
        open={asked !== null}
        onClose={() => setAsked(null)}
        actions={<><Button onClick={() => setAsked(null)}>{t("Cancel")}</Button><Button variant="primary" onClick={() => void apply()} disabled={!asked?.result.changed}>{t("Confirm")}</Button></>}
      >
        <ErrorBox error={error} />
        {asked && (
          <Facts items={[
            [t("Entries that change"), <Num value={asked.result.changed} />],
            [t("Entries on a bill, not changed"), <Num value={asked.result.skipped_billed} />],
            [t("Entries with no price in the settings"), <Num value={asked.result.no_rate} />],
            [t("Amount now"), <Money value={asked.result.old_amount} />],
            [t("Amount after"), <Money value={asked.result.new_amount} />],
          ]} />
        )}
      </Dialog>
    </Card>
  );
}

export default function Prices() {
  const list = useQuery({ queryKey: ["prices-person"], queryFn: () => api.get<PriceList>(`${listsApi}/person`) });
  const clients = useQuery({ queryKey: ["prices-clients"], queryFn: () => api.get<{ clients: { id: number; name: string }[] }>(`${listsApi}/clients`) });
  return (
    <Stack gap="large">
      <PageHead
        title={t("Prices and costs")}
        sub={t("An hour takes the first price that fits: the person on the project, the task, the project, the client, then the person.")}
        actions={<><LinkButton to="/prices/costs">{t("Cost per person")}</LinkButton><LinkButton to="/prices/currencies">{t("Currencies")}</LinkButton></>}
      />
      <ErrorBox error={list.error ?? clients.error} />
      <Card title={t("Price per person, for all projects")}>
        <Stack>
          {list.data ? <PriceLines key={JSON.stringify(list.data.lines)} list={list.data} url={`${listsApi}/person`} lineUrl={`${listsApi}/person`} everybody={false} queryKey="prices-person" /> : <Loading />}
        </Stack>
      </Card>
      <Card title={t("Price list of a client")}>
        {clients.data && !clients.data.clients.length && <p className="muted">{t("There are no clients yet.")}</p>}
        <Row>
          {clients.data?.clients.map((c) => (
            <Link key={c.id} to={`/prices/clients/${c.id}`} data-raw="">{c.name}</Link>
          ))}
        </Row>
      </Card>
      <Reprice />
    </Stack>
  );
}
