import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState, type CSSProperties, type ReactNode } from "react";
import { useNavigate, useParams, Link } from "react-router";
import {
  api,
  Avatar,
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
  Hours,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Row,
  Stack,
  t,
  toFormData,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import { contactRoles, contactsApi, clientsApi, notesApi, StatusBadge } from "./parts.tsx";
import type { Attachment, ClientDetail, ClientNote, Contact, EmailThread } from "./types/index.ts";
import type { ClientEntitiesReply } from "../entities/types/index.ts";

const contactFields = () => [
  { name: "first_name", label: t("First Name"), type: "text" as const, required: true },
  { name: "last_name", label: t("Last Name"), type: "text" as const, required: true },
  { name: "email", label: t("Email"), type: "text" as const },
  { name: "phone", label: t("Phone"), type: "text" as const },
  { name: "mobile", label: t("Mobile"), type: "text" as const },
  { name: "title", label: t("Title"), type: "text" as const },
  { name: "department", label: t("Department"), type: "text" as const },
  { name: "role", label: t("Role"), type: "choice" as const, options: contactRoles() },
  { name: "is_primary", label: t("Primary contact"), type: "switch" as const },
  { name: "address", label: t("Address"), type: "textarea" as const },
  { name: "notes", label: t("Notes"), type: "textarea" as const },
  { name: "tags", label: t("Tags"), type: "text" as const, help: t("Comma-separated tags") },
];

export function contactBody(values: Values): Record<string, unknown> {
  const text = (v: unknown) => (v === null || v === undefined || String(v) === "" ? null : String(v));
  return {
    first_name: String(values.first_name ?? ""),
    last_name: String(values.last_name ?? ""),
    email: text(values.email),
    phone: text(values.phone),
    mobile: text(values.mobile),
    title: text(values.title),
    department: text(values.department),
    role: text(values.role),
    is_primary: Boolean(values.is_primary),
    address: text(values.address),
    notes: text(values.notes),
    tags: text(values.tags),
  };
}

export { contactFields };

function projectStatusTone(status: string) {
  return status === "active" ? "good" : status === "archived" ? "neutral" : "warn";
}

export default function ClientDetailPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const detail = useQuery({
    queryKey: ["clients", "one", id],
    queryFn: () => api.get<ClientDetail>(`${clientsApi}/${encodeURIComponent(id)}`),
  });
  const notes = useQuery({
    queryKey: ["clients", "notes", id],
    queryFn: () => api.get<{ notes: ClientNote[] }>(`${clientsApi}/${encodeURIComponent(id)}/notes`, { per_page: 100, order_by_important: false }),
  });
  const threads = useQuery({
    queryKey: ["clients", "email-threads", id],
    queryFn: () => api.get<{ email_threads: EmailThread[] }>(`${clientsApi}/${encodeURIComponent(id)}/email-threads`),
    enabled: id !== "",
  });
  // The Legal entities card of the client page (module client_entities); hidden when off.
  const legal = useQuery({
    queryKey: ["clients", "legal-entities", id],
    queryFn: () => api.get<ClientEntitiesReply>(`${clientsApi}/${encodeURIComponent(id)}/legal-entities`),
    enabled: id !== "",
    retry: false,
  });
  useLive("client.", () => void detail.refetch());
  useLive("client_note.", () => void notes.refetch());

  const [addContact, setAddContact] = useState(false);
  const [deleteContact, setDeleteContact] = useState<Contact | null>(null);
  const [addNote, setAddNote] = useState(false);
  const [editNote, setEditNote] = useState<ClientNote | null>(null);
  const [deleteNote, setDeleteNote] = useState<ClientNote | null>(null);
  const [upload, setUpload] = useState(false);
  const [deleteAttachment, setDeleteAttachment] = useState<Attachment | null>(null);
  const [statusAsk, setStatusAsk] = useState(false);
  const [deleteClient, setDeleteClient] = useState(false);
  const [invoiceAsk, setInvoiceAsk] = useState(false);
  const [invoiceError, setInvoiceError] = useState<unknown>(null);

  if (detail.isError) return <ErrorBox error={detail.error} retry={() => void detail.refetch()} />;
  if (!detail.data) return <Loading />;
  const data = detail.data;
  const c = data.client;
  const canEdit = c.can_edit;
  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["clients"] });
  };
  const refreshNotes = async () => {
    await client.invalidateQueries({ queryKey: ["clients", "notes", id] });
    await client.invalidateQueries({ queryKey: ["clients", "one", id] });
  };

  const makeContact = async (values: Values) => {
    await api.post(`${clientsApi}/${c.id}/contacts`, contactBody(values));
    await refresh();
    setAddContact(false);
    toast(t("Contact created successfully"));
  };
  const removeContact = async () => {
    if (!deleteContact) return;
    await api.del(`${contactsApi}/${deleteContact.id}`);
    await refresh();
    toast(t("Contact deleted successfully"));
  };
  const setPrimary = async (contact: Contact) => {
    await api.post(`${contactsApi}/${contact.id}/set-primary`, {});
    await refresh();
    toast(t("Contact set as primary"));
  };
  const createNote = async (values: Values) => {
    await api.post(`${clientsApi}/${c.id}/notes`, { content: values.content, is_important: Boolean(values.is_important) });
    await refreshNotes();
    setAddNote(false);
    toast(t("Note added successfully"));
  };
  const saveNote = async (values: Values) => {
    if (!editNote) return;
    await api.put(`${notesApi}/${editNote.id}`, { content: values.content, is_important: Boolean(values.is_important) });
    await refreshNotes();
    setEditNote(null);
    toast(t("Note updated successfully"));
  };
  const toggleNote = async (note: ClientNote) => {
    await api.post(`${clientsApi}/${c.id}/notes/${note.id}/toggle-important`, {});
    await refreshNotes();
  };
  const removeNote = async () => {
    if (!deleteNote) return;
    await api.del(`${notesApi}/${deleteNote.id}`);
    await refreshNotes();
    toast(t("Note deleted successfully"));
  };
  const uploadFile = async (values: Values) => {
    await api.post(`${clientsApi}/${c.id}/attachments`, toFormData(values));
    await refresh();
    setUpload(false);
    toast(t("Attachment uploaded successfully"));
  };
  const removeAttachment = async () => {
    if (!deleteAttachment) return;
    await api.del(`${clientsApi}/attachments/${deleteAttachment.id}`);
    await refresh();
    toast(t("Attachment deleted successfully"));
  };
  const changeStatus = async () => {
    await api.post(`${clientsApi}/${c.id}/${c.status === "active" ? "archive" : "activate"}`, {});
    await refresh();
    setStatusAsk(false);
    toast(c.status === "active" ? t("Client archived successfully") : t("Client activated successfully"));
  };
  const removeClient = async () => {
    await api.del(`${clientsApi}/${c.id}`);
    toast(t("Client deleted successfully"));
    await navigate("/clients");
    await client.invalidateQueries({ queryKey: ["clients"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(c.id)) });
  };
  const makeInvoice = async () => {
    setInvoiceError(null);
    try {
      const reply = await api.post<{ invoice_id: number }>(`${clientsApi}/${c.id}/invoice-unbilled`, {});
      setInvoiceAsk(false);
      await navigate(`/invoices/${reply.invoice_id}`);
    } catch (e) {
      setInvoiceError(e);
    }
  };

  const definitions = new Map(data.custom_field_definitions.map((d) => [d.field_key, d]));
  const links = new Map(data.links.map((l) => [l.field_key, l]));
  const customKeys = Object.keys(c.custom_fields);
  const recentSeconds = data.recent_time_entries.reduce((sum, e) => sum + e.duration_seconds, 0);
  const notesList = notes.data?.notes ?? [];
  const noUnbilled = data.unbilled_preview.entry_count === 0;
  const blocked = data.unbilled_preview.blocked_no_project;

  return (
    <Stack gap="large">
      <PageHead
        title={c.name}
        raw
        sub={<><StatusBadge status={c.status} /> {t("Client details and associated projects.")}</>}
        back={{ to: "/clients", label: t("Clients") }}
        actions={
          <>
            {canEdit && <LinkButton to={`/clients/${c.id}/edit`} variant="primary">{t("Edit Client")}</LinkButton>}
            <LinkButton to={`/clients/${c.id}/messages`}>{t("Messages")}</LinkButton>
            {data.can_invoice_unbilled_time && (
              <Button variant="primary" disabled={noUnbilled || blocked} title={blocked ? t("Assign a project to direct time entries before invoicing.") : noUnbilled ? t("No billable unbilled time for this client.") : undefined} onClick={() => setInvoiceAsk(true)}>
                {noUnbilled ? t("No unbilled time") : t("Invoice unbilled time")}
              </Button>
            )}
            {canEdit && (
              <Button variant={c.status === "active" ? "plain" : "primary"} onClick={() => setStatusAsk(true)}>
                {c.status === "active" ? t("Mark Inactive") : t("Activate")}
              </Button>
            )}
            {c.can_delete && c.total_projects === 0 && (
              <Button variant="danger" onClick={() => setDeleteClient(true)}>{t("Delete Client")}</Button>
            )}
          </>
        }
      />
      <ErrorBox error={notes.error} retry={() => void notes.refetch()} />
      <div className="grid" style={{ "--min": "20rem" } as CSSProperties}>
        <Stack gap="large">
          <Card
            title={t("Contacts")}
            actions={canEdit ? <Button small onClick={() => setAddContact(true)}>{t("Add Contact")}</Button> : undefined}
          >
            {data.contacts.length === 0 && (
              <EmptyState title={t("No contacts yet")} text={t("Add a contact so you know who to call or write to.")}>
                {canEdit && <Button onClick={() => setAddContact(true)}>{t("Add First Contact")}</Button>}
              </EmptyState>
            )}
            {data.contacts.length > 0 && (
              <Stack gap="small">
                {data.contacts.map((contact) => (
                  <div key={contact.id} className="row between">
                    <div>
                      <Link to={`/contacts/${contact.id}`}><strong data-raw="">{contact.full_name}</strong></Link>
                      {contact.is_primary && <> <Badge tone="info">{t("Primary")}</Badge></>}
                      {contact.title && <div className="muted" data-raw="">{contact.title}</div>}
                      {contact.email && <div><a href={`mailto:${contact.email}`} data-raw="">{contact.email}</a></div>}
                    </div>
                    {canEdit && (
                      <Row>
                        {!contact.is_primary && <Button small onClick={() => void setPrimary(contact)}>{t("Set Primary")}</Button>}
                        <Button small variant="danger" onClick={() => setDeleteContact(contact)}>{t("Delete")}</Button>
                      </Row>
                    )}
                  </div>
                ))}
              </Stack>
            )}
          </Card>

          {legal.data && (
            <Card
              title={t("Legal entities")}
              actions={<span className="muted">{t("Bill to on invoices")}</span>}
            >
              {legal.data.entities.length === 0 ? (
                <p className="muted">{t("None yet. Invoices use the client's own details from Edit Client.")}</p>
              ) : (
                <Stack gap="small">
                  {legal.data.entities.map((entity) => {
                    const meta = [entity.country, entity.registration_number || entity.vat_number].filter(Boolean).join(" · ");
                    return (
                      <div key={entity.id} className={entity.is_active ? undefined : "muted"}>
                        {legal.data.can_edit ? (
                          <Link to={`/clients/${c.id}/legal-entities/${entity.id}`}>
                            <strong><Data>{entity.legal_name}</Data></strong>
                          </Link>
                        ) : (
                          <strong><Data>{entity.legal_name}</Data></strong>
                        )}
                        <div className="muted">
                          {meta}
                          {!entity.is_active && <>{meta ? " · " : ""}{t("Archived")}</>}
                        </div>
                      </div>
                    );
                  })}
                </Stack>
              )}
              {legal.data.can_edit && (
                <div>
                  <LinkButton to={`/clients/${c.id}/legal-entities/new`} small>{t("Add legal entity")}</LinkButton>
                </div>
              )}
            </Card>
          )}

          {(c.contact_person || c.email || c.phone || c.address) && (
            <Card title={t("Contact details")}>
              <Facts
                items={[
                  ...(c.contact_person ? [[t("Contact Person"), <Data key="cp">{c.contact_person}</Data>] as [string, ReactNode]] : []),
                  ...(c.email ? [[t("Email"), <a key="em" href={`mailto:${c.email}`} data-raw="">{c.email}</a>] as [string, ReactNode]] : []),
                  ...(c.phone ? [[t("Phone"), <Data key="ph">{c.phone}</Data>] as [string, ReactNode]] : []),
                  ...(c.address ? [[t("Address"), <Data key="ad">{c.address}</Data>] as [string, ReactNode]] : []),
                ]}
              />
            </Card>
          )}

          {customKeys.length > 0 && (
            <Card title={t("Custom Fields")}>
              <Facts
                items={customKeys.map((key): [string, ReactNode] => {
                  const value = c.custom_fields[key];
                  const def = definitions.get(key);
                  const link = links.get(key);
                  return [
                    def?.label ?? key,
                    link && /^https?:\/\//.test(link.url) ? (
                      <a href={link.url} target="_blank" rel="noopener noreferrer" data-raw="">{value}</a>
                    ) : (
                      <Data>{value}</Data>
                    ),
                  ];
                })}
              />
            </Card>
          )}

          {data.prepaid_overview && (
            <Card title={t("Prepaid Hours")}>
              <Stack>
                <p className="muted">
                  {t("Plan includes {hours} hours per cycle. Resets on day {day}.", {
                    hours: data.prepaid_overview.plan_hours,
                    day: c.prepaid_reset_day,
                  })}
                </p>
                <Facts
                  items={[
                    [t("Current cycle start"), <DateText key="start" value={data.prepaid_overview.month_start} />],
                    [t("Remaining hours"), <Hours key="rem" hours={data.prepaid_overview.remaining_hours} />],
                    [t("Consumed this cycle"), <Hours key="con" hours={data.prepaid_overview.consumed_hours} />],
                  ]}
                />
              </Stack>
            </Card>
          )}

          <Card
            title={t("Attachments")}
            actions={canEdit ? <Button small onClick={() => setUpload(true)}>{t("Upload")}</Button> : undefined}
          >
            {data.attachments.length === 0 && <p className="muted">{t("No attachments yet")}</p>}
            {data.attachments.length > 0 && (
              <Stack gap="small">
                {data.attachments.map((attachment) => (
                  <div key={attachment.id} className="row between">
                    <div>
                      <a href={attachment.download_url} download data-raw="">{attachment.original_filename}</a>
                      {attachment.description && <div className="muted" data-raw="">{attachment.description}</div>}
                      <div className="muted">
                        <span data-fmt="">{attachment.file_size_display}</span>
                        {" · "}
                        <DateText value={attachment.uploaded_at} />
                        {attachment.uploader && <> · <span data-raw="">{attachment.uploader}</span></>}
                        {attachment.is_visible_to_client && <> <Badge tone="info">{t("Client Visible")}</Badge></>}
                      </div>
                    </div>
                    {canEdit && (
                      <Button small variant="danger" onClick={() => setDeleteAttachment(attachment)}>{t("Delete")}</Button>
                    )}
                  </div>
                ))}
              </Stack>
            )}
          </Card>
        </Stack>

        <Stack gap="large">
          <Card title={t("Projects")}>
            {data.projects.length === 0 && <p className="muted">{t("No projects found for this client.")}</p>}
            {data.projects.length > 0 && (
              <div className="table-wrap">
                <table className="cards">
                  <thead>
                    <tr>
                      <th scope="col">{t("Name")}</th>
                      <th scope="col">{t("Status")}</th>
                      <th scope="col">{t("Actions")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.projects.map((project) => (
                      <tr key={project.id}>
                        <td data-label={t("Name")}>
                          <Link to={`/projects/${project.id}`}><Data>{project.name}</Data></Link>
                          {project.code_display && <> <Badge>{project.code_display}</Badge></>}
                        </td>
                        <td data-label={t("Status")}>
                          <Badge tone={projectStatusTone(project.status)}>{project.status === "active" ? t("Active") : project.status === "archived" ? t("Archived") : t("Inactive")}</Badge>
                        </td>
                        <td data-label={t("Actions")}>
                          <LinkButton to={`/projects/${project.id}`} small>{t("View")}</LinkButton>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          <Card title={t("Recent Hours History")}>
            {data.recent_time_entries.length === 0 && <p className="muted">{t("No recent time entries found.")}</p>}
            {data.recent_time_entries.length > 0 && (
              <Stack>
                <div className="table-wrap">
                  <table className="cards">
                    <thead>
                      <tr>
                        <th scope="col">{t("Date")}</th>
                        <th scope="col">{t("Project")}</th>
                        <th scope="col">{t("Task")}</th>
                        <th scope="col">{t("User")}</th>
                        <th scope="col" className="end">{t("Duration")}</th>
                        <th scope="col">{t("Notes")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {data.recent_time_entries.map((entry) => (
                        <tr key={entry.id}>
                          <td data-label={t("Date")}><DateText value={entry.start_time} /></td>
                          <td data-label={t("Project")}>
                            {entry.project_id ? <Link to={`/projects/${entry.project_id}`}><Data>{entry.project_name ?? ""}</Data></Link> : <span className="muted">{t("Direct")}</span>}
                          </td>
                          <td data-label={t("Task")}><Data>{entry.task_name ?? "—"}</Data></td>
                          <td data-label={t("User")}><Data>{entry.user_name ?? "—"}</Data></td>
                          <td data-label={t("Duration")} className="end"><Hours seconds={entry.duration_seconds} /></td>
                          <td data-label={t("Notes")}><Data>{entry.notes ? (entry.notes.length > 50 ? `${entry.notes.slice(0, 50)}…` : entry.notes) : "—"}</Data></td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
                <p className="muted">
                  {t("Showing last {count} entries", { count: data.recent_time_entries.length })} | {t("Total hours")}: <Hours seconds={recentSeconds} />
                </p>
              </Stack>
            )}
          </Card>
        </Stack>
      </div>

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

      <Card title={t("Internal Notes")} actions={canEdit ? <Button onClick={() => setAddNote(true)}>{t("Add Note")}</Button> : undefined}>
        {notesList.length === 0 && (
          <EmptyState title={t("No notes yet")} text={t("Add a note to keep track of important information about this client.")}>
            {canEdit && <Button onClick={() => setAddNote(true)}>{t("Add Note")}</Button>}
          </EmptyState>
        )}
        <Stack gap="large">
          {notesList.map((note) => (
            <div key={note.id}>
              <Row between>
                <Row>
                  <Avatar name={note.author_name} />
                  <div>
                    <div><strong data-raw="">{note.author_name}</strong></div>
                    <div className="muted">
                      <DateText value={note.created_at} />
                      {note.updated_at !== note.created_at && <> ({t("edited")})</>}
                    </div>
                  </div>
                  {note.is_important && <Badge tone="warn">{t("Important")}</Badge>}
                </Row>
                {note.can_edit && (
                  <Row>
                    <Button small onClick={() => void toggleNote(note)}>{note.is_important ? t("Unmark") : t("Mark Important")}</Button>
                    <Button small onClick={() => setEditNote(note)}>{t("Edit")}</Button>
                    {note.can_delete && <Button small variant="danger" onClick={() => setDeleteNote(note)}>{t("Delete")}</Button>}
                  </Row>
                )}
              </Row>
              <p data-raw="" style={{ whiteSpace: "pre-wrap" }}>{note.content}</p>
            </div>
          ))}
        </Stack>
      </Card>

      <Dialog title={t("Add Contact")} open={addContact} onClose={() => setAddContact(false)} wide>
        <Form fields={contactFields()} values={{ role: "contact", is_primary: false }} submitLabel={t("Save Contact")} onCancel={() => setAddContact(false)} onSubmit={makeContact} />
      </Dialog>
      <ConfirmDelete open={deleteContact !== null} title={t("Delete Contact")} lost={t("The contact and their communications are kept as inactive and no longer shown.")} onClose={() => setDeleteContact(null)} onDelete={removeContact} />

      <Dialog title={t("Add Note")} open={addNote} onClose={() => setAddNote(false)} wide>
        <Form
          fields={[
            { name: "content", label: t("Note Content"), type: "textarea", required: true, placeholder: t("Add an internal note about this client...") },
            { name: "is_important", label: t("Mark as important"), type: "switch" },
          ]}
          values={{ is_important: false }}
          submitLabel={t("Save Note")}
          onCancel={() => setAddNote(false)}
          onSubmit={createNote}
        />
      </Dialog>
      <Dialog title={t("Edit Client Note")} open={editNote !== null} onClose={() => setEditNote(null)} wide>
        {editNote && (
          <Form
            fields={[
              { name: "content", label: t("Note Content"), type: "textarea", required: true },
              { name: "is_important", label: t("Mark as important"), type: "switch" },
            ]}
            values={{ content: editNote.content, is_important: editNote.is_important }}
            submitLabel={t("Save Changes")}
            onCancel={() => setEditNote(null)}
            onSubmit={saveNote}
          />
        )}
      </Dialog>
      <ConfirmDelete open={deleteNote !== null} title={t("Delete Note")} lost={t("Are you sure you want to delete this note? The note text is lost.")} onClose={() => setDeleteNote(null)} onDelete={removeNote} />

      <Dialog title={t("Upload")} open={upload} onClose={() => setUpload(false)}>
        <Form
          fields={[
            { name: "file", label: t("File"), type: "file", required: true, help: t("Max size: 10 MB. Allowed: images, PDFs, documents, spreadsheets, archives") },
            { name: "description", label: t("Description (optional)"), type: "text", placeholder: t("e.g., Contract, Agreement, etc.") },
            { name: "is_visible_to_client", label: t("Visible to client in portal"), type: "switch" },
          ]}
          values={{ is_visible_to_client: false }}
          submitLabel={t("Upload")}
          onCancel={() => setUpload(false)}
          onSubmit={uploadFile}
        />
      </Dialog>
      <ConfirmDelete open={deleteAttachment !== null} title={t("Delete Attachment")} lost={t("Are you sure you want to delete this attachment? The file is lost.")} onClose={() => setDeleteAttachment(null)} onDelete={removeAttachment} />

      <Dialog
        title={t("Change Client Status")}
        open={statusAsk}
        onClose={() => setStatusAsk(false)}
        actions={
          <>
            <Button onClick={() => setStatusAsk(false)}>{t("Cancel")}</Button>
            <Button variant="primary" onClick={() => void changeStatus()}>{c.status === "active" ? t("Change") : t("Activate")}</Button>
          </>
        }
      >
        <p>{c.status === "active" ? t("Mark client as Inactive?") : t("Activate client?")}</p>
      </Dialog>
      <ConfirmDelete open={deleteClient} title={t("Delete Client")} lost={t("Are you sure you want to delete this client? This action cannot be undone. Notes, contacts and files of this client are lost.")} onClose={() => setDeleteClient(false)} onDelete={removeClient} />

      <Dialog
        title={t("Invoice unbilled time")}
        open={invoiceAsk}
        onClose={() => { setInvoiceAsk(false); setInvoiceError(null); }}
        actions={
          <>
            <Button onClick={() => { setInvoiceAsk(false); setInvoiceError(null); }}>{t("Cancel")}</Button>
            <Button variant="primary" onClick={() => void makeInvoice()}>{t("Create invoice")}</Button>
          </>
        }
      >
        <p>
          {t("Entries")}: <span data-fmt="">{data.unbilled_preview.entry_count}</span>, {t("Total hours")}: <Hours hours={data.unbilled_preview.total_hours} />. {t("Create a draft invoice?")}
        </p>
        <ErrorBox error={invoiceError} />
      </Dialog>

      {!canEdit && (
        <p className="muted">{t("You do not have permission to edit this client.")}</p>
      )}
    </Stack>
  );
}
