import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Grid,
  LinkButton,
  Loading,
  Money,
  Num,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import ActivityDialog from "./ActivityDialog.tsx";
import { activityStatusLabel, activityTypeLabel, leadsApi, LeadStatusBadge, numberOrNull, stageOptions } from "./parts.tsx";
import type { EmailThread, Lead, LeadActivity } from "./types/index.ts";

interface ClientOption {
  id: number;
  name: string;
}

export default function LeadDetail() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [activityOpen, setActivityOpen] = useState(false);
  const [clientOpen, setClientOpen] = useState(false);
  const [dealOpen, setDealOpen] = useState(false);
  const [lostOpen, setLostOpen] = useState(false);
  const lead = useQuery({
    queryKey: ["leads", "one", id],
    queryFn: () => api.get<{ lead: Lead }>(`${leadsApi}/${encodeURIComponent(id)}`),
  });
  const activities = useQuery({
    queryKey: ["leads", "activities", id],
    queryFn: () => api.get<{ activities: LeadActivity[] }>(`${leadsApi}/${encodeURIComponent(id)}/activities`),
  });
  const threads = useQuery({
    queryKey: ["leads", "threads", id],
    queryFn: () => api.get<{ email_threads: EmailThread[] }>(`${leadsApi}/${encodeURIComponent(id)}/email-threads`),
  });
  const clients = useQuery({
    queryKey: ["clients", "options"],
    queryFn: () => api.get<{ clients: ClientOption[] }>("/api/v1/clients/options"),
    enabled: dealOpen,
  });
  useLive("lead.", () => void lead.refetch());
  if (lead.error) return <ErrorBox error={lead.error} retry={() => void lead.refetch()} />;
  if (!lead.data) return <Loading />;
  const item = lead.data.lead;
  const list = activities.data?.activities ?? [];

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["leads"] });
  };
  const convertClient = async (name: unknown) => {
    const reply = await api.post<{ client: { id: number } }>(`${leadsApi}/${item.id}/convert-to-client`, {
      name: typeof name === "string" && name.trim() ? name.trim() : null,
    });
    await refresh();
    toast(t("Lead converted to client successfully"));
    setClientOpen(false);
    await navigate(`/clients/${reply.client.id}`);
  };
  const convertDeal = async (values: Record<string, unknown>) => {
    const reply = await api.post<{ deal: { id: number } }>(`${leadsApi}/${item.id}/convert-to-deal`, {
      name: values.name,
      client_id: numberOrNull(values.client_id),
      stage: values.stage,
      probability: numberOrNull(values.probability) ?? 50,
      expected_close_date: values.expected_close_date || null,
      description: values.description,
    });
    await refresh();
    toast(t("Lead converted to deal successfully"));
    setDealOpen(false);
    await navigate(`/deals/${reply.deal.id}`);
  };
  const markLost = async () => {
    await api.post(`${leadsApi}/${item.id}/mark-lost`, {});
    await refresh();
    toast(t("Lead marked as lost"));
    setLostOpen(false);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={item.full_name}
        raw
        sub={
          <>
            <span data-raw="">{item.company_name ?? item.title ?? t("Lead")}</span> · <LeadStatusBadge status={item.status} />
          </>
        }
        back={{ to: "/leads", label: t("Leads") }}
        actions={
          <>
            <LinkButton to={`/leads/${item.id}/edit`} variant="primary">{t("Edit")}</LinkButton>
            <Button onClick={() => setActivityOpen(true)}>{t("Add Activity")}</Button>
            {!item.is_converted && !item.is_lost && (
              <>
                <Button onClick={() => setClientOpen(true)}>{t("Convert to Client")}</Button>
                <Button onClick={() => setDealOpen(true)}>{t("Convert to Deal")}</Button>
                <Button variant="danger" onClick={() => setLostOpen(true)}>{t("Mark Lost")}</Button>
              </>
            )}
          </>
        }
      />

      <Grid min={18}>
        <Card title={t("Lead Details")}>
          <Facts
            items={[
              [t("Company"), <span data-raw="">{item.company_name ?? "—"}</span>],
              [t("Email"), <span data-raw="">{item.email ?? "—"}</span>],
              [t("Phone"), <span data-raw="">{item.phone ?? "—"}</span>],
              [t("Title"), <span data-raw="">{item.title ?? "—"}</span>],
              [t("Source"), <span data-raw="">{item.source ?? "—"}</span>],
              [t("Status"), <LeadStatusBadge status={item.status} />],
              [t("Score"), <Num value={item.score} />],
              [
                t("Estimated Value"),
                item.estimated_value === null ? "—" : <Money value={item.estimated_value} currency={item.currency_code} />,
              ],
              [t("Owner"), <span data-raw="">{item.owner_name ?? "—"}</span>],
              [t("Created"), <DateText value={item.created_at} />],
              ...(item.converted_to_client_id
                ? [[t("Client"), <Link to={`/clients/${item.converted_to_client_id}`}>{t("Open client")}</Link>] as [string, React.ReactNode]]
                : []),
              ...(item.converted_to_deal_id
                ? [[t("Deal"), <Link to={`/deals/${item.converted_to_deal_id}`}>{t("Open deal")}</Link>] as [string, React.ReactNode]]
                : []),
            ]}
          />
        </Card>
        <Card title={t("Notes")}>
          <Stack gap="small">
            {item.notes ? <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{item.notes}</p> : <p className="muted">{t("No notes yet")}</p>}
            {item.tags.length > 0 && (
              <div>
                <h3>{t("Tags")}</h3>
                <div className="row">
                  {item.tags.map((tag) => (
                    <Badge key={tag}>{tag}</Badge>
                  ))}
                </div>
              </div>
            )}
          </Stack>
        </Card>
      </Grid>

      <Card
        title={t("Activity")}
        actions={<Button small onClick={() => setActivityOpen(true)}>{t("Add Activity")}</Button>}
      >
        {list.length === 0 ? (
          <EmptyState title={t("No activities recorded yet")} text={t("Add the first activity to keep track of this lead.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Subject")}</th>
                <th scope="col">{t("Type")}</th>
                <th scope="col">{t("Date")}</th>
                <th scope="col">{t("Status")}</th>
              </tr>
            </thead>
            <tbody>
              {list.map((a) => (
                <tr key={a.id}>
                  <td data-label={t("Subject")}>
                    <strong data-raw="">{a.subject ?? activityTypeLabel(a.type)}</strong>
                    {a.description && <div className="muted" data-raw="" style={{ whiteSpace: "pre-wrap" }}>{a.description}</div>}
                    {a.created_by_name && <div className="muted">{t("by {name}", { name: a.created_by_name })}</div>}
                  </td>
                  <td data-label={t("Type")}><Badge>{activityTypeLabel(a.type)}</Badge></td>
                  <td data-label={t("Date")}>
                    <DateText value={a.activity_date} />
                    {a.due_date && (
                      <div className="muted">{t("Due")} <DateText value={a.due_date} /></div>
                    )}
                  </td>
                  <td data-label={t("Status")}><Badge>{a.status ? activityStatusLabel(a.status) : "—"}</Badge></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>

      {(threads.data?.email_threads.length ?? 0) > 0 && (
        <Card title={t("Synced Emails")}>
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Subject")}</th>
                <th scope="col">{t("Provider")}</th>
                <th scope="col">{t("Last Message")}</th>
                <th scope="col" className="end">{t("Messages")}</th>
              </tr>
            </thead>
            <tbody>
              {threads.data!.email_threads.map((thread) => (
                <tr key={thread.id}>
                  <td data-label={t("Subject")}>
                    <span data-raw="">{thread.subject ?? t("(no subject)")}</span>
                    {thread.snippet && <div className="muted" data-raw="">{thread.snippet}</div>}
                    {thread.participants.length > 0 && <div className="muted" data-raw="">{thread.participants.join(", ")}</div>}
                  </td>
                  <td data-label={t("Provider")}><span data-raw="">{thread.provider}</span></td>
                  <td data-label={t("Last Message")}><DateText value={thread.last_message_at} /></td>
                  <td data-label={t("Messages")} className="end">
                    <Num value={thread.message_count} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      )}

      <ActivityDialog kind="lead" parentId={String(item.id)} open={activityOpen} onClose={() => setActivityOpen(false)} />

      <Dialog
        open={clientOpen}
        title={t("Convert to Client")}
        onClose={() => setClientOpen(false)}
      >
        <p>{t("This will create a new client and primary contact from this lead, then mark the lead as converted.")}</p>
        <Form
          noGuard
          fields={[{ name: "name", label: t("Client Name"), type: "text", help: t("Leave empty to use the company or the full name") }]}
          values={{ name: item.company_name ?? item.full_name }}
          submitLabel={t("Convert to Client")}
          cancelLabel={t("Cancel")}
          onCancel={() => setClientOpen(false)}
          onSubmit={(values) => convertClient(values.name)}
        />
      </Dialog>

      <Dialog open={dealOpen} title={t("Convert to Deal")} onClose={() => setDealOpen(false)}>
        <Form
          noGuard
          fields={[
            { name: "name", label: t("Deal Name"), type: "text", required: true },
            {
              name: "client_id",
              label: t("Client"),
              type: "choice",
              placeholder: t("Select Client"),
              options: (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })),
            },
            { name: "stage", label: t("Stage"), type: "choice", required: true, options: stageOptions() },
            { name: "probability", label: t("Win Probability (%)"), type: "number", required: true },
            { name: "expected_close_date", label: t("Expected Close Date"), type: "date" },
            { name: "description", label: t("Description"), type: "textarea" },
          ]}
          values={{
            name: `Deal: ${item.display_name}`,
            client_id: "",
            stage: "prospecting",
            probability: 50,
            expected_close_date: "",
            description: item.notes ?? "",
          }}
          submitLabel={t("Convert to Deal")}
          cancelLabel={t("Cancel")}
          onCancel={() => setDealOpen(false)}
          onSubmit={convertDeal}
        />
      </Dialog>

      <Dialog
        open={lostOpen}
        title={t("Mark Lost")}
        onClose={() => setLostOpen(false)}
        actions={
          <>
            <Button onClick={() => setLostOpen(false)}>{t("Cancel")}</Button>
            <Button variant="danger" onClick={() => void markLost()}>{t("Mark Lost")}</Button>
          </>
        }
      >
        <p>{t("Mark this lead as lost?")}</p>
      </Dialog>
    </Stack>
  );
}
