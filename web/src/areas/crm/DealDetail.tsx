import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useParams } from "react-router";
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
  useCan,
  useLive,
  useToast,
} from "../../kit";
import ActivityDialog from "./ActivityDialog.tsx";
import {
  activityStatusLabel,
  activityTypeLabel,
  dealsApi,
  DealStatusBadge,
  StageBadge,
} from "./parts.tsx";
import type { Deal, DealActivity, EmailThread } from "./types/index.ts";

export default function DealDetail() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const can = useCan();
  const [activityOpen, setActivityOpen] = useState(false);
  const [wonOpen, setWonOpen] = useState(false);
  const [lostOpen, setLostOpen] = useState(false);
  const deal = useQuery({
    queryKey: ["deals", "one", id],
    queryFn: () => api.get<{ deal: Deal }>(`${dealsApi}/${encodeURIComponent(id)}`),
  });
  const activities = useQuery({
    queryKey: ["deals", "activities", id],
    queryFn: () => api.get<{ activities: DealActivity[] }>(`${dealsApi}/${encodeURIComponent(id)}/activities`),
  });
  const threads = useQuery({
    queryKey: ["deals", "threads", id],
    queryFn: () => api.get<{ email_threads: EmailThread[] }>(`${dealsApi}/${encodeURIComponent(id)}/email-threads`),
  });
  useLive("deal.", () => void deal.refetch());
  if (deal.error) return <ErrorBox error={deal.error} retry={() => void deal.refetch()} />;
  if (!deal.data) return <Loading />;
  const item = deal.data.deal;
  const list = activities.data?.activities ?? [];

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["deals"] });
  };
  const closeWon = async (values: Record<string, unknown>) => {
    await api.post(`${dealsApi}/${item.id}/close-won`, { close_date: values.close_date || null });
    await refresh();
    toast(t("Deal closed as won"));
    setWonOpen(false);
  };
  const closeLost = async (values: Record<string, unknown>) => {
    await api.post(`${dealsApi}/${item.id}/close-lost`, {
      loss_reason: values.loss_reason || null,
      close_date: values.close_date || null,
    });
    await refresh();
    toast(t("Deal closed as lost"));
    setLostOpen(false);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={item.name}
        raw
        sub={
          <>
            <span data-raw="">{item.client_name ?? t("Deal")}</span> · <StageBadge stage={item.stage} />{" "}
            <DealStatusBadge status={item.status} />
          </>
        }
        back={{ to: "/deals", label: t("Deals") }}
        actions={
          <>
            <LinkButton to={`/deals/${item.id}/edit`} variant="primary">{t("Edit")}</LinkButton>
            <Button onClick={() => setActivityOpen(true)}>{t("Add Activity")}</Button>
            <LinkButton to="/deals/pipeline">{t("Pipeline")}</LinkButton>
            {item.is_open && (
              <>
                <Button onClick={() => setWonOpen(true)}>{t("Close Won")}</Button>
                <Button variant="danger" onClick={() => setLostOpen(true)}>{t("Close Lost")}</Button>
              </>
            )}
          </>
        }
      />

      <Grid min={18}>
        <Card title={t("Deal Information")}>
          <Facts
            items={[
              [
                t("Client"),
                item.client_id && item.client_name ? (
                  <Link to={`/clients/${item.client_id}`}>{item.client_name}</Link>
                ) : (
                  <span className="muted">—</span>
                ),
              ],
              [t("Contact"), <span data-raw="">{item.contact_name ?? "—"}</span>],
              [t("Stage"), <StageBadge stage={item.stage} />],
              [t("Status"), <DealStatusBadge status={item.status} />],
              [
                t("Value"),
                item.value === null ? "—" : <Money value={item.value} currency={item.currency_code} />,
              ],
              [t("Probability"), item.probability === null ? "—" : <span data-fmt="">{item.probability}%</span>],
              [t("Weighted Value"), <Money value={item.weighted_value} currency={item.currency_code} />],
              [t("Expected Close"), <DateText value={item.expected_close_date} />],
              [t("Actual Close"), <DateText value={item.actual_close_date} />],
              [t("Owner"), <span data-raw="">{item.owner_name ?? "—"}</span>],
              [
                t("Related Lead"),
                item.lead_id ? <Link to={`/leads/${item.lead_id}`}>{item.lead_name ?? t("Open lead")}</Link> : <span className="muted">—</span>,
              ],
              [t("Created"), <DateText value={item.created_at} />],
              [t("Updated"), <DateText value={item.updated_at} />],
            ]}
          />
        </Card>
        <Card
          title={t("Details")}
          actions={can("view_audit_logs") ? <LinkButton to={`/audit-logs/entity/deal/${item.id}`} small>{t("View full history")}</LinkButton> : undefined}
        >
          <Stack>
            <div>
              <h3>{t("Description")}</h3>
              {item.description ? (
                <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{item.description}</p>
              ) : (
                <p className="muted">{t("No description")}</p>
              )}
            </div>
            <div>
              <h3>{t("Notes")}</h3>
              {item.notes ? <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{item.notes}</p> : <p className="muted">{t("No notes yet")}</p>}
            </div>
            {item.status === "lost" && item.loss_reason && (
              <div>
                <h3>{t("Loss Reason")}</h3>
                <p data-raw="">{item.loss_reason}</p>
              </div>
            )}
          </Stack>
        </Card>
      </Grid>

      <Card title={t("Activity")} actions={<Button small onClick={() => setActivityOpen(true)}>{t("Add Activity")}</Button>}>
        {list.length === 0 ? (
          <EmptyState title={t("No activities recorded yet")} text={t("Add the first activity to keep track of this deal.")} />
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
                  <td data-label={t("Messages")} className="end"><Num value={thread.message_count} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      )}

      <ActivityDialog kind="deal" parentId={String(item.id)} open={activityOpen} onClose={() => setActivityOpen(false)} />

      <Dialog open={wonOpen} title={t("Close Won")} onClose={() => setWonOpen(false)}>
        <Form
          noGuard
          fields={[{ name: "close_date", label: t("Close Date"), type: "date", help: t("Leave empty for today") }]}
          values={{ close_date: "" }}
          submitLabel={t("Close Won")}
          cancelLabel={t("Cancel")}
          onCancel={() => setWonOpen(false)}
          onSubmit={closeWon}
        />
      </Dialog>

      <Dialog open={lostOpen} title={t("Close Lost")} onClose={() => setLostOpen(false)}>
        <Form
          noGuard
          fields={[
            { name: "loss_reason", label: t("Loss Reason"), type: "text" },
            { name: "close_date", label: t("Close Date"), type: "date", help: t("Leave empty for today") },
          ]}
          values={{ loss_reason: "", close_date: "" }}
          submitLabel={t("Close Lost")}
          cancelLabel={t("Cancel")}
          onCancel={() => setLostOpen(false)}
          onSubmit={closeLost}
        />
      </Dialog>
    </Stack>
  );
}
