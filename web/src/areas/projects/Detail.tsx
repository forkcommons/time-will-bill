import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, Data, DateText, Dialog, EmptyState, ErrorBox, Facts, Form, Grid, Hours, LinkButton,
  Loading, Menu, Money, Num, PageHead, Progress, Row, Stack, StatTile, t, useLive, useToast,
} from "../../kit";
import type { Attachment, Fee, Milestone, ProjectDetail } from "./types/index.ts";

function MilestoneDialog({ projectId, onClose }: { projectId: number; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  return (
    <Dialog open title={t("Add Milestone")} onClose={onClose}>
      <Form
        fields={[
          { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
          { name: "due_date", label: t("Due Date"), type: "date" },
          { name: "description", label: t("Description"), type: "textarea" },
        ]}
        submitLabel={t("Add Milestone")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          await api.post(`/api/v1/projects/${projectId}/milestones`, values);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(t("Milestone added"));
          onClose();
        }}
      />
    </Dialog>
  );
}

function FeeDialog({ projectId, fee, monthly, onClose }: { projectId: number; fee?: Fee; monthly?: boolean; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const fields = monthly
    ? [
        { name: "name", label: t("Name"), type: "text" as const, required: true, maxLength: 200 },
        { name: "amount", label: t("Amount"), type: "money" as const, required: true },
        { name: "first_date", label: t("First Date"), type: "date" as const, required: true },
        { name: "months", label: t("Number of Months"), type: "number" as const, required: true, presets: ["3", "12"].map((n) => ({ label: n, value: n })) },
      ]
    : [
        { name: "name", label: t("Name"), type: "text" as const, required: true, maxLength: 200 },
        { name: "fee_date", label: t("Date"), type: "date" as const, required: true },
        { name: "amount", label: t("Amount"), type: "money" as const, required: true },
      ];
  return (
    <Dialog open title={fee ? t("Edit Fee") : monthly ? t("Add Monthly Fees") : t("Add Fee")} onClose={onClose}>
      <Form
        fields={fields}
        values={fee ? { name: fee.name, fee_date: fee.fee_date, amount: fee.amount } : undefined}
        submitLabel={fee ? t("Save") : monthly ? t("Add monthly fees") : t("Add fee")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          const body = monthly ? { ...values, months: Number(values.months) } : values;
          if (fee) await api.put(`/api/v1/projects/${projectId}/fees/${fee.id}`, body);
          else if (monthly) await api.post(`/api/v1/projects/${projectId}/fees/monthly`, body);
          else await api.post(`/api/v1/projects/${projectId}/fees`, body);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(fee ? t("Fee saved") : t("Fee added"));
          onClose();
        }}
      />
    </Dialog>
  );
}

function AttachmentDialog({ projectId, onClose }: { projectId: number; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  return (
    <Dialog open title={t("Upload Attachment")} onClose={onClose}>
      <Form
        fields={[
          { name: "file", label: t("File"), type: "file", required: true, accept: ".png,.jpg,.jpeg,.gif,.pdf,.doc,.docx,.txt,.xls,.xlsx,.zip,.rar" },
          { name: "description", label: t("Description"), type: "text", maxLength: 500 },
          { name: "is_visible_to_client", label: t("Visible to the client"), type: "switch" },
        ]}
        submitLabel={t("Upload")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          const form = new FormData();
          if (values.file instanceof File) form.append("file", values.file);
          form.append("description", String(values.description ?? ""));
          form.append("is_visible_to_client", String(Boolean(values.is_visible_to_client)));
          await api.post(`/api/v1/projects/${projectId}/attachments`, form);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(t("Attachment uploaded successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectDetailPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [page, setPage] = useState(1);
  const [milestoneOpen, setMilestoneOpen] = useState(false);
  const [feeDialog, setFeeDialog] = useState<{ fee?: Fee; monthly?: boolean } | null>(null);
  const [deleteFee, setDeleteFee] = useState<Fee | null>(null);
  const [attachmentOpen, setAttachmentOpen] = useState(false);
  const [deleteAttachment, setDeleteAttachment] = useState<Attachment | null>(null);
  const [deleteProject, setDeleteProject] = useState(false);
  const query = useQuery({
    queryKey: ["projects", "one", id, page],
    queryFn: () => api.get<ProjectDetail>(`/api/v1/projects/${encodeURIComponent(id)}`, { page, per_page: 25 }),
  });
  useLive("project.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const d = query.data;
  const p = d.project;
  const pages = Math.max(1, Math.ceil(d.time_entries_pagination.total / d.time_entries_pagination.per_page));
  const budgetPercent = p.budget_amount && p.budget_amount > 0 ? (p.budget_consumed_amount / p.budget_amount) * 100 : 0;

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["projects"] });
  };
  const act = async (path: string, message: string) => {
    await api.post(`/api/v1/projects/${p.id}/${path}`, {});
    toast(message);
    await refresh();
  };
  const toggleFavorite = async () => {
    await api.post(`/api/v1/projects/${p.id}/${p.is_favorite ? "unfavorite" : "favorite"}`, {});
    await refresh();
    toast(p.is_favorite ? t("Project removed from favorites") : t("Project added to favorites"));
  };
  const duplicate = async () => {
    const reply = await api.post<{ project: { id: number } }>(`/api/v1/projects/${p.id}/duplicate`, {});
    toast(t("Project duplicated successfully"));
    await navigate(`/projects/${reply.project.id}`);
  };
  const removeProject = async () => {
    await api.post(`/api/v1/projects/${p.id}/delete`, {});
    toast(t("Project deleted successfully"));
    await navigate("/projects");
    await refresh();
  };
  const removeFee = async () => {
    if (!deleteFee) return;
    await api.del(`/api/v1/projects/${p.id}/fees/${deleteFee.id}`);
    toast(t("Fee deleted"));
    setDeleteFee(null);
    await refresh();
  };
  const removeAttachment = async () => {
    if (!deleteAttachment) return;
    await api.del(`/api/v1/projects/attachments/${deleteAttachment.id}`);
    toast(t("Attachment deleted successfully"));
    setDeleteAttachment(null);
    await refresh();
  };

  const more = [
    { label: t("Edit Project"), to: `/projects/${p.id}/edit` },
    { label: t("Dashboard"), to: `/projects/${p.id}/dashboard` },
    { label: t("Health"), to: `/projects/${p.id}/health` },
    { label: t("Costs"), to: `/projects/${p.id}/costs` },
    { label: t("Rates"), to: `/projects/${p.id}/rates` },
    { label: t("Extra Goods"), to: `/projects/${p.id}/goods` },
    { label: t("Entries Overview"), to: `/projects/${p.id}/time-entries` },
    ...(p.can_edit ? [{ label: t("Use current prices for unbilled hours"), to: `/projects/${p.id}/reprice` }] : []),
    p.status === "archived"
      ? { label: t("Unarchive"), onSelect: () => void act("unarchive", t("Project unarchived successfully")) }
      : p.status === "active"
        ? { label: t("Mark as Inactive"), onSelect: () => void act("deactivate", t("Project marked as inactive")) }
        : { label: t("Mark as Active"), onSelect: () => void act("activate", t("Project activated successfully")) },
    ...(p.status === "archived" ? [] : [{ label: t("Archive"), to: `/projects/${p.id}/archive` }]),
    { label: t("Duplicate Project"), onSelect: () => void duplicate() },
    { label: t("Delete Project"), onSelect: () => setDeleteProject(true), danger: true },
  ];

  return (
    <Stack gap="large">
      <PageHead
        title={p.name}
        raw
        back={{ to: "/projects", label: t("Projects") }}
        sub={
          <span>
            <span data-raw="">{p.client}</span> · <span data-raw="">{p.code_display}</span> · {t("Type")}: {p.billing_type === "hourly" ? t("By the hour") : p.billing_type === "fixed" ? t("Fixed fee") : t("Not billable")} · {p.status === "active" ? t("Active") : p.status === "inactive" ? t("Inactive") : t("Archived")}
          </span>
        }
        actions={
          <>
            <Button small onClick={() => void toggleFavorite()} aria-label={p.is_favorite ? t("Remove from favorites") : t("Add to favorites")}>{p.is_favorite ? "★" : "☆"}</Button>
            <LinkButton to={`/projects/${p.id}/edit`} variant="primary" small>{t("Edit Project")}</LinkButton>
            <LinkButton to={`/projects/${p.id}/dashboard`} small>{t("Dashboard")}</LinkButton>
            <LinkButton to={`/invoices?project_id=${p.id}`} small>{t("Invoices")}</LinkButton>
            <Menu label={t("More actions")} button={<span>{t("More")}</span>} items={more} />
          </>
        }
      />
      {p.archived_at && (
        <Card title={t("Archived")}>
          <Facts
            items={[
              [t("Archived On"), <DateText value={p.archived_at} />],
              [t("Reason"), <Data>{p.archived_reason ?? t("No reason given")}</Data>],
            ]}
          />
        </Card>
      )}
      <Grid min={11}>
        <StatTile label={t("Total Hours")} value={<Hours hours={p.total_hours} />} />
        <StatTile label={t("Billable Hours")} value={<Hours hours={p.total_billable_hours} />} />
        <StatTile label={t("Estimated Cost")} value={<Money value={p.estimated_cost} />} />
        <StatTile label={t("Budget Consumed")} tone={p.budget_threshold_exceeded ? "bad" : "neutral"} value={<Money value={p.budget_consumed_amount} />} />
        <StatTile label={t("Total Costs")} value={<Money value={p.total_costs} />} />
        <StatTile label={t("Project Value")} value={<Money value={p.total_project_value} />} />
        {p.is_fixed_fee && <StatTile label={t("Fixed Fees")} value={<Money value={d.fees_total} />} />}
      </Grid>
      {p.budget_amount !== null && p.budget_amount > 0 && (
        <Card title={t("Budget Analysis")} actions={<LinkButton to={`/projects/${p.id}/dashboard`} small>{t("Budget Analysis")}</LinkButton>}>
          <Stack>
            <Row between>
              <span><Money value={p.budget_consumed_amount} /> / <Money value={p.budget_amount} /></span>
              <strong data-fmt="">{Math.round(budgetPercent * 10) / 10}%</strong>
            </Row>
            <Progress value={budgetPercent} label={t("Budget used")} tone={p.budget_threshold_exceeded ? "bad" : budgetPercent >= 80 ? "warn" : "good"} />
            <p className="muted">{t("Alert at {percent}% of the budget.", { percent: p.budget_threshold_percent })}</p>
          </Stack>
        </Card>
      )}
      {p.description && (
        <Card title={t("Description")}>
          <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{p.description}</p>
        </Card>
      )}
      <Card
        title={t("Time Entries ({count})", { count: d.time_entries_pagination.total })}
        actions={<LinkButton to={`/projects/${p.id}/time-entries`} small>{t("Entries Overview")}</LinkButton>}
      >
        {!d.entries.length ? (
          <EmptyState title={t("No time entries yet")} text={t("Time logged on this project appears here.")} />
        ) : (
          <>
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Person")}</th>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Task")}</th>
                  <th scope="col">{t("Notes")}</th>
                  <th scope="col" className="end">{t("Duration")}</th>
                </tr>
              </thead>
              <tbody>
                {d.entries.map((e) => (
                  <tr key={e.id}>
                    <td data-label={t("Person")} data-raw="">{e.user_name ?? "—"}</td>
                    <td data-label={t("Date")}><DateText value={e.work_date} /></td>
                    <td data-label={t("Task")} data-raw="">{e.task_name ?? ""}</td>
                    <td data-label={t("Notes")} data-raw="">{e.notes ?? ""}</td>
                    <td data-label={t("Duration")} className="end"><Hours seconds={e.duration_seconds} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
            {pages > 1 && (
              <Row between>
                <Button small disabled={page <= 1} onClick={() => setPage(page - 1)}>{t("Previous")}</Button>
                <span>{t("Page {page} of {pages}", { page, pages })}</span>
                <Button small disabled={page >= pages} onClick={() => setPage(page + 1)}>{t("Next")}</Button>
              </Row>
            )}
          </>
        )}
      </Card>
      <Card title={t("Tasks ({count})", { count: d.tasks.length })}>
        {!d.tasks.length ? (
          <EmptyState title={t("No tasks yet")} text={t("Tasks of this project appear here.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Name")}</th>
                <th scope="col">{t("Priority")}</th>
                <th scope="col">{t("Status")}</th>
                <th scope="col">{t("Due")}</th>
                <th scope="col" className="end">{t("Estimated")}</th>
              </tr>
            </thead>
            <tbody>
              {d.tasks.map((task) => (
                <tr key={task.id}>
                  <td data-label={t("Name")} data-raw="">{task.name}</td>
                  <td data-label={t("Priority")} data-raw="">{task.priority}</td>
                  <td data-label={t("Status")} data-raw="">{task.status}</td>
                  <td data-label={t("Due")}><DateText value={task.due_date} /></td>
                  <td data-label={t("Estimated")} className="end">{task.estimated_hours === null ? "—" : <Hours hours={task.estimated_hours} />}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card
        title={t("Milestones ({count})", { count: d.milestones.length })}
        actions={p.can_edit && <Button small onClick={() => setMilestoneOpen(true)}>{t("Add Milestone")}</Button>}
      >
        {!d.milestones.length ? (
          <EmptyState title={t("No milestones yet")} text={t("Add milestones to mark the stages of this project.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Name")}</th>
                <th scope="col">{t("Due")}</th>
                <th scope="col">{t("Status")}</th>
              </tr>
            </thead>
            <tbody>
              {d.milestones.map((m: Milestone) => (
                <tr key={m.id}>
                  <td data-label={t("Name")} data-raw="">{m.name}</td>
                  <td data-label={t("Due")}><DateText value={m.due_date} /></td>
                  <td data-label={t("Status")} data-raw="">{m.status === "completed" ? t("Completed") : m.is_overdue ? t("Overdue") : m.status === "missed" ? t("Missed") : t("Upcoming")}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {p.is_fixed_fee && (
        <Card
          title={t("Fixed Fees")}
          actions={p.can_edit && (
            <>
              <Button small onClick={() => setFeeDialog({})}>{t("Add Fee")}</Button>
              <Button small onClick={() => setFeeDialog({ monthly: true })}>{t("Add Monthly Fees")}</Button>
            </>
          )}
        >
          {!d.fees.length ? (
            <EmptyState title={t("No fixed fees yet")} text={t("Add the fees that this project bills.")} />
          ) : (
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col" className="end">{t("Amount")}</th>
                  <th scope="col">{t("State")}</th>
                  {p.can_edit && <th scope="col">{t("Change")}</th>}
                </tr>
              </thead>
              <tbody>
                {d.fees.map((fee) => (
                  <tr key={fee.id}>
                    <td data-label={t("Name")} data-raw="">{fee.name}</td>
                    <td data-label={t("Date")}><DateText value={fee.fee_date} /></td>
                    <td data-label={t("Amount")} className="end"><Money value={fee.amount} /></td>
                    <td data-label={t("State")}>{fee.is_billed ? (fee.invoice_number ? <Data>{fee.invoice_number}</Data> : t("Billed")) : t("Not billed")}</td>
                    {p.can_edit && (
                      <td data-label={t("Change")}>
                        {!fee.is_billed && (
                          <Row>
                            <Button small onClick={() => setFeeDialog({ fee })}>{t("Edit")}</Button>
                            <Button small variant="danger" onClick={() => setDeleteFee(fee)}>{t("Delete")}</Button>
                          </Row>
                        )}
                      </td>
                    )}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
          <p className="muted">{t("Total")}: <Money value={d.fees_total} /></p>
        </Card>
      )}
      <Card
        title={t("Costs")}
        actions={<LinkButton to={`/projects/${p.id}/costs`} small>{t("Costs")}</LinkButton>}
      >
        <Facts
          items={[
            [t("Total Costs"), <Money value={p.total_costs} />],
            [t("Billable Costs"), <Money value={p.total_billable_costs} />],
            [t("All Costs"), <Num value={d.total_costs_count} />],
          ]}
        />
        {d.recent_costs.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Description")}</th>
                <th scope="col">{t("Date")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
              </tr>
            </thead>
            <tbody>
              {d.recent_costs.map((c) => (
                <tr key={c.id}>
                  <td data-label={t("Description")} data-raw="">{c.description}</td>
                  <td data-label={t("Date")}><DateText value={c.cost_date} /></td>
                  <td data-label={t("Amount")} className="end"><Money value={c.amount} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card
        title={t("Rates")}
        actions={<LinkButton to={`/projects/${p.id}/rates`} small>{t("Rates")}</LinkButton>}
      >
        {d.rate_overrides.length === 0 ? (
          <p className="muted">{t("No rate overrides yet.")}</p>
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Person")}</th>
                <th scope="col" className="end">{t("Hourly Rate")}</th>
                <th scope="col">{t("From")}</th>
                <th scope="col">{t("To")}</th>
              </tr>
            </thead>
            <tbody>
              {d.rate_overrides.map((r) => (
                <tr key={r.id}>
                  <td data-label={t("Person")}>{r.user_id === null ? t("Everyone") : <Data>{r.user_display_name ?? r.username ?? ""}</Data>}</td>
                  <td data-label={t("Hourly Rate")} className="end"><Money value={r.hourly_rate} /></td>
                  <td data-label={t("From")}><DateText value={r.effective_from} /></td>
                  <td data-label={t("To")}><DateText value={r.effective_to} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
        {p.can_edit && (
          <p><LinkButton to={`/projects/${p.id}/reprice`} small>{t("Use current prices for unbilled hours")}</LinkButton></p>
        )}
      </Card>
      <Card
        title={t("Attachments ({count})", { count: d.attachments.length })}
        actions={p.can_edit && <Button small onClick={() => setAttachmentOpen(true)}>{t("Upload")}</Button>}
      >
        {!d.attachments.length ? (
          <EmptyState title={t("No attachments yet")} text={t("Upload contracts, plans or other files for this project.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("File")}</th>
                <th scope="col">{t("Description")}</th>
                <th scope="col">{t("Size")}</th>
                {p.can_edit && <th scope="col">{t("Change")}</th>}
              </tr>
            </thead>
            <tbody>
              {d.attachments.map((a) => (
                <tr key={a.id}>
                  <td data-label={t("File")}><a href={a.download_url} data-raw="">{a.original_filename}</a></td>
                  <td data-label={t("Description")} data-raw="">{a.description ?? ""}</td>
                  <td data-label={t("Size")} data-fmt="">{a.file_size_display}</td>
                  {p.can_edit && (
                    <td data-label={t("Change")}>
                      <Button small variant="danger" onClick={() => setDeleteAttachment(a)}>{t("Delete")}</Button>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("People Who May Track Time")} actions={<LinkButton to={`/projects/${p.id}/edit`} small>{t("Edit Project")}</LinkButton>}>
        {!d.user_totals.length && <p className="muted">{t("No one has tracked time on this project yet.")}</p>}
        {d.user_totals.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Person")}</th>
                <th scope="col" className="end">{t("Total Hours")}</th>
              </tr>
            </thead>
            <tbody>
              {d.user_totals.map((u) => (
                <tr key={u.user_id}>
                  <td data-label={t("Person")} data-raw="">{u.name}</td>
                  <td data-label={t("Total Hours")} className="end"><Hours hours={u.total_hours} /></td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      <Card title={t("Comments ({count})", { count: d.comments.length })}>
        {!d.comments.length ? (
          <EmptyState title={t("No comments yet")} text={t("Comments on this project appear here.")} />
        ) : (
          <Stack>
            {d.comments.map((c) => (
              <div key={c.id}>
                <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{c.content}</p>
                <p className="muted"><span data-raw="">{c.user_name ?? ""}</span> · <DateText value={c.created_at} /></p>
              </div>
            ))}
          </Stack>
        )}
      </Card>
      {milestoneOpen && <MilestoneDialog projectId={p.id} onClose={() => setMilestoneOpen(false)} />}
      {feeDialog && <FeeDialog projectId={p.id} fee={feeDialog.fee} monthly={feeDialog.monthly} onClose={() => setFeeDialog(null)} />}
      {attachmentOpen && <AttachmentDialog projectId={p.id} onClose={() => setAttachmentOpen(false)} />}
      <ConfirmDelete open={deleteFee !== null} title={t("Delete Fee")} lost={t("This fee is removed from the project.")} onClose={() => setDeleteFee(null)} onDelete={removeFee} />
      <ConfirmDelete open={deleteAttachment !== null} title={t("Delete Attachment")} lost={t("The file and its record are removed.")} onClose={() => setDeleteAttachment(null)} onDelete={removeAttachment} />
      <ConfirmDelete open={deleteProject} title={t("Delete Project")} label={t("Delete Project")} lost={t("The project and its tasks, milestones, costs, fees and attachments are lost. Projects with time entries or a fee on a bill cannot be deleted.")} onClose={() => setDeleteProject(false)} onDelete={removeProject} />
    </Stack>
  );
}
