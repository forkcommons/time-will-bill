import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, Data, DateText, ErrorBox, Form, Loading, Money, Stack, t, useMe, useToast, type Values } from "../../kit";

interface Row {
  id: number;
  user_id: number;
  cost_rate: number;
  start_date: string | null;
  created_at: string;
  updated_at: string;
}

interface Effect {
  changed_entries: number;
  changed_hours: number;
}

/** Add, change and remove what a person costs per hour, through the prices doors. */
export default function CostRates({ userId }: { userId: string }) {
  const client = useQueryClient();
  const toast = useToast();
  const seeCosts = useMe().permissions.includes("see_costs");
  const base = `/api/v1/users/${userId}/cost-rates`;
  const rows = useQuery({ queryKey: ["cost-rates", userId], queryFn: () => api.get<{ cost_rates: Row[] }>(base) });
  const [effect, setEffect] = useState<Effect | null>(null);
  const [pending, setPending] = useState<Record<string, unknown> | null>(null);
  const [busy, setBusy] = useState(false);
  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["cost-rates", userId] }),
      client.invalidateQueries({ queryKey: ["user", userId] }),
    ]);
    await rows.refetch();
  };
  const body = (values: Values) => ({
    cost_rate: String(values.cost_rate ?? "").trim(),
    start_date: values.start_date ? String(values.start_date) : null,
  });
  const preview = async (values: Values) => {
    const sent = body(values);
    setPending(sent);
    setEffect(await api.post<Effect>(`${base}/preview`, sent));
  };
  const apply = async () => {
    if (!pending) return;
    setBusy(true);
    try {
      const done = await api.post<Effect>(`${base}/apply`, pending);
      setEffect(null);
      setPending(null);
      await refresh();
      toast(t("Saved. Changed entries: {entries}, hours: {hours}", { entries: done.changed_entries, hours: done.changed_hours }));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  const remove = async (row: Row) => {
    setBusy(true);
    try {
      await api.post(`${base}/apply`, { action: "delete", row_id: row.id });
      await refresh();
      toast(t("Saved"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Card title={t("What this person costs")}>
      <Stack>
        <p className="muted">{t("Hourly cost is used only for internal profit reporting. It never changes a bill or a price.")}</p>
        <ErrorBox error={rows.error} retry={() => void rows.refetch()} />
        {rows.isPending && <Loading />}
        {rows.data && (
          <>
            {rows.data.cost_rates.length === 0 ? (
              <p className="muted">{t("No cost rate yet.")}</p>
            ) : (
              <ul>
                {rows.data.cost_rates.map((row) => (
                  <li key={row.id} className="row">
                    <span>{row.start_date ? <DateText value={row.start_date} /> : t("From the start")}</span>
                    <Money value={row.cost_rate} />
                    {seeCosts && <Button small disabled={busy} onClick={() => void remove(row)}>{t("Remove")}</Button>}
                  </li>
                ))}
              </ul>
            )}
            {seeCosts && (
              <Form
                values={{ cost_rate: "", start_date: "" }}
                fields={[
                  { name: "cost_rate", label: t("Cost per hour"), type: "text", required: true, placeholder: t("Like 30.00") },
                  { name: "start_date", label: t("From this day"), type: "date", help: t("Leave empty to start from the beginning.") },
                ]}
                submitLabel={t("Preview change")}
                onSubmit={preview}
              />
            )}
            {seeCosts && effect && (
              <Stack gap="small">
                <p>
                  <Data>{t("Changed entries: {entries}, hours: {hours}", { entries: effect.changed_entries, hours: effect.changed_hours })}</Data>
                </p>
                <div>
                  <Button variant="primary" disabled={busy} onClick={() => void apply()}>{t("Apply change")}</Button>
                </div>
              </Stack>
            )}
          </>
        )}
      </Stack>
    </Card>
  );
}
