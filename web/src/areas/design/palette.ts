// The elements and fields of the old visual designer, in the shape the PDF crate reads.
import type { DesignElement } from "./parts.tsx";

export interface PaletteItem {
  id: string;
  label: string;
  group: string;
  create: (x: number, y: number) => DesignElement;
}

const textStyle = (font: string, size: number, color = "#000000", align = "left") => ({
  font,
  size,
  color,
  align,
  verticalAlign: "top",
});

function text(
  x: number,
  y: number,
  body: string,
  size: number,
  font = "Helvetica",
  width = 400,
  extra: Record<string, unknown> = {},
): DesignElement {
  return {
    type: "text",
    x,
    y,
    text: body,
    width,
    height: 0,
    style: textStyle(font, size),
    ...extra,
  };
}

function image(source: string, decorative: boolean): (x: number, y: number) => DesignElement {
  return (x, y) => ({
    type: "image",
    x,
    y,
    width: decorative ? 100 : 100,
    height: decorative ? 100 : 50,
    source,
    decorative,
  });
}

const itemsTable = (x: number, y: number): DesignElement => ({
  type: "table",
  x,
  y,
  width: 500,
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
  style: {
    headerBackground: "#f8f9fa",
    headerTextColor: "#000000",
    rowBackground: "#ffffff",
    rowTextColor: "#000000",
    borderColor: "#e2e8f0",
    borderWidth: 0.5,
    headerFont: "Helvetica-Bold",
    rowFont: "Helvetica",
    headerFontSize: 12,
    rowFontSize: 10,
  },
});

const expensesTable = (x: number, y: number): DesignElement => ({
  type: "table",
  x,
  y,
  width: 515,
  columns: [
    { header: "Expense", width: 200, field: "title", align: "left" },
    { header: "Date", width: 100, field: "expense_date", align: "center" },
    { header: "Category", width: 105, field: "category", align: "left" },
    { header: "Amount", width: 110, field: "total_amount", align: "right" },
  ],
  data: "{{ invoice.expenses }}",
  row_template: {
    title: "{{ expense.title }}",
    expense_date: "{{ expense.expense_date }}",
    category: "{{ expense.category }}",
    total_amount: "{{ format_money(expense.total_amount) }}",
  },
  style: {
    headerBackground: "#fff3cd",
    headerTextColor: "#856404",
    rowBackground: "#ffffff",
    rowTextColor: "#000000",
    borderColor: "#e2e8f0",
    borderWidth: 0.5,
    headerFont: "Helvetica-Bold",
    rowFont: "Helvetica",
    headerFontSize: 12,
    rowFontSize: 10,
  },
});

export const PALETTE: PaletteItem[] = [
  { id: "custom-text", label: "Custom Text", group: "Basic elements", create: (x, y) => text(x, y, "Custom Text", 14) },
  { id: "text", label: "Text", group: "Basic elements", create: (x, y) => text(x, y, "Sample Text", 14) },
  { id: "heading", label: "Heading", group: "Basic elements", create: (x, y) => text(x, y, "INVOICE", 28, "Helvetica-Bold") },
  {
    id: "line",
    label: "Line",
    group: "Basic elements",
    create: (x, y) => ({ type: "line", x, y, width: 200, style: { stroke: "#000000", strokeWidth: 2 } }),
  },
  {
    id: "rectangle",
    label: "Rectangle",
    group: "Basic elements",
    create: (x, y) => ({
      type: "rectangle",
      x,
      y,
      width: 150,
      height: 100,
      style: { fill: null, stroke: "#000000", strokeWidth: 2 },
    }),
  },
  {
    id: "circle",
    label: "Circle",
    group: "Basic elements",
    create: (x, y) => ({
      type: "circle",
      x,
      y,
      width: 100,
      height: 100,
      style: { fill: null, stroke: "#000000", strokeWidth: 2 },
    }),
  },

  { id: "logo", label: "Company Logo", group: "Company info", create: image("logo", false) },
  { id: "company-name", label: "Company Name", group: "Company info", create: (x, y) => text(x, y, "{{ settings.company_name }}", 20, "Helvetica-Bold") },
  {
    id: "company-info",
    label: "Company Details",
    group: "Company info",
    create: (x, y) =>
      text(x, y, "{{ settings.company_address }}\n{{ settings.company_email }}\n{{ settings.company_phone }}", 12),
  },
  { id: "company-address", label: "Address", group: "Company info", create: (x, y) => text(x, y, "{{ settings.company_address }}", 12) },
  { id: "company-email", label: "Email", group: "Company info", create: (x, y) => text(x, y, "Email: {{ settings.company_email }}", 12) },
  { id: "company-phone", label: "Phone", group: "Company info", create: (x, y) => text(x, y, "Phone: {{ settings.company_phone }}", 12) },
  { id: "company-website", label: "Website", group: "Company info", create: (x, y) => text(x, y, "{{ settings.company_website }}", 12) },
  { id: "company-tax-id", label: "Tax ID", group: "Company info", create: (x, y) => text(x, y, "Tax ID: {{ settings.company_tax_id }}", 12) },

  { id: "invoice-number", label: "Invoice Number", group: "Invoice data", create: (x, y) => text(x, y, "Invoice #: {{ invoice.display_number }}", 14, "Helvetica-Bold") },
  { id: "invoice-date", label: "Invoice Date", group: "Invoice data", create: (x, y) => text(x, y, "Date: {{ format_date(invoice.issue_date) }}", 12) },
  { id: "due-date", label: "Due Date", group: "Invoice data", create: (x, y) => text(x, y, "Due Date: {{ format_date(invoice.due_date) }}", 12) },
  { id: "invoice-status", label: "Status", group: "Invoice data", create: (x, y) => text(x, y, "Status: {{ invoice.status|upper }}", 12) },
  {
    id: "client-info",
    label: "Client Info",
    group: "Invoice data",
    create: (x, y) => text(x, y, "Bill To:\n{{ invoice.client_name }}\n{{ invoice.client_address }}", 12),
  },
  { id: "client-name", label: "Client Name", group: "Invoice data", create: (x, y) => text(x, y, "{{ invoice.client_name }}", 14, "Helvetica-Bold") },
  { id: "client-address", label: "Client Address", group: "Invoice data", create: (x, y) => text(x, y, "{{ invoice.client_address }}", 12) },
  { id: "items-table", label: "Items Table", group: "Invoice data", create: itemsTable },
  { id: "expenses-table", label: "Expenses Table", group: "Invoice data", create: expensesTable },
  { id: "subtotal", label: "Subtotal", group: "Invoice data", create: (x, y) => text(x, y, "Subtotal: {{ format_money(invoice.subtotal) }}", 14) },
  { id: "tax", label: "Tax", group: "Invoice data", create: (x, y) => text(x, y, "Tax ({{ format_tax_rate(invoice.tax_rate) }}%): {{ format_money(invoice.tax_amount) }}", 14) },
  { id: "totals", label: "Total Amount", group: "Invoice data", create: (x, y) => text(x, y, "Total: {{ format_money(invoice.total_amount) }}", 16, "Helvetica-Bold") },
  { id: "notes", label: "Notes", group: "Invoice data", create: (x, y) => text(x, y, "Notes: {{ invoice.notes }}", 11) },
  { id: "terms", label: "Terms", group: "Invoice data", create: (x, y) => text(x, y, "Terms: {{ invoice.terms }}", 10) },

  {
    id: "payment-date",
    label: "Payment Date",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Payment Date: {{ format_date(invoice.payment_date) if invoice.payment_date else \"Pending\" }}", 12),
  },
  {
    id: "payment-method",
    label: "Payment Method",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Payment Method: {{ invoice.payment_method or \"N/A\" }}", 12),
  },
  {
    id: "payment-status",
    label: "Payment Status",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Payment Status: {{ invoice.payment_status|upper }}", 12),
  },
  {
    id: "amount-paid",
    label: "Amount Paid",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Amount Paid: {{ format_money(invoice.amount_paid) if invoice.amount_paid else \"0.00\" }}", 12),
  },
  {
    id: "outstanding-amount",
    label: "Outstanding",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Outstanding: {{ format_money(invoice.outstanding_amount) }}", 12),
  },
  { id: "project-name", label: "Project Name", group: "Payment and project", create: (x, y) => text(x, y, "Project: {{ invoice.project.name }}", 12) },
  {
    id: "client-email",
    label: "Client Email",
    group: "Payment and project",
    create: (x, y) => text(x, y, "Email: {{ invoice.client_email or invoice.client.email }}", 12),
  },
  { id: "client-phone", label: "Client Phone", group: "Payment and project", create: (x, y) => text(x, y, "Phone: {{ invoice.client.phone or \"\" }}", 12) },

  {
    id: "qr-code",
    label: "QR Code",
    group: "Advanced",
    create: (x, y) => ({ type: "qr_code", x, y, width: 80, height: 80, value: "{{ invoice.display_number }}", epc: true }),
  },
  {
    id: "barcode",
    label: "Barcode",
    group: "Advanced",
    create: (x, y) => ({ type: "barcode", x, y, width: 200, height: 50, value: "{{ invoice.display_number }}" }),
  },
  { id: "page-number", label: "Page Number", group: "Advanced", create: (x, y) => text(x, y, "Page 1", 10) },
  { id: "date-now", label: "Current Date", group: "Advanced", create: (x, y) => text(x, y, "{{ format_date(now) }}", 10) },
  {
    id: "watermark",
    label: "Watermark",
    group: "Advanced",
    create: (x, y) => text(x, y, "CONFIDENTIAL", 48, "Helvetica-Bold", 400, { opacity: 0.1 }),
  },
  { id: "bank-info", label: "Bank Info", group: "Advanced", create: (x, y) => text(x, y, "Bank Account:\n{{ settings.company_bank_info }}", 11) },
  { id: "currency", label: "Currency", group: "Advanced", create: (x, y) => text(x, y, "Currency: {{ invoice.currency_code }}", 12) },
  { id: "decorative-image", label: "Decorative Image", group: "Advanced", create: image("", true) },
];

export const PALETTE_GROUPS: string[] = [
  "Basic elements",
  "Company info",
  "Invoice data",
  "Payment and project",
  "Advanced",
];

export const DESIGN_VARIABLES: string[] = [
  "invoice.display_number",
  "invoice.invoice_number",
  "invoice.status",
  "format_date(invoice.issue_date)",
  "format_date(invoice.due_date)",
  "format_money(invoice.subtotal)",
  "invoice.tax_rate",
  "format_money(invoice.tax_amount)",
  "format_money(invoice.total_amount)",
  "invoice.currency_code",
  "invoice.notes",
  "invoice.terms",
  "invoice.client_name",
  "invoice.client_email",
  "invoice.client_address",
  "invoice.buyer_snapshot.registration_number",
  "invoice.buyer_snapshot.vat_number",
  "invoice.client.contact_person",
  "invoice.client.phone",
  "invoice.payment_status",
  "format_date(invoice.payment_date)",
  "invoice.payment_method",
  "invoice.payment_reference",
  "format_money(invoice.amount_paid)",
  "format_money(invoice.outstanding_amount)",
  "invoice.payment_notes",
  "invoice.project.name",
  "invoice.project.code",
  "invoice.project.description",
  "invoice.project.billing_ref",
  "settings.company_name",
  "settings.company_address",
  "settings.company_email",
  "settings.company_phone",
  "settings.company_website",
  "settings.company_tax_id",
  "settings.company_bank_info",
  "settings.invoice_terms",
  "settings.invoice_notes",
  "item.description",
  "item.quantity",
  "format_money(item.unit_price)",
  "format_money(item.total_amount)",
];

/** Adds a fresh element of the palette item, near the middle of the page. */
export function createFromPalette(item: PaletteItem, pageWidth: number, pageHeight: number, count: number): DesignElement {
  const x = Math.round(Math.min(Math.max(pageWidth / 2 - 100, 20), Math.max(pageWidth - 160, 20)));
  const y = Math.round(Math.min(Math.max(pageHeight / 2 - 60 + (count % 8) * 12, 20), Math.max(pageHeight - 80, 20)));
  return item.create(x, y);
}
