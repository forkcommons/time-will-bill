// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";

interface DesignData {
  page: Record<string, unknown>;
  elements: Record<string, unknown>[];
  styles?: Record<string, unknown>;
}

const PAGES: Record<string, [number, number]> = {
  A4: [210, 297],
  A5: [148, 210],
  A3: [297, 420],
  Letter: [216, 279],
  Legal: [216, 356],
  Tabloid: [279, 432],
};

function points(size: string): { width: number; height: number } {
  const pair = PAGES[size] ?? PAGES.A4!;
  return { width: (pair[0] / 25.4) * 72, height: (pair[1] / 25.4) * 72 };
}

function defaultDesign(size: string): DesignData {
  const { width, height } = points(size);
  const margin = (20 / 25.4) * 72;
  const usable = width - margin * 2;
  const headerY = margin;
  const clientY = headerY + 145;
  const tableY = clientY + 110;
  const totalsY = tableY + 120;
  const footerY = totalsY + 60;
  const detailsX = width - margin - 200;
  const totalsX = width - margin - 200;
  const style = (font: string, size: number, color = "#000000", align = "left") => ({ font, size, color, align });
  const text = (x: number, y: number, body: string, w: number, font: string, fontSize: number, color = "#000000", align = "left") => ({
    type: "text", x, y, text: body, width: w, style: style(font, fontSize, color, align),
  });
  const elements = [
    text(margin, headerY + 10, "INVOICE", 300, "Helvetica-Bold", 28),
    text(margin, headerY + 50, "{{ settings.company_name if settings.company_name else 'Your Company Name' }}", 300, "Helvetica-Bold", 12),
    text(margin, headerY + 70, "{{ settings.company_address if settings.company_address else '' }}", 300, "Helvetica", 10),
    text(detailsX, headerY + 30, "Invoice #:", 80, "Helvetica-Bold", 9, "#000000", "right"),
    text(detailsX + 90, headerY + 30, "{{ invoice.display_number }}", 110, "Helvetica", 9),
    text(detailsX, headerY + 50, "Date:", 80, "Helvetica-Bold", 9, "#000000", "right"),
    text(detailsX + 90, headerY + 50, "{{ format_date(invoice.issue_date) if invoice.issue_date else 'N/A' }}", 110, "Helvetica", 9),
    text(detailsX, headerY + 70, "Due Date:", 80, "Helvetica-Bold", 9, "#000000", "right"),
    text(detailsX + 90, headerY + 70, "{{ format_date(invoice.due_date) if invoice.due_date else 'N/A' }}", 110, "Helvetica", 9),
    text(margin, clientY, "Bill To:", 300, "Helvetica-Bold", 10),
    text(margin, clientY + 20, "{{ invoice.client_name if invoice.client_name else 'Client Name' }}", 300, "Helvetica", 10),
    text(margin, clientY + 40, "{{ invoice.client_address if invoice.client_address else '' }}", 300, "Helvetica", 10),
    {
      type: "table", x: margin, y: tableY, width: usable,
      columns: [
        { header: "Description", width: 250, field: "description", align: "left" },
        { header: "Qty", width: 70, field: "quantity", align: "center" },
        { header: "Unit Price", width: 110, field: "unit_price", align: "right" },
        { header: "Total", width: 110, field: "total_amount", align: "right" },
      ],
      data: "{{ invoice.all_line_items }}",
      row_template: {
        description: "{{ item.description }}",
        quantity: "{{ item.quantity }}",
        unit_price: "{{ format_money(item.unit_price) }}",
        total_amount: "{{ format_money(item.total_amount) }}",
      },
      style: { headerBackground: "#f8f9fa", headerTextColor: "#000000", rowBackground: "#ffffff", rowTextColor: "#000000" },
    },
    text(totalsX, totalsY, "Subtotal:", 100, "Helvetica", 10, "#000000", "right"),
    text(totalsX + 110, totalsY, "{{ format_money(invoice.subtotal) if invoice.subtotal else '0.00' }}", 90, "Helvetica", 10, "#000000", "right"),
    text(totalsX, totalsY + 20, "Tax:", 100, "Helvetica", 10, "#000000", "right"),
    text(totalsX + 110, totalsY + 20, "{{ format_money(invoice.tax_amount) if invoice.tax_amount else '0.00' }}", 90, "Helvetica", 10, "#000000", "right"),
    text(totalsX, totalsY + 45, "Total:", 100, "Helvetica-Bold", 11, "#000000", "right"),
    text(totalsX + 110, totalsY + 45, "{{ format_money(invoice.total_amount) if invoice.total_amount else '0.00' }}", 90, "Helvetica-Bold", 11, "#000000", "right"),
    text(margin, footerY, "{{ invoice.notes if invoice.notes else 'Thank you for your business!' }}", usable, "Helvetica", 9, "#666666"),
  ];
  void height;
  return {
    page: { size, width: PAGES[size]?.[0] ?? 210, height: PAGES[size]?.[1] ?? 297, margin: { top: 20, right: 20, bottom: 20, left: 20 } },
    elements,
    styles: {
      default: { font: "Helvetica", size: 10, color: "#000000" },
      heading: { font: "Helvetica-Bold", size: 18, color: "#000000" },
      normal: { font: "Helvetica", size: 10, color: "#000000" },
    },
  };
}

interface MockTemplate {
  id: number;
  page_size: string;
  template_html: string;
  template_css: string;
  design_json: string;
  template_json: string;
  date_format: string;
  is_default: boolean;
  created_at: string;
  updated_at: string;
}

interface MockLookTemplate {
  id: number;
  name: string;
  description: string | null;
  html: string;
  look: { preset?: string; accent?: string; font?: string };
  source: string;
  version_number: number;
  reference: string;
  used_by: string[];
  created_at: string;
  updated_at: string;
}

export function mock(): MockRoute[] {
  const now = "2026-12-26T10:00:00Z";
  const settings: Record<string, unknown> = {
    invoice_look_preset: "modern",
    invoice_look_accent: "",
    invoice_look_font: "",
    invoice_pdf_template: "visual",
    invoice_notes: "Thank you for your business!",
    invoice_terms: "Payment is due within 30 days of invoice date.",
    pdf_credit_line: false,
    bill_design_code_editor: false,
  };
  let logo: { has_logo: boolean; logo_url: string | null } = { has_logo: false, logo_url: null };
  const templates: MockTemplate[] = [];
  const makeTemplate = (size: string): MockTemplate => {
    const existing = templates.find((t) => t.page_size === size);
    if (existing) return existing;
    const created: MockTemplate = {
      id: templates.length + 1,
      page_size: size,
      template_html: "",
      template_css: "",
      design_json: "",
      template_json: JSON.stringify(defaultDesign(size)),
      date_format: "%d.%m.%Y",
      is_default: true,
      created_at: now,
      updated_at: now,
    };
    templates.push(created);
    return created;
  };
  let looks: MockLookTemplate[] = [
    {
      id: 1,
      name: "Classic warm",
      description: "A warm look for the bills of the studio.",
      html: "",
      look: { preset: "warm", accent: "#A84A24", font: "serif" },
      source: "created",
      version_number: 2,
      reference: "html:1",
      used_by: ["Default"],
      created_at: "2026-12-01T09:00:00Z",
      updated_at: "2026-12-20T09:00:00Z",
    },
    {
      id: 2,
      name: "Minimal",
      description: null,
      html: "",
      look: { preset: "minimal" },
      source: "duplicated",
      version_number: 1,
      reference: "html:2",
      used_by: ["Acme Ltd"],
      created_at: "2026-12-10T09:00:00Z",
      updated_at: "2026-12-10T09:00:00Z",
    },
  ];
  let nextLook = 3;
  const listLooks = () => ({ items: looks, templates: looks, total: looks.length });
  const findLook = (id: string | undefined) => looks.find((t) => t.id === Number(id));
  return [
    ["GET", "/api/v1/settings/bill_design", () => ok(settings)],
    ["PUT", "/api/v1/settings/bill_design", ({ body }) => {
      Object.assign(settings, body as Record<string, unknown>);
      return ok(settings);
    }],
    ["GET", "/api/v1/settings/logo", () => ok(logo)],
    ["POST", "/api/v1/settings/logo", () => {
      logo = { has_logo: true, logo_url: "/uploads/logos/logo.png" };
      return ok(logo);
    }],
    ["DELETE", "/api/v1/settings/logo", () => {
      logo = { has_logo: false, logo_url: null };
      return ok(logo);
    }],
    ["POST", "/api/v1/bill-design/preview", () => ok({ ok: true })],
    ["GET", "/api/v1/invoice-pdf-templates", () => ok({ templates: ["A4", "Letter"].map(makeTemplate) })],
    ["GET", "/api/v1/invoice-pdf-templates/:page_size", ({ params }) => {
      const size = params.page_size ?? "A4";
      if (!(size in PAGES)) return problem(400, "Choose one of the page sizes: A4, Letter, Legal, A3, A5 or Tabloid.", { fields: { page_size: "Choose a page size." } });
      return ok({ template: makeTemplate(size) });
    }],
    ["PUT", "/api/v1/invoice-pdf-templates/:page_size", ({ params, body }) => {
      const template = makeTemplate(params.page_size ?? "A4");
      const input = (body ?? {}) as { template_json?: unknown; date_format?: string };
      if (typeof input.template_json === "string") template.template_json = input.template_json;
      else if (input.template_json) template.template_json = JSON.stringify(input.template_json);
      else if (!template.template_json) template.template_json = JSON.stringify(defaultDesign(template.page_size));
      if (input.date_format) template.date_format = input.date_format;
      template.updated_at = new Date().toISOString().slice(0, 19) + "Z";
      return ok({ template });
    }],
    ["POST", "/api/v1/invoice-pdf-templates/:page_size/reset", ({ params }) => {
      const template = makeTemplate(params.page_size ?? "A4");
      template.template_json = JSON.stringify(defaultDesign(template.page_size));
      template.date_format = "%d.%m.%Y";
      return ok({ template });
    }],
    ["GET", "/api/v1/invoice-pdf-templates/:page_size/default", ({ params }) => ok(defaultDesign(params.page_size ?? "A4"))],
    ["GET", "/api/v1/invoice-pdf-templates/:page_size/export", ({ params }) => ok(makeTemplate(params.page_size ?? "A4").template_json ? JSON.parse(makeTemplate(params.page_size ?? "A4").template_json) : {})],
    ["POST", "/api/v1/invoice-pdf-templates/:page_size/import", ({ params }) => ok({ template: makeTemplate(params.page_size ?? "A4") })],
    ["POST", "/api/v1/invoice-pdf-templates/:page_size/preview", () => ok({ ok: true })],
    ["GET", "/api/v1/invoice-look-templates", () => ok(listLooks())],
    ["POST", "/api/v1/invoice-look-templates", ({ body }) => {
      const input = (body ?? {}) as { name?: string; description?: string | null; html?: string | null; look?: { preset?: string; accent?: string; font?: string } };
      const name = (input.name ?? "").trim();
      if (!name) return problem(400, "Give the template a name.", { fields: { name: "Give the template a name." } });
      if (looks.some((t) => t.name.toLowerCase() === name.toLowerCase())) {
        return problem(400, "A template with this name already exists", { fields: { name: "A template with this name already exists" } });
      }
      const created: MockLookTemplate = {
        id: nextLook++,
        name,
        description: input.description?.trim() || null,
        html: input.html ?? "",
        look: input.look ?? {},
        source: "created",
        version_number: 1,
        reference: `html:${nextLook - 1}`,
        used_by: [],
        created_at: now,
        updated_at: now,
      };
      looks = [...looks, created];
      return ok({ template: created }, 201);
    }],
    ["POST", "/api/v1/invoice-look-templates/upload", () => ok({ template: looks[0] }, 201)],
    ["GET", "/api/v1/invoice-look-templates/:id", ({ params }) => {
      const found = findLook(params.id);
      return found ? ok({ template: found }) : problem(404, "Template not found");
    }],
    ["PUT", "/api/v1/invoice-look-templates/:id", ({ params, body }) => {
      const found = findLook(params.id);
      if (!found) return problem(404, "Template not found");
      const input = (body ?? {}) as { name?: string | null; description?: string | null; html?: string | null; look?: { preset?: string; accent?: string; font?: string } | null };
      if (input.name != null) {
        const name = input.name.trim();
        if (!name) return problem(400, "Give the template a name.", { fields: { name: "Give the template a name." } });
        found.name = name;
      }
      if (input.description !== undefined) found.description = input.description?.trim() || null;
      if (input.html !== undefined) found.html = input.html ?? "";
      if (input.look) found.look = input.look;
      found.version_number += 1;
      found.updated_at = now;
      return ok({ template: found });
    }],
    ["DELETE", "/api/v1/invoice-look-templates/:id", ({ params }) => {
      if (!findLook(params.id)) return problem(404, "Template not found");
      looks = looks.filter((t) => t.id !== Number(params.id));
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/invoice-look-templates/:id/duplicate", ({ params }) => {
      const found = findLook(params.id);
      if (!found) return problem(404, "Template not found");
      const copy: MockLookTemplate = {
        ...found,
        id: nextLook++,
        name: `${found.name} copy`,
        source: "duplicated",
        version_number: 1,
        reference: `html:${nextLook - 1}`,
        used_by: [],
      };
      looks = [...looks, copy];
      return ok({ template: copy }, 201);
    }],
    ["GET", "/api/v1/invoice-look-templates/:id/download", ({ params }) => {
      const found = findLook(params.id);
      return found ? ok(found.look) : problem(404, "Template not found");
    }],
    ["GET", "/api/v1/invoice-look-templates/html-help", () => ok({
      variables: [
        { code: "invoice.display_number", hint: "Invoice number as the client sees it" },
        { code: "money(x)", hint: "16666.66 -> 16 666.66" },
      ],
      fonts: ["LiberationSans-Regular.ttf", "Montserrat-Regular.ttf"],
      builtin: [{ name: "simple", description: "Logo, seller and client, line table with hours and rate, totals with VAT, bank details", html: "<p>Built-in</p>" }],
    })],
    ["POST", "/api/v1/invoice-look-templates/preview-html", () => ok({ html: "<p>Preview</p>" })],
    ["POST", "/api/v1/invoice-look-templates/preview-pdf", () => ok({ ok: true })],
    ["POST", "/api/v1/invoice-look-templates/builtin/:name/duplicate", ({ params }) => {
      const base = params.name ?? "simple";
      const copy: MockLookTemplate = {
        id: nextLook++,
        name: `${base} copy`,
        description: "Logo, seller and client, line table with hours and rate, totals with VAT, bank details",
        html: "<html><body>Built-in {{ invoice.display_number }}</body></html>",
        look: {},
        source: "duplicated",
        version_number: 1,
        reference: `html:${nextLook - 1}`,
        used_by: [],
        created_at: now,
        updated_at: now,
      };
      looks = [...looks, copy];
      return ok({ template: copy }, 201);
    }],
    ["GET", "/api/v1/invoice-look-templates/builtin/:name", ({ params }) => ok({ name: params.name ?? "simple", description: "Built-in", html: "<p>Built-in</p>" })],
    ["GET", "/api/v1/invoice-look-templates/builtin/:name/download", () => ok({ ok: true })],
  ];
}
