// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type {
  Quote,
  QuoteAnalytics,
  QuoteAttachment,
  QuoteImage,
  QuoteItem,
  QuotePdfTemplate,
  QuoteStatus,
  QuoteTemplate,
  QuoteVersion,
} from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";
const DAY = "2026-03-04";

const defaultTemplateJson = (size: string) => ({
  page: { size, margin: { top: 20, right: 20, bottom: 20, left: 20 } },
  elements: [
    { type: "text", x: 56.7, y: 66.7, text: "QUOTE", width: 300, style: { font: "Helvetica-Bold", size: 28, color: "#000000", align: "left" } },
    { type: "text", x: 56.7, y: 106.7, text: "{{ settings.company_name if settings.company_name else 'Your Company Name' }}", width: 300, style: { font: "Helvetica-Bold", size: 12, color: "#000000", align: "left" } },
    { type: "text", x: 56.7, y: 201.7, text: "Prepared for:", width: 300, style: { font: "Helvetica-Bold", size: 10, color: "#000000", align: "left" } },
    { type: "text", x: 56.7, y: 221.7, text: "{{ quote.client_name if quote.client_name else 'Client Name' }}", width: 300, style: { font: "Helvetica", size: 10, color: "#000000", align: "left" } },
    {
      type: "table", x: 56.7, y: 311.7, width: 481.9,
      columns: [
        { header: "Description", width: 250, field: "description", align: "left" },
        { header: "Qty", width: 70, field: "quantity", align: "center" },
        { header: "Unit Price", width: 110, field: "unit_price", align: "right" },
        { header: "Total", width: 110, field: "total_amount", align: "right" },
      ],
      data: "{{ quote.all_line_items }}",
      row_template: { description: "{{ item.description }}", quantity: "{{ item.quantity }}", unit_price: "{{ format_money(item.unit_price) }}", total_amount: "{{ format_money(item.total_amount) }}" },
      style: { headerBackground: "#f8f9fa", headerTextColor: "#000000", rowBackground: "#ffffff", rowTextColor: "#000000" },
    },
    { type: "text", x: 338.6, y: 431.7, text: "Subtotal:", width: 100, style: { font: "Helvetica", size: 10, color: "#000000", align: "right" } },
    { type: "text", x: 448.6, y: 431.7, text: "{{ format_money(quote.subtotal) if quote.subtotal else '0.00' }}", width: 90, style: { font: "Helvetica", size: 10, color: "#000000", align: "right" } },
    { type: "text", x: 338.6, y: 496.7, text: "Total:", width: 100, style: { font: "Helvetica-Bold", size: 11, color: "#000000", align: "right" } },
    { type: "text", x: 448.6, y: 496.7, text: "{{ format_money(quote.total_amount) if quote.total_amount else '0.00' }}", width: 90, style: { font: "Helvetica-Bold", size: 11, color: "#000000", align: "right" } },
  ],
  styles: { default: { font: "Helvetica", size: 10, color: "#000000" } },
});

/** The small client portal view of a quote: no internal notes or staff fields. */
function portalQuote(q: Quote) {
  return {
    id: q.id, quote_number: q.quote_number, client_name: q.client_name, client_email: q.client_email,
    title: q.title, description: q.description, status: q.status, subtotal: q.subtotal,
    discount_type: q.discount_type, discount_amount: q.discount_amount, discount_value: q.discount_value,
    subtotal_after_discount: q.subtotal_after_discount, tax_rate: q.tax_rate, tax_amount: q.tax_amount,
    total_amount: q.total_amount, currency_code: q.currency_code, valid_until: q.valid_until,
    created_at: q.created_at, payment_terms: q.payment_terms, terms: q.terms,
    signature_data: q.signature_data, signed_at: q.signed_at, signed_by_name: q.signed_by_name,
    signed_by_email: q.signed_by_email, is_signed: q.is_signed, is_expired: q.is_expired,
    items: q.items.map((item) => ({
      id: item.id, line_kind: item.line_kind, display_name: item.display_name, category: item.category,
      description: item.description, quantity: item.quantity, unit_price: item.unit_price,
      total_amount: item.total_amount, unit: item.unit, sku: item.sku,
    })),
  };
}

export function mock(): MockRoute[] {
  let nextQuote = 10;
  let nextItem = 100;
  let nextTemplate = 10;
  let nextAttachment = 10;
  let nextImage = 10;

  const item = (
    quote_id: number,
    position: number,
    description: string,
    quantity: number,
    unit_price: number,
    extra: Partial<QuoteItem> = {},
  ): QuoteItem => ({
    id: nextItem++,
    quote_id,
    line_kind: "item",
    display_name: null,
    category: null,
    line_date: null,
    sku: null,
    description,
    quantity,
    unit_price,
    total_amount: Math.round(quantity * unit_price * 100) / 100,
    unit: null,
    stock_item_id: null,
    warehouse_id: null,
    is_stock_item: false,
    position,
    created_at: NOW,
    ...extra,
  });

  const totals = (q: Quote): Quote => {
    const subtotal = Math.round(q.items.reduce((sum, i) => sum + i.total_amount, 0) * 100) / 100;
    const discount_value =
      q.discount_type && q.discount_amount
        ? q.discount_type === "percentage"
          ? Math.round(subtotal * (q.discount_amount / 100) * 100) / 100
          : Math.min(q.discount_amount, subtotal)
        : 0;
    const after = subtotal - discount_value;
    const tax_amount = Math.round(after * (q.tax_rate / 100) * 100) / 100;
    return {
      ...q,
      subtotal,
      discount_value,
      subtotal_after_discount: after,
      tax_amount,
      total_amount: after + tax_amount,
      is_draft: q.status === "draft",
      is_sent: q.status === "sent",
      is_accepted: q.status === "accepted",
      is_rejected: q.status === "rejected",
      is_expired: Boolean(q.valid_until && q.valid_until < DAY),
      can_be_accepted: q.status === "sent" && !(q.valid_until && q.valid_until < DAY),
      can_be_sent: q.status === "draft" && (!q.requires_approval || q.approval_status === "approved"),
      has_project: q.project_id !== null,
    };
  };

  const base = (id: number, number: string, client_name: string, title: string, status: QuoteStatus, total: number): Quote =>
    totals({
      id,
      quote_number: number,
      client_id: id,
      client_name,
      client_email: "client@example.test",
      title,
      description: "Rebuild of the public website and the booking pages.",
      status,
      subtotal: total,
      discount_type: null,
      discount_amount: 0,
      discount_value: 0,
      discount_reason: null,
      coupon_code: null,
      subtotal_after_discount: total,
      tax_rate: 0,
      tax_amount: 0,
      total_amount: total,
      currency_code: "EUR",
      valid_until: "2026-03-31",
      sent_at: status === "draft" ? null : NOW,
      accepted_at: status === "accepted" ? NOW : null,
      rejected_at: status === "rejected" ? NOW : null,
      project_id: status === "accepted" ? 1 : null,
      created_by: 1,
      creator_name: "Sam Example",
      accepted_by: status === "accepted" ? 1 : null,
      created_at: NOW,
      updated_at: NOW,
      notes: "Internal note: fixed price, two milestones.",
      terms: "Valid for 30 days. 50% at the start.",
      payment_terms: "Net 30",
      visible_to_client: status !== "draft",
      requires_approval: false,
      approval_level: 1,
      approval_status: "not_required",
      approved_by: null,
      approver_name: null,
      approved_at: null,
      rejected_by: null,
      rejecter_name: null,
      rejection_reason: null,
      signature_data: null,
      signed_at: null,
      signed_by_name: null,
      signed_by_email: null,
      signed_ip: null,
      is_signed: false,
      template_id: null,
      is_draft: status === "draft",
      is_sent: status === "sent",
      is_accepted: status === "accepted",
      is_rejected: status === "rejected",
      is_expired: status === "expired",
      can_be_accepted: false,
      can_be_sent: false,
      has_project: false,
      items: [],
    });

  const q1 = base(1, "QUO-20260304-001", "Example Client", "Website rebuild", "draft", 1300);
  q1.items = [
    item(1, 0, "Design and build of the new pages", 10, 100, { unit: "hours" }),
    item(1, 1, "Hotel for the on-site review", 1, 150, { line_kind: "expense", display_name: "Hotel", category: "travel", line_date: "2026-03-03" }),
    item(1, 2, "Network cable", 3, 50, { line_kind: "good", display_name: "Cable", category: "product", sku: "SKU-9" }),
  ];
  const q2 = base(2, "QUO-20260304-002", "Second Client with a rather long company name", "Harbour lease review", "sent", 4820.5);
  q2.items = [item(2, 0, "Review of the lease and its annexes", 40, 120.5125, { unit: "hours" })];
  const q3 = base(3, "QUO-20260304-003", "Example Client", "Shop fit-out", "accepted", 990);
  q3.items = [item(3, 0, "Shop fit-out plan", 1, 990)];
  const q4 = base(4, "QUO-20260304-004", "Third Client", "Old offer", "rejected", 260);
  q4.items = [item(4, 0, "Small repair", 2, 130)];
  let quotes: Quote[] = [q1, q2, q3, q4].map(totals);

  let templates: QuoteTemplate[] = [
    {
      id: 1,
      name: "Standard consulting",
      description: "For new clients",
      default_tax_rate: 19,
      default_currency_code: "EUR",
      default_payment_terms: "Net 30",
      default_terms: "Standard terms apply.",
      default_valid_until_days: 30,
      default_requires_approval: false,
      default_approval_level: 1,
      default_items: [{ description: "Consulting", quantity: 10, unit_price: 100, unit: "hours" }],
      template_data: {},
      is_public: true,
      usage_count: 3,
      created_by: 1,
      creator: "Sam Example",
      created_at: NOW,
      updated_at: NOW,
    },
  ];

  const layouts: Record<string, QuotePdfTemplate> = {};
  const layoutOf = (size: string): QuotePdfTemplate => {
    if (!layouts[size]) {
      const value = defaultTemplateJson(size);
      layouts[size] = {
        id: size === "A4" ? 1 : nextTemplate++,
        page_size: size,
        template_html: "",
        template_css: "",
        design_json: "",
        template_json: value,
        template_json_text: JSON.stringify(value),
        date_format: "%d.%m.%Y",
        is_default: size === "A4",
        created_at: NOW,
        updated_at: NOW,
      };
    }
    return layouts[size]!;
  };
  layoutOf("A4");

  const attachments: Record<number, QuoteAttachment[]> = {};
  const images: Record<number, QuoteImage[]> = {};
  const versions: Record<number, QuoteVersion[]> = {};

  const saveLayout = (input: { page_size?: string; template_json?: unknown; template_html?: string; template_css?: string; design_json?: string; date_format?: string }) => {
    const size = input.page_size ?? "A4";
    const template = layoutOf(size);
    const parsed = typeof input.template_json === "string" ? (JSON.parse(input.template_json) as Record<string, unknown>) : ((input.template_json as Record<string, unknown> | undefined) ?? template.template_json);
    template.template_json = parsed;
    template.template_json_text = JSON.stringify(parsed);
    template.template_html = input.template_html ?? template.template_html;
    template.template_css = input.template_css ?? template.template_css;
    template.design_json = input.design_json ?? template.design_json;
    template.date_format = input.date_format ?? template.date_format;
    template.updated_at = NOW;
    return ok({ message: "PDF layout updated successfully", template });
  };

  const find = (id: string | undefined) => quotes.find((q) => q.id === Number(id));
  const missing = () => problem(404, "Quote not found");

  const analytics = (): QuoteAnalytics => {
    const count = (s: QuoteStatus) => quotes.filter((q) => q.status === s).length;
    const totalValue = quotes.reduce((sum, q) => sum + q.total_amount, 0);
    const accepted = quotes.filter((q) => q.status === "accepted");
    const acceptedValue = accepted.reduce((sum, q) => sum + q.total_amount, 0);
    const byClient = new Map<string, { count: number; total: number }>();
    for (const q of quotes) {
      const row = byClient.get(q.client_name) ?? { count: 0, total: 0 };
      row.count += 1;
      row.total += q.total_amount;
      byClient.set(q.client_name, row);
    }
    return {
      total_quotes: quotes.length,
      quotes_by_status: { draft: count("draft"), sent: count("sent"), accepted: count("accepted"), rejected: count("rejected"), expired: count("expired") },
      total_value: Math.round(totalValue * 100) / 100,
      accepted_value: Math.round(acceptedValue * 100) / 100,
      acceptance_rate: count("sent") ? Math.round((count("accepted") / count("sent")) * 1000) / 10 : 0,
      avg_value: quotes.length ? Math.round((totalValue / quotes.length) * 100) / 100 : 0,
      recent_quotes: quotes.length,
      quotes_by_client: [...byClient.entries()].map(([name, row]) => ({ name, count: row.count, total: row.total })).slice(0, 10),
    };
  };

  const readQuote = (body: unknown): Partial<Quote> & { items?: Quote["items"] } => (body ?? {}) as Partial<Quote> & { items?: Quote["items"] };

  const quoteFromInput = (id: number, number: string, input: ReturnType<typeof readQuote>, previous?: Quote): Quote => {
    const rawItems = input.items ?? previous?.items ?? [];
    const clientName = previous?.client_name ?? "Example Client";
    const baseQuote: Quote = {
      ...(previous ?? base(id, number, clientName, input.title ?? "Quote", "draft", 0)),
      id,
      quote_number: previous?.quote_number ?? number,
      client_id: input.client_id ?? previous?.client_id ?? 1,
      client_name: clientName,
      title: input.title ?? previous?.title ?? "Quote",
      description: input.description ?? previous?.description ?? null,
      tax_rate: input.tax_rate ?? previous?.tax_rate ?? 0,
      currency_code: input.currency_code ?? previous?.currency_code ?? "EUR",
      valid_until: input.valid_until ?? previous?.valid_until ?? null,
      notes: input.notes ?? previous?.notes ?? null,
      terms: input.terms ?? previous?.terms ?? null,
      payment_terms: input.payment_terms ?? previous?.payment_terms ?? null,
      requires_approval: input.requires_approval ?? previous?.requires_approval ?? false,
      visible_to_client: input.visible_to_client ?? previous?.visible_to_client ?? false,
      discount_type: input.discount_type === undefined ? previous?.discount_type ?? null : input.discount_type,
      discount_amount: input.discount_amount === undefined ? previous?.discount_amount ?? 0 : Number(input.discount_amount ?? 0),
      discount_reason: input.discount_reason === undefined ? previous?.discount_reason ?? null : input.discount_reason,
      coupon_code: input.coupon_code === undefined ? previous?.coupon_code ?? null : input.coupon_code,
      items: rawItems.map((line, position) => {
        const kind = (line.line_kind ?? "item").trim() || "item";
        return {
          ...item(id, position, line.description || line.display_name || "-", Number(line.quantity ?? 1), Number(line.unit_price ?? 0), {
            id: line.id ?? nextItem++,
            quote_id: id,
            line_kind: kind,
            display_name: kind === "item" ? null : line.display_name ?? null,
            category: kind === "item" ? null : line.category ?? null,
            line_date: kind === "expense" ? line.line_date ?? null : null,
            sku: kind === "good" ? line.sku ?? null : null,
            unit: line.unit ?? null,
            position,
          }),
        };
      }),
    };
    return totals(baseQuote);
  };

  return [
    ["GET", "/api/v1/quotes", ({ query }) => {
      const status = query.get("status");
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const client = query.get("client_id");
      const filtered = quotes.filter((quote) => {
        if (status && quote.status !== status) return false;
        if (client && quote.client_id !== Number(client)) return false;
        if (q && !`${quote.title} ${quote.quote_number} ${quote.client_name} ${quote.description ?? ""}`.toLowerCase().includes(q)) return false;
        return true;
      });
      const page = paged(filtered, query);
      const wanted = query.get("analytics") === "true" || query.get("analytics") === "1";
      return ok({
        ...page,
        quotes: page.items,
        pagination: { page: page.page, per_page: page.per_page, total: page.total, pages: Math.max(1, Math.ceil(page.total / page.per_page)) },
        ...(wanted ? { analytics: analytics() } : {}),
      });
    }],
    ["POST", "/api/v1/quotes", ({ body }) => {
      const input = readQuote(body);
      const fields: Record<string, string> = {};
      if (!input.client_id) fields.client_id = "Client is required";
      if (!input.title || !input.title.trim()) fields.title = "Quote title is required";
      if (Object.keys(fields).length) return problem(400, "Some entries are not right. Please check them.", { code: "validation_error", fields });
      const id = Math.max(0, ...quotes.map((q) => q.id)) + 1;
      const number = `QUO-20260304-${String(nextQuote++).padStart(3, "0")}`;
      const quote = quoteFromInput(id, number, input);
      quotes = [quote, ...quotes];
      return ok({ message: "Quote created successfully", quote }, 201);
    }],
    ["POST", "/api/v1/quotes/bulk-action", ({ body }) => {
      const input = (body ?? {}) as { action?: string; quote_ids?: (number | string)[] };
      const ids = (input.quote_ids ?? []).map(Number);
      let success = 0;
      let errors = 0;
      for (const id of ids) {
        const quote = quotes.find((q) => q.id === id);
        if (!quote) {
          errors += 1;
          continue;
        }
        if (input.action === "duplicate") {
          const copy = { ...quote, id: Math.max(0, ...quotes.map((q) => q.id)) + 1, quote_number: `QUO-20260304-${String(nextQuote++).padStart(3, "0")}`, status: "draft" as QuoteStatus, items: quote.items.map((i) => ({ ...i, id: nextItem++, quote_id: 0 })) };
          copy.items = copy.items.map((i) => ({ ...i, quote_id: copy.id }));
          quotes.push(totals(copy));
          success += 1;
        } else if (input.action === "mark_sent") {
          if (quote.can_be_sent) {
            quote.status = "sent";
            quote.sent_at = NOW;
            quotes = quotes.map((q) => (q.id === id ? totals(quote) : q));
            success += 1;
          } else errors += 1;
        } else if (input.action === "delete") {
          if (["draft", "rejected", "expired"].includes(quote.status)) {
            quotes = quotes.filter((q) => q.id !== id);
            success += 1;
          } else errors += 1;
        } else {
          return problem(400, "Invalid action");
        }
      }
      return ok({ success_count: success, error_count: errors, message: "Done" });
    }],
    ["GET", "/api/v1/quotes/:id", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      return ok({ quote, attachments: attachments[quote.id] ?? [], images: images[quote.id] ?? [], versions: versions[quote.id] ?? [] });
    }],
    ["PUT", "/api/v1/quotes/:id", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const updated = quoteFromInput(quote.id, quote.quote_number, readQuote(body), quote);
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote updated successfully", quote: updated });
    }],
    ["PATCH", "/api/v1/quotes/:id", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const updated = quoteFromInput(quote.id, quote.quote_number, readQuote(body), quote);
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote updated successfully", quote: updated });
    }],
    ["POST", "/api/v1/quotes/:id/edit", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (quote.status !== "draft") return problem(409, "Only draft quotes can be edited");
      const updated = quoteFromInput(quote.id, quote.quote_number, readQuote(body), quote);
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote updated successfully", quote: updated });
    }],
    ["DELETE", "/api/v1/quotes/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      quotes = quotes.filter((q) => q.id !== Number(params.id));
      return ok({ message: "Quote deleted successfully" });
    }],
    ["POST", "/api/v1/quotes/:id/delete", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (!["draft", "rejected"].includes(quote.status)) return problem(409, "Only draft or rejected quotes can be deleted");
      quotes = quotes.filter((q) => q.id !== quote.id);
      return ok({ message: "Quote deleted successfully" });
    }],
    ["POST", "/api/v1/quotes/:id/send", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (!quote.can_be_sent) return problem(409, quote.requires_approval && quote.approval_status !== "approved" ? "Quote must be approved before it can be sent" : "Only draft quotes can be sent");
      const updated = totals({ ...quote, status: "sent", sent_at: NOW });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote sent successfully", quote: updated, warnings: [] });
    }],
    ["POST", "/api/v1/quotes/:id/accept", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (!quote.can_be_accepted) return problem(409, "Quote cannot be accepted in its current state");
      const updated = totals({ ...quote, status: "accepted", accepted_at: NOW, accepted_by: 1, project_id: 20 });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote accepted and project created successfully", quote: updated, project_id: 20 });
    }],
    ["POST", "/api/v1/quotes/:id/reject", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (!["draft", "sent"].includes(quote.status)) return problem(409, "This quote cannot be rejected");
      const updated = totals({ ...quote, status: "rejected", rejected_at: NOW });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote rejected", quote: updated });
    }],
    ["POST", "/api/v1/quotes/:id/request-approval", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const updated = totals({ ...quote, approval_status: "pending" });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Approval requested successfully", quote: updated });
    }],
    ["POST", "/api/v1/quotes/:id/approve", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      if (quote.approval_status !== "pending") return problem(409, "Quote is not pending approval");
      const notes = ((body as { notes?: string } | null)?.notes ?? "").trim();
      const updated = totals({
        ...quote,
        approval_status: "approved",
        approved_by: 1,
        approver_name: "Sam Example",
        approved_at: NOW,
        notes: notes ? `${quote.notes ?? ""}\n\nApproval notes: ${notes}` : quote.notes,
      });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote approved successfully", quote: updated });
    }],
    ["POST", "/api/v1/quotes/:id/reject-approval", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const reason = ((body as { reason?: string } | null)?.reason ?? "").trim();
      if (!reason) return problem(400, "Rejection reason is required", { code: "validation_error", fields: { reason: "Rejection reason is required" } });
      const updated = totals({ ...quote, approval_status: "rejected", rejected_by: 1, rejecter_name: "Sam Example", rejection_reason: reason, rejected_at: NOW });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote approval rejected", quote: updated });
    }],
    ["POST", "/api/v1/quotes/:id/duplicate", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const id = Math.max(0, ...quotes.map((q) => q.id)) + 1;
      const copy = totals({
        ...quote,
        id,
        quote_number: `QUO-20260304-${String(nextQuote++).padStart(3, "0")}`,
        status: "draft",
        valid_until: "2026-04-03",
        requires_approval: false,
        approval_status: "not_required",
        project_id: null,
        items: quote.items.map((i, position) => ({ ...i, id: nextItem++, quote_id: id, position })),
      });
      quotes = [copy, ...quotes];
      return ok({ message: "Quote duplicated successfully", quote: copy }, 201);
    }],
    ["POST", "/api/v1/quotes/:id/send-email", ({ params }) => {
      if (!find(params.id)) return missing();
      return ok({ success: true, message: "Quote email sent successfully" });
    }],
    ["POST", "/api/v1/quotes/:id/save-template", ({ body }) => {
      const input = (body ?? {}) as { name?: string; description?: string; is_public?: boolean };
      if (!input.name?.trim()) return problem(400, "Template name is required", { code: "validation_error", fields: { name: "Template name is required" } });
      const template: QuoteTemplate = {
        id: nextTemplate++,
        name: input.name.trim(),
        description: input.description ?? null,
        default_tax_rate: 0,
        default_currency_code: "EUR",
        default_payment_terms: null,
        default_terms: null,
        default_valid_until_days: 30,
        default_requires_approval: false,
        default_approval_level: 1,
        default_items: [],
        template_data: {},
        is_public: input.is_public ?? false,
        usage_count: 0,
        created_by: 1,
        creator: "Sam Example",
        created_at: NOW,
        updated_at: NOW,
      };
      templates = [...templates, template];
      return ok({ message: "Template saved successfully", template }, 201);
    }],
    ["POST", "/api/v1/quotes/:id/apply-template", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      return ok({ message: "Template applied", quote });
    }],
    ["POST", "/api/v1/quotes/:id/attachments", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const id = nextAttachment++;
      const created: QuoteAttachment = {
        id,
        quote_id: quote.id,
        filename: "offer.pdf",
        original_filename: "offer.pdf",
        file_size: 2048,
        file_size_display: "2.0 KB",
        mime_type: "application/pdf",
        description: "Signed copy",
        is_visible_to_client: true,
        uploaded_by: 1,
        uploader: "Sam Example",
        uploaded_at: NOW,
        file_extension: ".pdf",
        is_image: false,
        is_pdf: true,
        is_document: false,
        download_url: `/api/v1/quotes/attachments/${id}/download`,
      };
      attachments[quote.id] = [created, ...(attachments[quote.id] ?? [])];
      return ok({ message: "Attachment uploaded successfully", attachment: created }, 201);
    }],
    ["GET", "/api/v1/quotes/attachments/:id/download", () => ok({ ok: true })],
    ["DELETE", "/api/v1/quotes/attachments/:id", ({ params }) => {
      for (const key of Object.keys(attachments)) {
        attachments[Number(key)] = (attachments[Number(key)] ?? []).filter((a) => a.id !== Number(params.id));
      }
      return ok({ message: "Attachment deleted successfully" });
    }],
    ["POST", "/api/v1/quotes/attachments/:id/delete", ({ params }) => {
      for (const key of Object.keys(attachments)) {
        attachments[Number(key)] = (attachments[Number(key)] ?? []).filter((a) => a.id !== Number(params.id));
      }
      return ok({ message: "Attachment deleted successfully" });
    }],
    ["POST", "/api/v1/quotes/:id/images", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const id = nextImage++;
      const created: QuoteImage = {
        id,
        quote_id: quote.id,
        filename: "mark.png",
        original_filename: "mark.png",
        file_size: 1200,
        file_size_display: "1.17 KB",
        mime_type: "image/png",
        position_x: 10,
        position_y: 20,
        width: 50,
        height: null,
        opacity: 0.5,
        z_index: 1,
        uploaded_by: 1,
        uploader: "Sam Example",
        uploaded_at: NOW,
        file_extension: ".png",
        is_image: true,
      };
      images[quote.id] = [...(images[quote.id] ?? []), created];
      return ok({ success: true, image: created }, 201);
    }],
    ["PUT", "/api/v1/quotes/:id/images/:image_id", ({ params, body }) => {
      const input = (body ?? {}) as { position_x?: number; position_y?: number; width?: number | null; height?: number | null; opacity?: number; z_index?: number };
      const list = images[Number(params.id)] ?? [];
      const image = list.find((i) => i.id === Number(params.image_id));
      if (!image) return problem(404, "Image not found");
      if (input.position_x !== undefined && input.position_x !== null) image.position_x = Number(input.position_x);
      if (input.position_y !== undefined && input.position_y !== null) image.position_y = Number(input.position_y);
      if (input.width !== undefined) image.width = input.width === null ? null : Number(input.width);
      if (input.height !== undefined) image.height = input.height === null ? null : Number(input.height);
      if (input.opacity !== undefined && input.opacity !== null) image.opacity = Number(input.opacity);
      if (input.z_index !== undefined && input.z_index !== null) image.z_index = Number(input.z_index);
      return ok({ success: true, image });
    }],
    ["POST", "/api/v1/quotes/:id/images/:image_id/position", ({ params, body }) => {
      const input = (body ?? {}) as { position_x?: number; position_y?: number; width?: number | null; height?: number | null; opacity?: number; z_index?: number };
      const list = images[Number(params.id)] ?? [];
      const image = list.find((i) => i.id === Number(params.image_id));
      if (!image) return problem(404, "Image not found");
      if (input.position_x !== undefined && input.position_x !== null) image.position_x = Number(input.position_x);
      if (input.position_y !== undefined && input.position_y !== null) image.position_y = Number(input.position_y);
      if (input.opacity !== undefined && input.opacity !== null) image.opacity = Number(input.opacity);
      if (input.z_index !== undefined && input.z_index !== null) image.z_index = Number(input.z_index);
      return ok({ success: true, image });
    }],
    ["DELETE", "/api/v1/quotes/:id/images/:image_id", ({ params }) => {
      images[Number(params.id)] = (images[Number(params.id)] ?? []).filter((i) => i.id !== Number(params.image_id));
      return ok({ success: true });
    }],
    ["POST", "/api/v1/quotes/:id/images/:image_id/delete", ({ params }) => {
      images[Number(params.id)] = (images[Number(params.id)] ?? []).filter((i) => i.id !== Number(params.image_id));
      return ok({ success: true });
    }],
    ["GET", "/api/v1/quotes/:id/images/:image_id/base64", () => ok({ success: true, data_uri: "data:image/png;base64,iVBORw0KGgo=", mime_type: "image/png" })],
    ["GET", "/api/v1/quotes/:id/versions", ({ params }) => ((find(params.id) ? ok({ versions: versions[Number(params.id)] ?? [] }) : missing()))],
    ["GET", "/api/v1/quote-templates", ({ query }) => {
      const scope = query.get("scope");
      const list = scope === "public" ? templates.filter((t) => t.is_public) : templates;
      return ok({ templates: list });
    }],
    ["POST", "/api/v1/quote-templates", ({ body }) => {
      const input = (body ?? {}) as Partial<QuoteTemplate>;
      if (!input.name?.trim()) return problem(400, "Template name is required", { code: "validation_error", fields: { name: "Template name is required" } });
      const template: QuoteTemplate = {
        id: nextTemplate++,
        name: input.name.trim(),
        description: input.description ?? null,
        default_tax_rate: input.default_tax_rate ?? 0,
        default_currency_code: input.default_currency_code ?? "EUR",
        default_payment_terms: input.default_payment_terms ?? null,
        default_terms: input.default_terms ?? null,
        default_valid_until_days: input.default_valid_until_days ?? 30,
        default_requires_approval: input.default_requires_approval ?? false,
        default_approval_level: input.default_approval_level ?? 1,
        default_items: input.default_items ?? [],
        template_data: input.template_data ?? {},
        is_public: input.is_public ?? false,
        usage_count: 0,
        created_by: 1,
        creator: "Sam Example",
        created_at: NOW,
        updated_at: NOW,
      };
      templates = [...templates, template];
      return ok({ message: "Template created successfully", template }, 201);
    }],
    ["GET", "/api/v1/quote-templates/:id", ({ params }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      return template ? ok({ template }) : problem(404, "Quote template not found");
    }],
    ["PUT", "/api/v1/quote-templates/:id", ({ params, body }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      if (!template) return problem(404, "Quote template not found");
      Object.assign(template, body ?? {});
      return ok({ message: "Template updated successfully", template });
    }],
    ["DELETE", "/api/v1/quote-templates/:id", ({ params }) => {
      templates = templates.filter((t) => t.id !== Number(params.id));
      return ok({ message: "Template deleted successfully" });
    }],
    ["GET", "/api/v1/quote-pdf-layout", ({ query }) => {
      const size = query.get("size") ?? "A4";
      const template = layoutOf(size);
      return ok({ page_size: size, template, templates: Object.values(layouts).sort((a, b) => a.page_size.localeCompare(b.page_size)), sizes: ["A4", "Letter", "Legal", "A3", "A5", "Tabloid"] });
    }],
    ["PUT", "/api/v1/quote-pdf-layout", ({ body }) => saveLayout((body ?? {}) as Record<string, never>)],
    ["POST", "/api/v1/quote-pdf-layout", ({ body }) => saveLayout((body ?? {}) as Record<string, never>)],
    ["POST", "/api/v1/quote-pdf-layout/reset", ({ query, body }) => {
      const size = (body as { page_size?: string } | null)?.page_size ?? query.get("size") ?? "A4";
      const template = layoutOf(size);
      const value = defaultTemplateJson(size);
      template.template_html = "";
      template.template_css = "";
      template.design_json = "";
      template.template_json = value;
      template.template_json_text = JSON.stringify(value);
      template.updated_at = NOW;
      return ok({ message: "PDF layout reset to defaults", template });
    }],
    ["GET", "/api/v1/quote-pdf-layout/export-json/:page_size", () => ok({})],
    ["POST", "/api/v1/quote-pdf-layout/import-json", ({ query }) => {
      const size = query.get("size") ?? "A4";
      return ok({ message: "Template imported successfully", template: layoutOf(size) });
    }],
    ["GET", "/api/v1/client-portal/quotes", () => ok({ quotes: quotes.filter((q) => q.visible_to_client).map(portalQuote) })],
    ["GET", "/api/v1/client-portal/quotes/:id", ({ params }) => {
      const quote = find(params.id);
      if (!quote || !quote.visible_to_client) return missing();
      return ok({ quote: portalQuote(quote), attachments: (attachments[quote.id] ?? []).filter((a) => a.is_visible_to_client) });
    }],
    ["POST", "/api/v1/client-portal/quotes/:id/accept", ({ params }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const updated = totals({ ...quote, status: "accepted", accepted_at: NOW, accepted_by: null });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote accepted successfully. We will contact you shortly.", quote: portalQuote(updated) });
    }],
    ["POST", "/api/v1/client-portal/quotes/:id/sign", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const input = (body ?? {}) as { signature_data?: string; signed_by_name?: string; signed_by_email?: string };
      if (!input.signature_data?.startsWith("data:image/png;base64,")) {
        return problem(400, "A signature is required to accept this quote.", { code: "validation_error", fields: { signature_data: "A signature is required to accept this quote." } });
      }
      const updated = totals({
        ...quote,
        status: "accepted",
        accepted_at: NOW,
        accepted_by: null,
        signature_data: input.signature_data,
        signed_at: NOW,
        signed_by_name: input.signed_by_name || quote.client_name,
        signed_by_email: input.signed_by_email || quote.client_email,
        signed_ip: "127.0.0.1",
        is_signed: true,
      });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote signed and accepted.", quote: portalQuote(updated) });
    }],
    ["POST", "/api/v1/client-portal/quotes/:id/reject", ({ params, body }) => {
      const quote = find(params.id);
      if (!quote) return missing();
      const reason = ((body as { reason?: string } | null)?.reason ?? "").trim();
      const updated = totals({ ...quote, status: "rejected", rejected_at: NOW, rejection_reason: reason || null });
      quotes = quotes.map((q) => (q.id === quote.id ? updated : q));
      return ok({ message: "Quote rejected. We appreciate your feedback.", quote: portalQuote(updated) });
    }],
    // Fallbacks for standalone tests; the clients, stock and notes areas have their own in the program.
    ["GET", "/api/v1/clients/options", () =>
      ok({ clients: [{ id: 1, name: "Example Client", default_rate: 100 }, { id: 2, name: "Second Client with a rather long company name", default_rate: 120 }, { id: 3, name: "Third Client", default_rate: null }] }),
    ],
    ["GET", "/api/v1/inventory/choices", () => ok({ items: [{ id: 1, sku: "SKU-9", name: "Network cable", default_price: 50, unit: "pcs", description: "Network cable" }], warehouses: [{ id: 1, code: "MAIN", name: "Main" }] })],
    ["GET", "/api/v1/comments", () => ok({ success: true, comments: [] })],
    ["POST", "/api/v1/comments", () => ok({ success: true, comment: {} }, 201)],
    ["DELETE", "/api/v1/comments/:id", () => ok({ success: true })],
  ];
}
