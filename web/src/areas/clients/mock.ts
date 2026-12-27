// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Attachment,
  Client,
  ClientDetail,
  ClientMessage,
  ClientNote,
  ClientProject,
  ClientStatus,
  Communication,
  CommunicationTemplate,
  Contact,
  CustomFieldDef,
  EmailThread,
  ReminderPolicy,
  RenderedLink,
  UnbilledPreview,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function num(value: unknown, fallback: number | null = null): number | null {
  if (value === null || value === undefined || value === "") return fallback;
  const n = Number(value);
  return Number.isFinite(n) ? n : fallback;
}

function text(value: unknown, fallback: string | null = null): string | null {
  if (value === null || value === undefined) return fallback;
  const s = String(value).trim();
  return s === "" ? fallback : s;
}

export function mock(): MockRoute[] {
  const definitions: CustomFieldDef[] = [
    { id: 1, field_key: "erp", label: "ERP number", description: "The number in the ERP", is_mandatory: false, order: 1 },
  ];
  const policies: ReminderPolicy[] = [
    { id: 1, name: "Standard reminders", is_default: true },
    { id: 2, name: "Gentle reminders", is_default: false },
  ];
  const makeClient = (id: number, name: string, extra: Partial<Client> = {}): Client => ({
    id,
    name,
    description: id === 1 ? "Example client for the walk." : null,
    contact_person: id === 1 ? "Ada Lovelace" : null,
    email: `client${id}@example.test`,
    phone: "+1 555 0100",
    address: "1 Example Street",
    street: "1 Example Street",
    postcode: "1000",
    city: "Example Town",
    country: "AT",
    vat_id: null,
    leitweg_id: null,
    sdi_codice_destinatario: null,
    pec_email: null,
    codice_fiscale: null,
    provincia: null,
    default_hourly_rate: 75,
    billable: true,
    status: "active",
    is_active: true,
    total_projects: id === 1 ? 2 : 1,
    active_projects: id === 1 ? 1 : 0,
    total_hours: id === 1 ? 18.5 : 4,
    total_billable_hours: id === 1 ? 16 : 2,
    estimated_total_cost: id === 1 ? 1200 : 300,
    prepaid_hours_monthly: id === 1 ? 20 : null,
    prepaid_reset_day: id === 1 ? 1 : 1,
    portal_enabled: id === 1,
    portal_username: id === 1 ? "example-portal" : null,
    portal_issues_enabled: id === 1,
    custom_domain: null,
    reminder_policy_id: null,
    custom_fields: id === 1 ? { erp: "42" } : {},
    created_by: 1,
    created_at: now,
    updated_at: now,
    can_edit: true,
    can_delete: true,
    ...extra,
  });
  let clients: Client[] = [
    makeClient(1, "Example Client"),
    makeClient(2, "Northwind Traders", { default_hourly_rate: 90, prepaid_hours_monthly: null, total_hours: 4 }),
    makeClient(3, "Old Archive", { status: "inactive", is_active: false, portal_enabled: false, portal_username: null, active_projects: 0 }),
  ];
  let contacts: Contact[] = [
    {
      id: 1, client_id: 1, first_name: "Ada", last_name: "Lovelace", full_name: "Ada Lovelace", display_name: "Ada Lovelace - CTO",
      email: "ada@example.test", phone: "+1 555 0101", mobile: null, title: "CTO", department: "Board", role: "primary",
      is_primary: true, address: null, notes: "Prefers email.", tags: ["vip"], is_active: true, created_by: 1, created_at: now, updated_at: now,
    },
    {
      id: 2, client_id: 1, first_name: "Grace", last_name: "Hopper", full_name: "Grace Hopper", display_name: "Grace Hopper",
      email: "grace@example.test", phone: null, mobile: "+1 555 0102", title: null, department: "Engineering", role: "technical",
      is_primary: false, address: null, notes: null, tags: [], is_active: true, created_by: 1, created_at: now, updated_at: now,
    },
    {
      id: 3, client_id: 2, first_name: "Alan", last_name: "Turing", full_name: "Alan Turing", display_name: "Alan Turing",
      email: "alan@example.test", phone: null, mobile: null, title: null, department: null, role: "contact",
      is_primary: true, address: null, notes: null, tags: [], is_active: true, created_by: 1, created_at: now, updated_at: now,
    },
  ];
  let communications: Communication[] = [
    {
      id: 1, contact_id: 1, type: "email", subject: "Project kickoff", content: "Agreed on the first milestone.",
      direction: "outbound", status: "completed", communication_date: "2026-03-02T09:30:00Z", follow_up_date: "2026-03-09T00:00:00Z",
      related_project_id: null, related_quote_id: null, related_deal_id: null, created_by: 1, created_at: now, updated_at: now,
    },
  ];
  let notes: ClientNote[] = [
    {
      id: 1, content: "Renewal is due next quarter. Mention the new support plan.", client_id: 1, client_name: "Example Client",
      user_id: 2, author: "alex", author_full_name: "Alex Other", author_name: "Alex Other", is_important: true,
      created_at: "2026-03-03T09:00:00Z", updated_at: "2026-03-03T09:00:00Z", can_edit: false, can_delete: false,
    },
    {
      id: 2, content: "Called about the invoice layout. Sent the updated sample.", client_id: 1, client_name: "Example Client",
      user_id: 1, author: "sam", author_full_name: "Sam Example", author_name: "Sam Example", is_important: false,
      created_at: "2026-03-01T15:00:00Z", updated_at: "2026-03-01T15:00:00Z", can_edit: true, can_delete: true,
    },
  ];
  let templates: CommunicationTemplate[] = [
    {
      id: 1, name: "Kickoff follow-up", type: "email", subject: "Thank you for the kickoff", content: "It was good to meet today.",
      direction: "outbound", is_active: true, created_by: 1, created_at: now, updated_at: now,
    },
  ];
  let attachments: Attachment[] = [
    {
      id: 1, client_id: 1, filename: "file.pdf", original_filename: "Signed contract.pdf", file_size: 20480,
      file_size_display: "20 KB", file_size_kb: 20, file_size_mb: 0.02, mime_type: "application/pdf",
      description: "Signed contract", is_visible_to_client: true, uploaded_by: 1, uploader: "sam", uploaded_at: now,
      file_extension: ".pdf", is_image: false, is_pdf: true, is_document: false,
      download_url: "/api/v1/clients/attachments/1/download",
    },
  ];
  const emailThreads: EmailThread[] = [
    {
      id: 1,
      provider: "gmail",
      external_thread_id: "t1",
      subject: "Invoice question",
      snippet: "Hello there",
      participants: ["client@example.test"],
      client_id: 1,
      lead_id: null,
      deal_id: null,
      last_message_at: "2026-03-03T09:00:00Z",
      message_count: 2,
    },
  ];
  let messages: ClientMessage[] = [
    {
      id: 1, client_id: 1, sender_type: "team", sender_id: 1, sender_name: "Sam Example",
      body: "Hello! The draft is ready for your review.", attachments: [], read_at: null, created_at: "2026-03-03T10:00:00Z",
    },
    {
      id: 2, client_id: 1, sender_type: "client", sender_id: 1, sender_name: "Ada Lovelace",
      body: "Thank you, we will look at it today.", attachments: [], read_at: now, created_at: "2026-03-03T11:00:00Z",
    },
  ];
  const projects: ClientProject[] = [
    { id: 1, name: "Website rebuild", status: "active", code: null, code_display: "WEBS" },
    { id: 2, name: "Support", status: "inactive", code: "SUP", code_display: "SUP" },
  ];
  const entries = [
    { id: 1, work_date: "2026-03-02", start_time: "2026-03-02T09:00:00Z", end_time: "2026-03-02T11:00:00Z", project_id: 1, project_name: "Website rebuild", task_name: "Design", user_name: "Sam Example", duration_seconds: 7200, notes: "First layout" },
    { id: 2, work_date: "2026-03-03", start_time: "2026-03-03T13:00:00Z", end_time: "2026-03-03T14:00:00Z", project_id: null, project_name: null, task_name: null, user_name: "Sam Example", duration_seconds: 3600, notes: "Call notes" },
  ];
  const unbilled: UnbilledPreview = { entry_count: 3, total_hours: 6.5, blocked_no_project: false };
  let nextClient = 4;
  let nextContact = 4;
  let nextNote = 3;
  let nextTemplate = 2;
  let nextMessage = 3;

  const findClient = (id: string | undefined) => clients.find((x) => x.id === Number(id));
  const clientNotFound = () => problem(404, "Client not found");
  const findContact = (id: string | undefined) => contacts.find((x) => x.id === Number(id));
  const contactNotFound = () => problem(404, "Contact not found");
  const noteView = (note: ClientNote): ClientNote => ({
    ...note,
    client_name: findClient(String(note.client_id))?.name ?? note.client_name,
  });
  const detail = (id: number): ClientDetail | null => {
    const client = clients.find((x) => x.id === id);
    if (!client) return null;
    const links: RenderedLink[] = client.id === 1
      ? [{ id: 1, name: "Open in ERP", url: "https://erp.test/42", icon: null, description: null, field_key: "erp" }]
      : [];
    return {
      client,
      contacts: contacts.filter((x) => x.client_id === id && x.is_active),
      projects: id === 1 ? projects : id === 2 ? [{ id: 3, name: "Shop", status: "archived", code: null, code_display: "SHOP" }] : [],
      recent_time_entries: id === 1 ? entries : [],
      attachments: attachments.filter((x) => x.client_id === id),
      prepaid_overview: client.prepaid_hours_monthly
        ? { month_start: "2026-03-01", month_label: "2026-03-01", plan_hours: client.prepaid_hours_monthly, consumed_hours: 4, remaining_hours: Math.max(0, client.prepaid_hours_monthly - 4) }
        : null,
      custom_field_definitions: definitions,
      links,
      can_invoice_unbilled_time: true,
      unbilled_preview: id === 1 ? unbilled : { entry_count: 0, total_hours: 0, blocked_no_project: false },
    };
  };
  const clientPage = (query: URLSearchParams) =>
    clients.filter((c) => {
      const status = query.get("status");
      if (status && status !== "all" && c.status !== status) return false;
      const q = (query.get("q") ?? "").toLowerCase().trim();
      if (!q) return true;
      return [c.name, c.email, c.contact_person, c.description].some((v) => (v ?? "").toLowerCase().includes(q)) || Object.values(c.custom_fields).some((v) => v.toLowerCase().includes(q));
    });
  const updateContact = (contact: Contact, body: Record<string, unknown>) => {
    const nullable = (key: string, current: string | null) => (key in body ? text(body[key]) : current);
    contact.first_name = text(body.first_name, contact.first_name) ?? contact.first_name;
    contact.last_name = text(body.last_name, contact.last_name) ?? contact.last_name;
    contact.email = nullable("email", contact.email);
    contact.phone = nullable("phone", contact.phone);
    contact.mobile = nullable("mobile", contact.mobile);
    contact.title = nullable("title", contact.title);
    contact.department = nullable("department", contact.department);
    contact.role = nullable("role", contact.role);
    contact.address = nullable("address", contact.address);
    contact.notes = nullable("notes", contact.notes);
    if ("tags" in body) contact.tags = (text(body.tags) ?? "").split(",").map((s) => s.trim()).filter(Boolean);
    contact.full_name = `${contact.first_name} ${contact.last_name}`.trim();
    contact.display_name = contact.title ? `${contact.full_name} - ${contact.title}` : contact.full_name;
    contact.updated_at = now;
  };

  return [
    // Settings page of the person.
    ["GET", "/api/v1/settings/contacts", () => ok({ ui_show_contacts: true })],
    ["PUT", "/api/v1/settings/contacts", ({ body }) => ok(body)],

    ["GET", "/api/v1/clients", ({ query }) => {
      const p = paged(clientPage(query), query);
      const pages = Math.max(1, Math.ceil(p.total / p.per_page));
      return ok({
        ...p,
        clients: p.items,
        pagination: { page: p.page, per_page: p.per_page, total: p.total, pages, has_next: p.page < pages, has_prev: p.page > 1, next_page: p.page < pages ? p.page + 1 : null, prev_page: p.page > 1 ? p.page - 1 : null },
      });
    }],
    ["POST", "/api/v1/clients", ({ body }) => {
      const input = body as Record<string, unknown>;
      const name = text(input.name);
      if (!name) return problem(400, "Client name is required", { code: "validation_error", fields: { name: "Client name is required" } });
      if (clients.some((c) => c.name.toLowerCase() === name.toLowerCase())) {
        return problem(400, "A client with this name already exists", { code: "validation_error", fields: { name: "A client with this name already exists" } });
      }
      const fields: Record<string, string> = {};
      if (input.custom_fields && typeof input.custom_fields === "object") {
        for (const [key, value] of Object.entries(input.custom_fields as Record<string, unknown>)) fields[key] = String(value);
      }
      const client = makeClient(nextClient++, name, {
        description: text(input.description),
        contact_person: text(input.contact_person),
        email: text(input.email),
        phone: text(input.phone),
        address: text(input.address),
        street: text(input.street),
        postcode: text(input.postcode),
        city: text(input.city),
        country: text(input.country)?.toUpperCase().slice(0, 2) ?? null,
        vat_id: text(input.vat_id),
        leitweg_id: text(input.leitweg_id),
        sdi_codice_destinatario: text(input.sdi_codice_destinatario),
        pec_email: text(input.pec_email),
        codice_fiscale: text(input.codice_fiscale),
        provincia: text(input.provincia),
        default_hourly_rate: num(input.default_hourly_rate),
        billable: input.billable !== false,
        prepaid_hours_monthly: num(input.prepaid_hours_monthly),
        prepaid_reset_day: num(input.prepaid_reset_day, 1) ?? 1,
        custom_fields: fields,
        total_projects: 0,
        active_projects: 0,
        total_hours: 0,
        total_billable_hours: 0,
        estimated_total_cost: 0,
        portal_enabled: false,
        portal_username: null,
        portal_issues_enabled: false,
      });
      clients = [...clients, client];
      return ok({ message: "Client created successfully", client }, 201);
    }],
    ["GET", "/api/v1/clients/custom-fields", () => ok({ custom_fields: definitions })],
    ["GET", "/api/v1/clients/reminder-policies", () => ok({ reminder_policies: policies })],
    ["GET", "/api/v1/clients/options", () => ok({
      clients: clients.filter((c) => c.status === "active").map((c) => ({ id: c.id, name: c.name, default_rate: c.default_hourly_rate })),
    })],
    ["POST", "/api/v1/clients/bulk-status-change", ({ body }) => {
      const input = body as { client_ids?: number[]; new_status?: string };
      let updated = 0;
      for (const id of input.client_ids ?? []) {
        const client = clients.find((x) => x.id === Number(id));
        if (client && (input.new_status === "active" || input.new_status === "inactive")) {
          client.status = input.new_status as ClientStatus;
          client.is_active = client.status === "active";
          updated += 1;
        }
      }
      return ok({ deleted: 0, skipped: 0, updated, errors: [] });
    }],
    ["POST", "/api/v1/clients/bulk-delete", ({ body }) => {
      const ids = new Set(((body as { client_ids?: number[] }).client_ids ?? []).map(Number));
      const before = clients.length;
      clients = clients.filter((c) => !ids.has(c.id));
      return ok({ deleted: before - clients.length, skipped: 0, updated: 0, errors: [] });
    }],
    ["DELETE", "/api/v1/clients/attachments/:attachment_id", ({ params }) => {
      attachments = attachments.filter((a) => a.id !== Number(params.attachment_id));
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/clients/attachments/:attachment_id/download", () => ok({ ok: true })],
    ["GET", "/api/v1/clients/:id", ({ params }) => {
      const found = detail(Number(params.id));
      return found ? ok(found) : clientNotFound();
    }],
    ["GET", "/api/v1/clients/:id/email-threads", ({ params }) => {
      const c = findClient(params.id);
      if (!c) return clientNotFound();
      return ok({ email_threads: emailThreads.filter((t) => t.client_id === c.id) });
    }],
    ["GET", "/api/v1/clients/:id/legal-entities", ({ params }) => {
      const c = clients.find((x) => x.id === Number(params.id));
      if (!c) return problem(404, "Client not found");
      return ok({
        client: { id: c.id, name: c.name, email: c.email, address: c.address },
        can_edit: true,
        entities: c.id === 1
          ? [{ id: 1, client_id: 1, legal_name: "Acme Ltd", registration_number: "123", vat_number: null, country: "AT", address: null, email: null, status: "active", created_at: now, updated_at: now, label: "Acme Ltd · AT", is_active: true, is_used: false }]
          : [],
      });
    }],
    ["PUT", "/api/v1/clients/:id", ({ params, body }) => updateClient(params.id, body as Record<string, unknown>)],
    ["PATCH", "/api/v1/clients/:id", ({ params, body }) => updateClient(params.id, body as Record<string, unknown>)],
    ["DELETE", "/api/v1/clients/:id", ({ params }) => {
      if (!findClient(params.id)) return clientNotFound();
      clients = clients.filter((c) => c.id !== Number(params.id));
      return ok({ message: "Client deleted" });
    }],
    ["POST", "/api/v1/clients/:id/archive", ({ params }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      client.status = "inactive";
      client.is_active = false;
      return ok({ message: `Client "${client.name}" archived successfully`, client });
    }],
    ["POST", "/api/v1/clients/:id/activate", ({ params }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      client.status = "active";
      client.is_active = true;
      return ok({ message: `Client "${client.name}" activated successfully`, client });
    }],
    ["POST", "/api/v1/clients/:id/send-portal-password-email", ({ params }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      if (!client.portal_enabled) return problem(400, "Client portal is not enabled for this client.");
      if (!client.email) return problem(400, "Client email address is not set. Cannot send password setup email.");
      return ok({ success: true, message: `Password setup email sent successfully to ${client.email}` });
    }],
    ["POST", "/api/v1/clients/:id/invoice-unbilled", () => ok({ success: true, invoice_id: 1, invoice_number: "INV-20260304-1000", item_count: 1, total_amount: 0, warnings: [] })],
    ["GET", "/api/v1/clients/:id/attachments", ({ params }) => ok({ attachments: attachments.filter((a) => a.client_id === Number(params.id)) })],
    ["POST", "/api/v1/clients/:id/attachments", ({ params, body }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const input = (body ?? {}) as Record<string, unknown>;
      const attachment: Attachment = {
        id: Math.max(0, ...attachments.map((a) => a.id)) + 1,
        client_id: client.id,
        filename: "upload.png",
        original_filename: text(input.filename, "upload.png") ?? "upload.png",
        file_size: 512,
        file_size_display: "512 B",
        file_size_kb: 0.5,
        file_size_mb: 0,
        mime_type: "image/png",
        description: text(input.description),
        is_visible_to_client: Boolean(input.is_visible_to_client),
        uploaded_by: 1,
        uploader: "sam",
        uploaded_at: now,
        file_extension: ".png",
        is_image: true,
        is_pdf: false,
        is_document: false,
        download_url: "/api/v1/clients/attachments/0/download",
      };
      attachments = [...attachments, attachment];
      return ok({ message: "Attachment uploaded successfully", attachment }, 201);
    }],
    ["GET", "/api/v1/clients/:id/messages", ({ params }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      for (const m of messages) if (m.client_id === client.id && m.sender_type === "client" && !m.read_at) m.read_at = now;
      return ok({ messages: messages.filter((m) => m.client_id === client.id), unread_count: 0 });
    }],
    ["POST", "/api/v1/clients/:id/messages", ({ params, body }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const message: ClientMessage = {
        id: nextMessage++, client_id: client.id, sender_type: "team", sender_id: 1, sender_name: "Sam Example",
        body: text((body as { body?: string }).body, "") ?? "", attachments: [], read_at: null, created_at: now,
      };
      messages = [...messages, message];
      return ok({ success: true, message }, 201);
    }],
    ["GET", "/api/v1/clients/:id/messages/poll", ({ params, query }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const after = Number(query.get("after_id") ?? 0);
      return ok({ messages: messages.filter((m) => m.client_id === client.id && m.id > after) });
    }],
    ["GET", "/api/v1/clients/:id/notes", ({ params, query }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const page = Math.max(1, Number(query.get("page")) || 1);
      const perPage = Math.min(100, Number(query.get("per_page")) || 50);
      const importantFirst = query.get("order_by_important") !== "false";
      const all = notes.filter((n) => n.client_id === client.id).map(noteView);
      if (importantFirst) all.sort((a, b) => Number(b.is_important) - Number(a.is_important) || b.created_at.localeCompare(a.created_at));
      else all.sort((a, b) => b.created_at.localeCompare(a.created_at));
      const items = all.slice((page - 1) * perPage, page * perPage);
      return ok({ success: true, items, notes: items, total: all.length, page, per_page: perPage, pagination: { page, per_page: perPage, total: all.length } });
    }],
    ["POST", "/api/v1/clients/:id/notes", ({ params, body }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const input = body as { content?: string; is_important?: boolean };
      if (!text(input.content)) return problem(400, "Note content cannot be empty", { code: "validation_error", fields: { content: "Note content cannot be empty" } });
      const note: ClientNote = {
        id: nextNote++, content: String(input.content).trim(), client_id: client.id, client_name: client.name,
        user_id: 1, author: "sam", author_full_name: "Sam Example", author_name: "Sam Example",
        is_important: Boolean(input.is_important), created_at: now, updated_at: now, can_edit: true, can_delete: true,
      };
      notes = [...notes, note];
      return ok({ message: "Client note created successfully", note }, 201);
    }],
    ["POST", "/api/v1/clients/:id/notes/:note_id/toggle-important", ({ params }) => {
      const client = findClient(params.id);
      if (!client) return clientNotFound();
      const note = notes.find((n) => n.id === Number(params.note_id) && n.client_id === client.id);
      if (!note) return problem(404, "Note not found");
      if (!note.can_edit) return problem(403, "You do not have permission to edit this note");
      note.is_important = !note.is_important;
      note.updated_at = now;
      return ok({ success: true, is_important: note.is_important, note: noteView(note) });
    }],
    ["GET", "/api/v1/client-notes/important", ({ query }) => {
      const clientId = query.get("client_id");
      const list = notes.filter((n) => n.is_important && (!clientId || n.client_id === Number(clientId))).map(noteView);
      return ok({ success: true, notes: list });
    }],
    ["GET", "/api/v1/client-notes/recent", ({ query }) => {
      const limit = Number(query.get("limit")) || 10;
      return ok({ success: true, notes: [...notes].sort((a, b) => b.created_at.localeCompare(a.created_at)).slice(0, limit).map(noteView) });
    }],
    ["GET", "/api/v1/client-notes/user/:user_id", ({ params, query }) => {
      const userId = Number(params.user_id);
      if (userId !== 1) return problem(403, "Permission denied");
      const limit = Number(query.get("limit")) || undefined;
      const list = notes.filter((n) => n.user_id === userId).sort((a, b) => b.created_at.localeCompare(a.created_at)).map(noteView);
      return ok({ success: true, notes: limit ? list.slice(0, limit) : list });
    }],
    ["GET", "/api/v1/client-notes/:note_id", ({ params }) => {
      const note = notes.find((n) => n.id === Number(params.note_id));
      return note ? ok({ success: true, note: noteView(note) }) : problem(404, "Note not found");
    }],
    ["PUT", "/api/v1/client-notes/:note_id", ({ params, body }) => updateNote(params.note_id, body as { content?: string; is_important?: boolean })],
    ["PATCH", "/api/v1/client-notes/:note_id", ({ params, body }) => updateNote(params.note_id, body as { content?: string; is_important?: boolean })],
    ["DELETE", "/api/v1/client-notes/:note_id", ({ params }) => {
      const note = notes.find((n) => n.id === Number(params.note_id));
      if (!note) return problem(404, "Note not found");
      if (!note.can_delete) return problem(403, "You do not have permission to edit this note");
      notes = notes.filter((n) => n.id !== note.id);
      return ok({ message: "Client note deleted successfully" });
    }],

    // Contacts.
    ["GET", "/api/v1/clients/:client_id/contacts", ({ params }) => {
      const client = findClient(params.client_id);
      if (!client) return clientNotFound();
      return ok({ contacts: contacts.filter((c) => c.client_id === client.id && c.is_active) });
    }],
    ["POST", "/api/v1/clients/:client_id/contacts", ({ params, body }) => {
      const client = findClient(params.client_id);
      if (!client) return clientNotFound();
      const input = body as Record<string, unknown>;
      const first = text(input.first_name);
      const last = text(input.last_name);
      if (!first || !last) return problem(400, "first_name and last_name are required", { code: "validation_error", fields: { first_name: "first_name and last_name are required" } });
      const contact: Contact = {
        id: nextContact++, client_id: client.id, first_name: first, last_name: last, full_name: `${first} ${last}`, display_name: `${first} ${last}`,
        email: text(input.email), phone: text(input.phone), mobile: text(input.mobile), title: text(input.title),
        department: text(input.department), role: text(input.role, "contact"), is_primary: Boolean(input.is_primary),
        address: text(input.address), notes: text(input.notes), tags: (text(input.tags) ?? "").split(",").map((s) => s.trim()).filter(Boolean),
        is_active: true, created_by: 1, created_at: now, updated_at: now,
      };
      if (contact.title) contact.display_name = `${contact.full_name} - ${contact.title}`;
      if (contact.is_primary) for (const c of contacts) if (c.client_id === client.id) c.is_primary = false;
      contacts = [...contacts, contact];
      return ok({ message: "Contact created successfully", contact }, 201);
    }],
    ["GET", "/api/v1/contacts/:contact_id", ({ params }) => {
      const contact = findContact(params.contact_id);
      return contact ? ok({ contact }) : contactNotFound();
    }],
    ["PUT", "/api/v1/contacts/:contact_id", ({ params, body }) => updateContactRoute(params.contact_id, body as Record<string, unknown>)],
    ["PATCH", "/api/v1/contacts/:contact_id", ({ params, body }) => updateContactRoute(params.contact_id, body as Record<string, unknown>)],
    ["DELETE", "/api/v1/contacts/:contact_id", ({ params }) => {
      const contact = findContact(params.contact_id);
      if (!contact) return contactNotFound();
      contact.is_active = false;
      contact.is_primary = false;
      contact.updated_at = now;
      return ok({ message: "Contact deleted successfully" });
    }],
    ["POST", "/api/v1/contacts/:contact_id/set-primary", ({ params }) => {
      const contact = findContact(params.contact_id);
      if (!contact) return contactNotFound();
      for (const c of contacts) if (c.client_id === contact.client_id) c.is_primary = false;
      contact.is_primary = true;
      contact.updated_at = now;
      return ok({ message: "Contact set as primary", contact });
    }],
    ["GET", "/api/v1/contacts/:contact_id/communications", ({ params }) => {
      const contact = findContact(params.contact_id);
      if (!contact) return contactNotFound();
      return ok({ communications: communications.filter((c) => c.contact_id === contact.id).sort((a, b) => b.communication_date.localeCompare(a.communication_date)) });
    }],
    ["POST", "/api/v1/contacts/:contact_id/communications", ({ params, body }) => {
      const contact = findContact(params.contact_id);
      if (!contact) return contactNotFound();
      const input = body as Record<string, unknown>;
      const comm: Communication = {
        id: Math.max(0, ...communications.map((c) => c.id)) + 1,
        contact_id: contact.id,
        type: text(input.type, "note") ?? "note",
        subject: text(input.subject),
        content: text(input.content),
        direction: text(input.direction, "outbound") ?? "outbound",
        status: text(input.status, "completed"),
        communication_date: text(input.communication_date, now) ?? now,
        follow_up_date: text(input.follow_up_date),
        related_project_id: null,
        related_quote_id: null,
        related_deal_id: null,
        created_by: 1,
        created_at: now,
        updated_at: now,
      };
      communications = [...communications, comm];
      return ok({ message: "Communication created", communication: comm }, 201);
    }],
    ["GET", "/api/v1/communication-templates", () => ok({ templates })],
    ["POST", "/api/v1/communication-templates", ({ body }) => {
      const input = body as Record<string, unknown>;
      const name = text(input.name);
      if (!name) return problem(400, "Name is required", { code: "validation_error", fields: { name: "Name is required" } });
      const template: CommunicationTemplate = {
        id: nextTemplate++, name, type: text(input.type, "email") ?? "email", subject: text(input.subject),
        content: text(input.content), direction: text(input.direction, "outbound") ?? "outbound", is_active: true,
        created_by: 1, created_at: now, updated_at: now,
      };
      templates = [...templates, template];
      return ok({ message: "Template created", template }, 201);
    }],
    ["GET", "/api/v1/communication-templates/:id", ({ params }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      return template ? ok({ template }) : problem(404, "Template not found");
    }],
    ["PUT", "/api/v1/communication-templates/:id", ({ params, body }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      if (!template) return problem(404, "Template not found");
      const input = body as Record<string, unknown>;
      template.name = text(input.name, template.name) ?? template.name;
      template.type = text(input.type, template.type) ?? template.type;
      template.direction = text(input.direction, template.direction) ?? template.direction;
      if ("subject" in input) template.subject = text(input.subject);
      if ("content" in input) template.content = text(input.content);
      template.updated_at = now;
      return ok({ message: "Template updated", template });
    }],
  ];

  function updateClient(id: string | undefined, input: Record<string, unknown>) {
    const client = findClient(id);
    if (!client) return clientNotFound();
    const nullable = (key: string, current: string | null) => (key in input ? text(input[key]) : current);
    const name = text(input.name, client.name) ?? client.name;
    if (clients.some((c) => c.id !== client.id && c.name.toLowerCase() === name.toLowerCase())) {
      return problem(400, "A client with this name already exists", { code: "validation_error", fields: { name: "A client with this name already exists" } });
    }
    client.name = name;
    client.description = nullable("description", client.description);
    client.contact_person = nullable("contact_person", client.contact_person);
    client.email = nullable("email", client.email);
    client.phone = nullable("phone", client.phone);
    client.address = nullable("address", client.address);
    client.street = nullable("street", client.street);
    client.postcode = nullable("postcode", client.postcode);
    client.city = nullable("city", client.city);
    client.country = nullable("country", client.country);
    client.vat_id = nullable("vat_id", client.vat_id);
    client.leitweg_id = nullable("leitweg_id", client.leitweg_id);
    client.sdi_codice_destinatario = nullable("sdi_codice_destinatario", client.sdi_codice_destinatario);
    client.pec_email = nullable("pec_email", client.pec_email);
    client.codice_fiscale = nullable("codice_fiscale", client.codice_fiscale);
    client.provincia = nullable("provincia", client.provincia);
    if ("default_hourly_rate" in input) client.default_hourly_rate = num(input.default_hourly_rate);
    if ("billable" in input) client.billable = Boolean(input.billable);
    if ("prepaid_hours_monthly" in input) client.prepaid_hours_monthly = num(input.prepaid_hours_monthly);
    if ("prepaid_reset_day" in input) client.prepaid_reset_day = num(input.prepaid_reset_day, 1) ?? 1;
    if ("portal_enabled" in input) client.portal_enabled = Boolean(input.portal_enabled);
    if (client.portal_enabled) {
      if ("portal_issues_enabled" in input) client.portal_issues_enabled = Boolean(input.portal_issues_enabled);
      if ("portal_username" in input) {
        const username = text(input.portal_username);
        if (!username) return problem(400, "Portal username is required when enabling portal access.", { code: "validation_error", fields: { portal_username: "Portal username is required when enabling portal access." } });
        if (clients.some((c) => c.id !== client.id && c.portal_username === username)) {
          return problem(400, "This portal username is already in use by another client.", { code: "validation_error", fields: { portal_username: "This portal username is already in use by another client." } });
        }
        client.portal_username = username;
      }
      if ("custom_domain" in input) client.custom_domain = text(input.custom_domain);
    } else {
      client.portal_issues_enabled = false;
      client.portal_username = null;
      client.custom_domain = null;
    }
    if ("reminder_policy_id" in input) client.reminder_policy_id = num(input.reminder_policy_id);
    if ("custom_fields" in input && input.custom_fields && typeof input.custom_fields === "object") {
      const fields: Record<string, string> = {};
      for (const [key, value] of Object.entries(input.custom_fields as Record<string, unknown>)) fields[key] = String(value);
      client.custom_fields = fields;
    }
    client.updated_at = now;
    return ok({ message: "Client updated successfully", client, cascaded_projects: 0 });
  }

  function updateNote(id: string | undefined, input: { content?: string; is_important?: boolean }) {
    const note = notes.find((n) => n.id === Number(id));
    if (!note) return problem(404, "Note not found");
    if (!note.can_edit) return problem(403, "You do not have permission to edit this note");
    if (input.content !== undefined) {
      const content = text(input.content);
      if (!content) return problem(400, "Note content cannot be empty", { code: "validation_error", fields: { content: "Note content cannot be empty" } });
      note.content = content;
    }
    if (input.is_important !== undefined) note.is_important = Boolean(input.is_important);
    note.updated_at = now;
    return ok({ success: true, message: "Client note updated successfully", note: noteView(note) });
  }

  function updateContactRoute(id: string | undefined, input: Record<string, unknown>) {
    const contact = findContact(id);
    if (!contact) return contactNotFound();
    updateContact(contact, input);
    if (contact.is_primary) for (const c of contacts) if (c.client_id === contact.client_id && c.id !== contact.id) c.is_primary = false;
    return ok({ message: "Contact updated successfully", contact });
  }
}
