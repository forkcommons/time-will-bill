import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  Timeline,
  useToast,
  type Values,
} from "../../kit";
import { contactBody, contactFields } from "./Detail.tsx";
import { clientsApi, communicationStatuses, communicationTypes, contactsApi, directions, labelOf, templatesApi } from "./parts.tsx";
import type { ClientDetail, Communication, CommunicationTemplate, Contact } from "./types/index.ts";

function localDate(d: Date) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

function localTime(d: Date) {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

function toInstant(date: unknown, time: unknown): string | undefined {
  if (!date) return undefined;
  const day = String(date);
  const clock = time ? String(time) : "00:00";
  return new Date(`${day}T${clock}:00`).toISOString();
}

export default function ContactPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const contact = useQuery({
    queryKey: ["contacts", "one", id],
    queryFn: () => api.get<{ contact: Contact }>(`${contactsApi}/${encodeURIComponent(id)}`),
  });
  const clientId = contact.data?.contact.client_id;
  const detail = useQuery({
    queryKey: ["clients", "one", String(clientId ?? "")],
    enabled: contactId(clientId) !== "",
    queryFn: () => api.get<ClientDetail>(`${clientsApi}/${clientId}`),
  });
  const communications = useQuery({
    queryKey: ["contacts", id, "communications"],
    queryFn: () => api.get<{ communications: Communication[] }>(`${contactsApi}/${encodeURIComponent(id)}/communications`),
  });
  const templates = useQuery({
    queryKey: ["communication-templates"],
    queryFn: () => api.get<{ templates: CommunicationTemplate[] }>(templatesApi),
  });
  const [editing, setEditing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const [adding, setAdding] = useState(false);
  const [templateId, setTemplateId] = useState("");
  const [formKey, setFormKey] = useState(0);

  if (contact.isError) return <ErrorBox error={contact.error} retry={() => void contact.refetch()} />;
  if (!contact.data) return <Loading />;
  const c = contact.data.contact;
  const canEdit = detail.data?.client.can_edit ?? false;

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["contacts"] });
    await client.invalidateQueries({ queryKey: ["clients"] });
  };
  const save = async (values: Values) => {
    await api.put(`${contactsApi}/${c.id}`, contactBody(values));
    await refresh();
    setEditing(false);
    toast(t("Contact updated successfully"));
  };
  const remove = async () => {
    await api.del(`${contactsApi}/${c.id}`);
    await refresh();
    toast(t("Contact deleted successfully"));
    await navigate(`/clients/${c.client_id}`);
  };
  const makePrimary = async () => {
    await api.post(`${contactsApi}/${c.id}/set-primary`, {});
    await refresh();
    toast(t("Contact set as primary"));
  };
  const chosenTemplate = templates.data?.templates.find((x) => String(x.id) === templateId);
  const now = new Date();
  const blank = {
    type: "email",
    direction: "outbound",
    status: "completed",
    subject: "",
    content: "",
    communication_date: localDate(now),
    communication_time: localTime(now),
    follow_up_date: "",
    follow_up_time: "",
  };
  const communicationValues = chosenTemplate
    ? {
        ...blank,
        type: chosenTemplate.type,
        direction: chosenTemplate.direction,
        subject: chosenTemplate.subject ?? "",
        content: chosenTemplate.content ?? "",
      }
    : blank;
  const addCommunication = async (values: Values) => {
    await api.post(`${contactsApi}/${c.id}/communications`, {
      type: values.type,
      direction: values.direction,
      status: values.status,
      subject: values.subject,
      content: values.content,
      communication_date: toInstant(values.communication_date, values.communication_time),
      follow_up_date: values.follow_up_date ? toInstant(values.follow_up_date, values.follow_up_time) : undefined,
    });
    await client.invalidateQueries({ queryKey: ["contacts", id, "communications"] });
    setAdding(false);
    setTemplateId("");
    setFormKey((n) => n + 1);
    toast(t("Communication recorded successfully"));
  };

  return (
    <Stack gap="large">
      <PageHead
        title={c.full_name}
        raw
        sub={
          <>
            {c.title && <Data>{c.title}</Data>}
            {detail.data && (
              <>
                {" · "}
                <LinkButton to={`/clients/${c.client_id}`} small>{detail.data.client.name}</LinkButton>
              </>
            )}
          </>
        }
        back={{ to: `/clients/${c.client_id}`, label: detail.data?.client.name ?? t("Client") }}
        actions={
          canEdit ? (
            <>
              {!c.is_primary && <Button onClick={() => void makePrimary()}>{t("Set Primary")}</Button>}
              <Button variant="primary" onClick={() => setEditing(true)}>{t("Edit")}</Button>
              <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>
            </>
          ) : undefined
        }
      />
      <ErrorBox error={communications.error} retry={() => void communications.refetch()} />
      <div className="grid" style={{ "--min": "18rem" } as import("react").CSSProperties}>
        <Card title={t("Contact")}>
          <Stack>
            {c.is_primary && <div><Badge tone="info">{t("Primary")}</Badge></div>}
            {!c.is_active && <div><Badge>{t("Inactive")}</Badge></div>}
            <Facts
              items={[
                [t("Email"), c.email ? <a href={`mailto:${c.email}`} data-raw="">{c.email}</a> : <span className="muted">—</span>],
                [t("Phone"), <Data>{c.phone ?? "—"}</Data>],
                [t("Mobile"), <Data>{c.mobile ?? "—"}</Data>],
                [t("Title"), <Data>{c.title ?? "—"}</Data>],
                [t("Department"), <Data>{c.department ?? "—"}</Data>],
                [t("Role"), <Data>{labelOf(contactRoleOptions(), c.role)}</Data>],
                [t("Address"), <Data>{c.address ?? "—"}</Data>],
                [t("Notes"), <Data>{c.notes ?? "—"}</Data>],
                [t("Tags"), c.tags.length ? <>{c.tags.map((tag) => <Badge key={tag}>{tag}</Badge>)}</> : <span className="muted">—</span>],
                [t("Created"), <DateText value={c.created_at} />],
              ]}
            />
          </Stack>
        </Card>
        <Card
          title={t("Communications")}
          actions={canEdit ? <Button small onClick={() => setAdding(true)}>{t("Add Communication")}</Button> : undefined}
        >
          {(communications.data?.communications.length ?? 0) === 0 && (
            <EmptyState title={t("No communications yet")} text={t("Log a call, an email or a meeting with this contact.")}>
              {canEdit && <Button onClick={() => setAdding(true)}>{t("Add Communication")}</Button>}
            </EmptyState>
          )}
          {(communications.data?.communications.length ?? 0) > 0 && (
            <Timeline
              items={(communications.data?.communications ?? []).map((item) => ({
                id: item.id,
                at: item.communication_date,
                title: (
                  <>
                    <strong>{labelOf(communicationTypes(), item.type)}</strong>{" "}
                    <Badge tone={item.direction === "inbound" ? "info" : "neutral"}>{labelOf(directions(), item.direction)}</Badge>
                    {item.subject && <> <Data>{item.subject}</Data></>}
                  </>
                ),
                text: (
                  <>
                    {item.content && <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{item.content}</p>}
                    <div className="muted">
                      <DateText value={item.communication_date} />
                      {item.status && <> · {labelOf(communicationStatuses(), item.status)}</>}
                      {item.follow_up_date && <> · {t("Follow up")}: <DateText value={item.follow_up_date} /></>}
                    </div>
                  </>
                ),
              }))}
            />
          )}
        </Card>
      </div>

      <Dialog title={t("Edit")} open={editing} onClose={() => setEditing(false)} wide>
        {editing && (
          <Form
            fields={contactFields()}
            values={{
              first_name: c.first_name,
              last_name: c.last_name,
              email: c.email,
              phone: c.phone,
              mobile: c.mobile,
              title: c.title,
              department: c.department,
              role: c.role ?? "contact",
              is_primary: c.is_primary,
              address: c.address,
              notes: c.notes,
              tags: c.tags.join(", "),
            }}
            submitLabel={t("Save Contact")}
            onCancel={() => setEditing(false)}
            onSubmit={save}
          />
        )}
      </Dialog>
      <ConfirmDelete open={deleting} title={t("Delete Contact")} lost={t("The contact is kept as inactive and no longer shown.")} onClose={() => setDeleting(false)} onDelete={remove} />

      <Dialog title={t("Add Communication")} open={adding} onClose={() => { setAdding(false); setTemplateId(""); }} wide>
        <Stack>
          <label className="field">
            <span>{t("Template")}</span>
            <select value={templateId} onChange={(e) => { setTemplateId(e.target.value); setFormKey((n) => n + 1); }}>
              <option value="">{t("None — start blank")}</option>
              {(templates.data?.templates ?? []).map((template) => (
                <option key={template.id} value={String(template.id)}>{template.name}</option>
              ))}
            </select>
          </label>
          <Form
            key={`${formKey}-${templateId}`}
            fields={[
              { name: "type", label: t("Type"), type: "choice", required: true, options: communicationTypes() },
              { name: "direction", label: t("Direction"), type: "choice", required: true, options: directions() },
              { name: "subject", label: t("Subject"), type: "text" },
              { name: "communication_date", label: t("Date"), type: "date", required: true },
              { name: "communication_time", label: t("Time"), type: "time" },
              { name: "status", label: t("Status"), type: "choice", options: communicationStatuses() },
              { name: "follow_up_date", label: t("Follow-up Date"), type: "date" },
              { name: "follow_up_time", label: t("Follow-up Time"), type: "time" },
              { name: "content", label: t("Content/Notes"), type: "textarea" },
            ]}
            values={communicationValues}
            submitLabel={t("Save Communication")}
            onCancel={() => { setAdding(false); setTemplateId(""); }}
            onSubmit={addCommunication}
          />
        </Stack>
      </Dialog>
    </Stack>
  );
}

function contactId(id: number | undefined): string {
  return id === undefined ? "" : String(id);
}

function contactRoleOptions() {
  return [
    { value: "contact", label: t("Contact") },
    { value: "primary", label: t("Primary") },
    { value: "billing", label: t("Billing") },
    { value: "technical", label: t("Technical") },
  ];
}
