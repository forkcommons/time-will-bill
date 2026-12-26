// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Comment, CommentAttachment, Definition, LinkTemplate } from "./types/index.ts";

const instant = (minutesAgo: number) => new Date(Date.now() - minutesAgo * 60_000).toISOString().slice(0, 19) + "Z";
const now = () => new Date().toISOString().slice(0, 19) + "Z";

const targets: Record<string, Record<number, string>> = {
  project: { 1: "Harbour lease" },
  task: { 1: "Check the annexes" },
  quote: { 1: "Lease draft" },
};

function targetName(body: { project_id?: number | null; task_id?: number | null; quote_id?: number | null }): {
  type: string;
  name: string;
} {
  if (body.project_id) return { type: "project", name: targets.project[body.project_id] ?? "Project" };
  if (body.task_id) return { type: "task", name: targets.task[body.task_id] ?? "Task" };
  if (body.quote_id) return { type: "quote", name: targets.quote[body.quote_id] ?? "Quote" };
  return { type: "unknown", name: "Unknown" };
}

function listPage<T>(all: T[], query: URLSearchParams) {
  const page = Math.max(1, Number(query.get("page")) || 1);
  const per_page = Math.min(100, Math.max(1, Number(query.get("per_page")) || 25));
  const sort = query.get("sort") ?? "";
  const desc = sort.startsWith("-");
  const key = sort.replace(/^-/, "");
  const rows = [...all];
  if (key) {
    rows.sort((a, b) => {
      const av = (a as unknown as Record<string, unknown>)[key];
      const bv = (b as unknown as Record<string, unknown>)[key];
      const order = String(av ?? "") < String(bv ?? "") ? -1 : String(av ?? "") > String(bv ?? "") ? 1 : 0;
      return desc ? -order : order;
    });
  }
  return { items: rows.slice((page - 1) * per_page, page * per_page), total: rows.length, page, per_page };
}

export function mock(): MockRoute[] {
  const attachment = (id: number, commentId: number): CommentAttachment => ({
    id,
    comment_id: commentId,
    filename: `stored-${id}.png`,
    original_filename: "floor-plan.png",
    file_size: 1024,
    file_size_display: "1.0 KB",
    mime_type: "image/png",
    uploaded_by: 1,
    uploader: "sam",
    uploaded_at: instant(90),
    file_extension: ".png",
    is_image: true,
    is_pdf: false,
    is_document: false,
    download_url: `/api/v1/comments/attachments/${id}/download`,
  });
  let nextAttachment = 2;
  const comments: Comment[] = [
    {
      id: 1,
      content: "Please check the floor plan before Friday.\nThe annex still needs a signature.",
      project_id: 1,
      task_id: null,
      quote_id: null,
      user_id: 1,
      client_contact_id: null,
      author: "sam",
      author_full_name: "Sam Example",
      created_at: instant(120),
      updated_at: instant(90),
      parent_id: null,
      is_reply: false,
      reply_count: 1,
      target_type: "project",
      target_name: "Harbour lease",
      is_internal: true,
      is_client_comment: false,
      attachments: [attachment(1, 1)],
    },
    {
      id: 2,
      content: "Thanks, I will look today and leave a note.",
      project_id: 1,
      task_id: null,
      quote_id: null,
      user_id: 2,
      client_contact_id: null,
      author: "ann",
      author_full_name: "Ann Example",
      created_at: instant(60),
      updated_at: instant(60),
      parent_id: 1,
      is_reply: true,
      reply_count: 0,
      target_type: "project",
      target_name: "Harbour lease",
      is_internal: true,
      is_client_comment: false,
      attachments: [],
    },
    {
      id: 3,
      content: "The second annex is missing a date.",
      project_id: null,
      task_id: 1,
      quote_id: null,
      user_id: 1,
      client_contact_id: null,
      author: "sam",
      author_full_name: "Sam Example",
      created_at: instant(45),
      updated_at: instant(45),
      parent_id: null,
      is_reply: false,
      reply_count: 0,
      target_type: "task",
      target_name: "Check the annexes",
      is_internal: true,
      is_client_comment: false,
      attachments: [],
    },
    {
      id: 4,
      content: "We shared the draft with the client.",
      project_id: null,
      task_id: null,
      quote_id: 1,
      user_id: 2,
      client_contact_id: null,
      author: "ann",
      author_full_name: "Ann Example",
      created_at: instant(30),
      updated_at: instant(30),
      parent_id: null,
      is_reply: false,
      reply_count: 0,
      target_type: "quote",
      target_name: "Lease draft",
      is_internal: false,
      is_client_comment: false,
      attachments: [],
    },
  ];
  let definitions: Definition[] = [
    {
      id: 1,
      field_key: "debtor_number",
      entity_type: "client",
      label: "Debtor Number",
      description: "Customer number in the ERP system",
      is_mandatory: true,
      is_active: true,
      order: 1,
      created_by: 1,
      created_at: instant(500),
      updated_at: instant(500),
      client_count: 3,
    },
    {
      id: 2,
      field_key: "cost_center",
      entity_type: "project",
      label: "Cost centre",
      description: null,
      is_mandatory: false,
      is_active: true,
      order: 2,
      created_by: 1,
      created_at: instant(400),
      updated_at: instant(400),
      client_count: 0,
    },
    {
      id: 3,
      field_key: "ticket_ref",
      entity_type: "time_entry",
      label: "Ticket reference",
      description: "Help desk ticket for this hour",
      is_mandatory: false,
      is_active: false,
      order: 3,
      created_by: 1,
      created_at: instant(300),
      updated_at: instant(300),
      client_count: 0,
    },
  ];
  let templates: LinkTemplate[] = [
    {
      id: 1,
      name: "ERP System Link",
      description: "Open the customer in the ERP",
      url_template: "https://erp.example.test/customer/%value%",
      icon: "fas fa-external-link-alt",
      field_key: "debtor_number",
      is_active: true,
      order: 1,
      created_by: 1,
      created_at: instant(500),
      updated_at: instant(500),
    },
    {
      id: 2,
      name: "Ticket board",
      description: null,
      url_template: "https://tickets.example.test/issue/{value}",
      icon: "fas fa-link",
      field_key: "ticket_ref",
      is_active: false,
      order: 2,
      created_by: 1,
      created_at: instant(400),
      updated_at: instant(400),
    },
  ];
  const commentsById = (id: number) => comments.find((c) => c.id === id);
  const nextId = (rows: { id: number }[]) => Math.max(0, ...rows.map((r) => r.id)) + 1;

  return [
    // ---- Comments ----
    ["GET", "/api/v1/comments/recent", ({ query }) => {
      const limit = Math.max(0, Number(query.get("limit")) || 10);
      return ok({ success: true, comments: [...comments].sort((a, b) => (a.created_at < b.created_at ? 1 : -1)).slice(0, limit) });
    }],
    ["GET", "/api/v1/comments/user/:user_id", ({ params, query }) => {
      const limit = Math.max(0, Number(query.get("limit")) || 0);
      const mine = comments.filter((c) => c.user_id === Number(params.user_id));
      return ok({ success: true, comments: limit ? mine.slice(0, limit) : mine });
    }],
    ["GET", "/api/v1/comments/attachments/:id/download", () => ok({ ok: true })],
    ["DELETE", "/api/v1/comments/attachments/:id", ({ params }) => {
      const id = Number(params.id);
      for (const comment of comments) comment.attachments = comment.attachments.filter((a) => a.id !== id);
      return ok({ success: true, message: "Attachment deleted successfully" });
    }],
    ["POST", "/api/v1/comments/:id/attachments", ({ params }) => {
      const comment = commentsById(Number(params.id));
      if (!comment) return problem(404, "Comment not found");
      const created: CommentAttachment = {
        ...attachment(nextAttachment++, comment.id),
        original_filename: "attachment.png",
      };
      comment.attachments = [...comment.attachments, created];
      return ok({ success: true, message: "Attachment uploaded successfully", attachment: created }, 201);
    }],
    ["GET", "/api/v1/comments", ({ query }) => {
      const project = query.get("project_id");
      const task = query.get("task_id");
      const quote = query.get("quote_id");
      if (!project && !task && !quote) return problem(400, "project_id, task_id, or quote_id is required");
      const includeReplies = (query.get("include_replies") ?? "true") !== "false";
      const includeInternal = (query.get("include_internal") ?? "true") !== "false";
      const found = comments.filter((c) => {
        if (project && c.project_id !== Number(project)) return false;
        if (task && c.task_id !== Number(task)) return false;
        if (quote && c.quote_id !== Number(quote)) return false;
        if (!includeReplies && c.parent_id !== null) return false;
        if (quote && !includeInternal && c.is_internal) return false;
        return true;
      });
      return ok({ success: true, comments: found });
    }],
    ["GET", "/api/v1/comments/:id", ({ params }) => {
      const comment = commentsById(Number(params.id));
      if (!comment) return problem(404, "Comment not found");
      return ok({ success: true, comment });
    }],
    ["POST", "/api/v1/comments", ({ body }) => {
      const input = body as {
        content?: string;
        project_id?: number | null;
        task_id?: number | null;
        quote_id?: number | null;
        parent_id?: number | null;
        is_internal?: boolean;
      };
      const content = (input.content ?? "").trim();
      if (!content) return problem(400, "Comment content cannot be empty", { code: "validation_error", fields: { content: "Comment content cannot be empty" } });
      const chosen = [input.project_id, input.task_id, input.quote_id].filter((x) => x !== null && x !== undefined);
      if (chosen.length !== 1) return problem(400, "Comment must be associated with a project, task, or quote", { code: "validation_error" });
      const parent = input.parent_id ? commentsById(input.parent_id) : undefined;
      if (input.parent_id && !parent) return problem(404, "Parent comment not found");
      const target = targetName(input);
      const created: Comment = {
        id: nextId(comments),
        content,
        project_id: input.project_id ?? null,
        task_id: input.task_id ?? null,
        quote_id: input.quote_id ?? null,
        user_id: 1,
        client_contact_id: null,
        author: "sam",
        author_full_name: "Sam Example",
        created_at: now(),
        updated_at: now(),
        parent_id: input.parent_id ?? null,
        is_reply: Boolean(input.parent_id),
        reply_count: 0,
        target_type: target.type,
        target_name: target.name,
        is_internal: input.is_internal ?? true,
        is_client_comment: false,
        attachments: [],
      };
      comments.push(created);
      if (parent) parent.reply_count += 1;
      return ok({ success: true, message: "Comment created successfully", comment: created, comment_id: created.id }, 201);
    }],
    ["PUT", "/api/v1/comments/:id", ({ params, body }) => {
      const comment = commentsById(Number(params.id));
      if (!comment) return problem(404, "Comment not found");
      const input = body as { content?: string };
      const content = (input.content ?? "").trim();
      if (!content) return problem(400, "Comment content cannot be empty", { code: "validation_error", fields: { content: "Comment content cannot be empty" } });
      comment.content = content;
      comment.updated_at = now();
      return ok({ success: true, message: "Comment updated successfully", comment });
    }],
    ["PATCH", "/api/v1/comments/:id", ({ params, body }) => {
      const comment = commentsById(Number(params.id));
      if (!comment) return problem(404, "Comment not found");
      const input = body as { content?: string };
      const content = (input.content ?? "").trim();
      if (!content) return problem(400, "Comment content cannot be empty", { code: "validation_error", fields: { content: "Comment content cannot be empty" } });
      comment.content = content;
      comment.updated_at = now();
      return ok({ success: true, message: "Comment updated successfully", comment });
    }],
    ["DELETE", "/api/v1/comments/:id", ({ params }) => {
      const id = Number(params.id);
      const comment = commentsById(id);
      if (!comment) return problem(404, "Comment not found");
      if (comment.reply_count > 0) {
        comment.content = "[Comment deleted]";
        comment.updated_at = now();
      } else {
        comments.splice(comments.indexOf(comment), 1);
        const parent = comment.parent_id ? commentsById(comment.parent_id) : undefined;
        if (parent) parent.reply_count = Math.max(0, parent.reply_count - 1);
      }
      return ok({ success: true, message: "Comment deleted successfully" });
    }],
    // ---- Custom field definitions ----
    ["GET", "/api/v1/custom-field-definitions", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const entity = query.get("entity_type");
      const active = query.get("active");
      const rows = definitions.filter(
        (d) =>
          (!q || d.field_key.toLowerCase().includes(q) || d.label.toLowerCase().includes(q) || (d.description ?? "").toLowerCase().includes(q)) &&
          (!entity || d.entity_type === entity) &&
          (!active || String(d.is_active) === active),
      );
      const page = listPage(rows, query);
      return ok({ ...page, definitions: page.items });
    }],
    ["POST", "/api/v1/custom-field-definitions", ({ body }) => {
      const input = body as Partial<Definition>;
      const field_key = (input.field_key ?? "").trim();
      const label = (input.label ?? "").trim();
      if (!field_key) return problem(400, "Field key is required", { fields: { field_key: "Field key is required" } });
      if (!label) return problem(400, "Label is required", { fields: { label: "Label is required" } });
      if (!/^[A-Za-z0-9_]+$/.test(field_key)) {
        return problem(400, "Field key must contain only letters, numbers, and underscores", {
          fields: { field_key: "Field key must contain only letters, numbers, and underscores" },
        });
      }
      if (definitions.some((d) => d.field_key === field_key)) {
        return problem(409, "A custom field definition with this key already exists", {
          fields: { field_key: "A custom field definition with this key already exists" },
        });
      }
      const created: Definition = {
        id: nextId(definitions),
        field_key,
        entity_type: input.entity_type ?? "client",
        label,
        description: input.description ?? "",
        is_mandatory: input.is_mandatory ?? false,
        is_active: input.is_active ?? true,
        order: input.order ?? 0,
        created_by: 1,
        created_at: now(),
        updated_at: now(),
        client_count: 0,
      };
      definitions = [...definitions, created];
      return ok({ success: true, message: "Custom field definition created successfully", definition: created }, 201);
    }],
    ["GET", "/api/v1/custom-field-definitions/:id", ({ params }) => {
      const found = definitions.find((d) => d.id === Number(params.id));
      return found ? ok({ definition: found }) : problem(404, "Custom field definition not found");
    }],
    ["PUT", "/api/v1/custom-field-definitions/:id", ({ params, body }) => {
      const found = definitions.find((d) => d.id === Number(params.id));
      if (!found) return problem(404, "Custom field definition not found");
      const input = body as Partial<Definition>;
      Object.assign(found, {
        field_key: input.field_key ?? found.field_key,
        entity_type: input.entity_type ?? found.entity_type,
        label: input.label ?? found.label,
        description: input.description ?? found.description,
        is_mandatory: input.is_mandatory ?? found.is_mandatory,
        is_active: input.is_active ?? found.is_active,
        order: input.order ?? found.order,
        updated_at: now(),
      });
      return ok({ success: true, message: "Custom field definition updated successfully", definition: found });
    }],
    ["PATCH", "/api/v1/custom-field-definitions/:id", ({ params, body }) => {
      const found = definitions.find((d) => d.id === Number(params.id));
      if (!found) return problem(404, "Custom field definition not found");
      Object.assign(found, body as Partial<Definition>, { updated_at: now() });
      return ok({ success: true, message: "Custom field definition updated successfully", definition: found });
    }],
    ["DELETE", "/api/v1/custom-field-definitions/:id", ({ params }) => {
      const id = Number(params.id);
      const found = definitions.find((d) => d.id === id);
      if (!found) return problem(404, "Custom field definition not found");
      definitions = definitions.filter((d) => d.id !== id);
      return ok({ success: true, message: "Custom field definition deleted successfully", removed_from_clients: 0 });
    }],
    // ---- Link templates ----
    ["GET", "/api/v1/link-templates", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const field = query.get("field_key");
      const active = query.get("active");
      const rows = templates.filter(
        (t) =>
          (!q || t.name.toLowerCase().includes(q) || (t.description ?? "").toLowerCase().includes(q) || t.url_template.toLowerCase().includes(q) || t.field_key.toLowerCase().includes(q)) &&
          (!field || t.field_key === field) &&
          (!active || String(t.is_active) === active),
      );
      const page = listPage(rows, query);
      return ok({ ...page, link_templates: page.items });
    }],
    ["POST", "/api/v1/link-templates", ({ body }) => {
      const input = body as Partial<LinkTemplate>;
      const name = (input.name ?? "").trim();
      const url = (input.url_template ?? "").trim();
      const field = (input.field_key ?? "").trim();
      if (!name) return problem(400, "Template name is required", { fields: { name: "Template name is required" } });
      if (!url) return problem(400, "URL template is required", { fields: { url_template: "URL template is required" } });
      if (!url.includes("{value}") && !url.includes("%value%")) {
        return problem(400, "URL template must contain {value} or %value% placeholder", {
          fields: { url_template: "URL template must contain {value} or %value% placeholder" },
        });
      }
      if (!field) return problem(400, "Field key is required", { fields: { field_key: "Field key is required" } });
      const created: LinkTemplate = {
        id: nextId(templates),
        name,
        description: input.description ?? "",
        url_template: url,
        icon: (input.icon ?? "").trim() || "fas fa-external-link-alt",
        field_key: field,
        is_active: input.is_active ?? true,
        order: input.order ?? 0,
        created_by: 1,
        created_at: now(),
        updated_at: now(),
      };
      templates = [...templates, created];
      return ok({ success: true, message: "Link template created successfully", link_template: created }, 201);
    }],
    ["GET", "/api/v1/link-templates/:id", ({ params }) => {
      const found = templates.find((t) => t.id === Number(params.id));
      return found ? ok({ link_template: found }) : problem(404, "Link template not found");
    }],
    ["PUT", "/api/v1/link-templates/:id", ({ params, body }) => {
      const found = templates.find((t) => t.id === Number(params.id));
      if (!found) return problem(404, "Link template not found");
      const input = body as Partial<LinkTemplate>;
      Object.assign(found, {
        name: input.name ?? found.name,
        description: input.description ?? found.description,
        url_template: input.url_template ?? found.url_template,
        icon: (input.icon ?? "").trim() || "fas fa-external-link-alt",
        field_key: input.field_key ?? found.field_key,
        is_active: input.is_active ?? found.is_active,
        order: input.order ?? found.order,
        updated_at: now(),
      });
      return ok({ success: true, message: "Link template updated successfully", link_template: found });
    }],
    ["PATCH", "/api/v1/link-templates/:id", ({ params, body }) => {
      const found = templates.find((t) => t.id === Number(params.id));
      if (!found) return problem(404, "Link template not found");
      Object.assign(found, body as Partial<LinkTemplate>, { updated_at: now() });
      return ok({ success: true, message: "Link template updated successfully", link_template: found });
    }],
    ["DELETE", "/api/v1/link-templates/:id", ({ params }) => {
      const id = Number(params.id);
      if (!templates.some((t) => t.id === id)) return problem(404, "Link template not found");
      templates = templates.filter((t) => t.id !== id);
      return ok({ success: true, message: "Link template deleted successfully" });
    }],
    // ---- Tags ----
    ["GET", "/api/v1/tags", ({ query }) => {
      const limit = Math.min(100, Math.max(0, Number(query.get("limit")) || 30));
      return ok({ tags: ["admin", "meeting", "travel"].slice(0, limit) });
    }],
  ];
}
