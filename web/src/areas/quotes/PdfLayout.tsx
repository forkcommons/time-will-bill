import { useCallback, useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useSees,
  api, Button, Card, Dialog, ErrorBox, Facts, Form, Loading, PageHead, Row, Stack, t, toFormData, useToast,
  type Values,
} from "../../kit";
import { layoutApi, pageSizes } from "./parts.tsx";
import type { QuotePdfTemplate } from "./types/index.ts";

interface DesignElement {
  id: string;
  type: string;
  x: number;
  y: number;
  width: number;
  height: number;
  text?: string;
  source?: string;
  rotation?: number;
  style?: Record<string, unknown>;
  [key: string]: unknown;
}

interface PageInfo {
  size: string;
  margin?: Record<string, number>;
}

interface LayoutAnswer {
  page_size: string;
  template: QuotePdfTemplate;
  templates: QuotePdfTemplate[];
  sizes: string[];
}

const MM_PX = 96 / 25.4;
const PT_PX = 96 / 72;
const PAGE_MM: Record<string, [number, number]> = {
  A4: [210, 297],
  Letter: [216, 279],
  Legal: [216, 356],
  A3: [297, 420],
  A5: [148, 210],
  Tabloid: [279, 432],
};

const clean = (element: DesignElement): Record<string, unknown> => {
  const { id: _id, ...rest } = element;
  return rest;
};

const palette = (): { key: string; label: string; make: (x: number, y: number) => Omit<DesignElement, "id"> }[] => {
  const textElement = (text: string, size = 10, bold = false): Omit<DesignElement, "id"> => ({
    type: "text",
    x: 56.7,
    y: 56.7,
    width: 300,
    height: 0,
    text,
    style: { font: bold ? "Helvetica-Bold" : "Helvetica", size, color: "#000000", align: "left" },
  });
  const imageElement = (source: string): Omit<DesignElement, "id"> => ({
    type: "image",
    x: 56.7,
    y: 56.7,
    width: 120,
    height: 60,
    source,
    decorative: false,
  });
  return [
    { key: "heading", label: t("Heading"), make: (x, y) => ({ ...textElement("QUOTE", 28, true), x, y }) },
    { key: "text", label: t("Text"), make: (x, y) => ({ ...textElement(t("Text")), x, y }) },
    { key: "custom-text", label: t("Custom Text"), make: (x, y) => ({ ...textElement(t("Custom Text")), x, y }) },
    { key: "company-name", label: t("Company Name"), make: (x, y) => ({ ...textElement("{{ settings.company_name }}", 12, true), x, y }) },
    { key: "company-address", label: t("Company Address"), make: (x, y) => ({ ...textElement("{{ settings.company_address }}"), x, y }) },
    { key: "company-email", label: t("Company Email"), make: (x, y) => ({ ...textElement("{{ settings.company_email }}"), x, y }) },
    { key: "company-phone", label: t("Company Phone"), make: (x, y) => ({ ...textElement("{{ settings.company_phone }}"), x, y }) },
    { key: "company-website", label: t("Company Website"), make: (x, y) => ({ ...textElement("{{ settings.company_website }}"), x, y }) },
    { key: "company-tax-id", label: t("Company Tax ID"), make: (x, y) => ({ ...textElement("{{ settings.company_tax_id }}"), x, y }) },
    { key: "company-info", label: t("Company Info"), make: (x, y) => ({ ...textElement("{{ settings.company_address }}\n{{ settings.company_email }}"), x, y }) },
    { key: "client-name", label: t("Client Name"), make: (x, y) => ({ ...textElement("{{ quote.client_name }}"), x, y }) },
    { key: "client-email", label: t("Client Email"), make: (x, y) => ({ ...textElement("{{ quote.client_email }}"), x, y }) },
    { key: "client-address", label: t("Client Address"), make: (x, y) => ({ ...textElement("{{ quote.client_address }}"), x, y }) },
    { key: "client-phone", label: t("Client Phone"), make: (x, y) => ({ ...textElement("{{ quote.client_phone }}"), x, y }) },
    { key: "client-info", label: t("Client Info"), make: (x, y) => ({ ...textElement("{{ quote.client_name }}\n{{ quote.client_address }}"), x, y }) },
    { key: "project-name", label: t("Project Name"), make: (x, y) => ({ ...textElement("{{ quote.project.name }}"), x, y }) },
    { key: "invoice-number", label: t("Quote Number"), make: (x, y) => ({ ...textElement("{{ quote.display_number }}"), x, y }) },
    { key: "invoice-date", label: t("Quote Date"), make: (x, y) => ({ ...textElement("{{ format_date(quote.issue_date) }}"), x, y }) },
    { key: "date-now", label: t("Date Now"), make: (x, y) => ({ ...textElement("{{ format_date(quote.issue_date) }}"), x, y }) },
    { key: "due-date", label: t("Valid Until"), make: (x, y) => ({ ...textElement("{{ format_date(quote.due_date) }}"), x, y }) },
    { key: "invoice-status", label: t("Quote Status"), make: (x, y) => ({ ...textElement("{{ quote.status }}"), x, y }) },
    { key: "currency", label: t("Currency"), make: (x, y) => ({ ...textElement("{{ quote.currency_code }}"), x, y }) },
    { key: "subtotal", label: t("Subtotal"), make: (x, y) => ({ ...textElement("{{ format_money(quote.subtotal) }}"), x, y }) },
    { key: "tax", label: t("Tax"), make: (x, y) => ({ ...textElement("{{ format_money(quote.tax_amount) }}"), x, y }) },
    { key: "totals", label: t("Totals"), make: (x, y) => ({ ...textElement("{{ format_money(quote.total_amount) }}", 11, true), x, y }) },
    { key: "amount-paid", label: t("Amount Paid"), make: (x, y) => ({ ...textElement("{{ format_money(quote.amount_paid) }}"), x, y }) },
    { key: "outstanding-amount", label: t("Outstanding Amount"), make: (x, y) => ({ ...textElement("{{ format_money(quote.total_amount) }}"), x, y }) },
    { key: "notes", label: t("Notes"), make: (x, y) => ({ ...textElement("{{ quote.notes }}"), x, y }) },
    { key: "terms", label: t("Terms"), make: (x, y) => ({ ...textElement("{{ quote.terms }}"), x, y }) },
    { key: "bank-info", label: t("Bank Info"), make: (x, y) => ({ ...textElement("{{ settings.company_bank_info }}"), x, y }) },
    { key: "payment-date", label: t("Payment Date"), make: (x, y) => ({ ...textElement("{{ format_date(quote.issue_date) }}"), x, y }) },
    { key: "payment-method", label: t("Payment Method"), make: (x, y) => ({ ...textElement("{{ quote.payment_terms }}"), x, y }) },
    { key: "payment-status", label: t("Payment Status"), make: (x, y) => ({ ...textElement("{{ quote.status }}"), x, y }) },
    { key: "page-number", label: t("Page Number"), make: (x, y) => ({ ...textElement("1 / 1"), x, y }) },
    { key: "logo", label: t("Logo"), make: (x, y) => ({ ...imageElement("logo"), x, y }) },
    { key: "decorative-image", label: t("Decorative Image"), make: (x, y) => ({ ...imageElement(""), x, y }) },
    { key: "rectangle", label: t("Rectangle"), make: (x, y) => ({ type: "rectangle", x, y, width: 100, height: 60, style: { fill: "#ffffff", stroke: "#000000", strokeWidth: 1 } }) },
    { key: "circle", label: t("Circle"), make: (x, y) => ({ type: "circle", x, y, width: 60, height: 60, style: { fill: "#ffffff", stroke: "#000000", strokeWidth: 1 } }) },
    { key: "line", label: t("Line"), make: (x, y) => ({ type: "line", x, y, width: 150, height: 0, style: { stroke: "#000000", strokeWidth: 1 } }) },
    {
      key: "quote-items-table",
      label: t("Quote Items Table"),
      make: (x, y) => ({
        type: "table",
        x,
        y,
        width: 480,
        height: 0,
        columns: [
          { header: "Description", width: 250, field: "description", align: "left" },
          { header: "Qty", width: 70, field: "quantity", align: "center" },
          { header: "Unit Price", width: 110, field: "unit_price", align: "right" },
          { header: "Total", width: 110, field: "total_amount", align: "right" },
        ],
        data: "{{ quote.all_line_items }}",
        row_template: {
          description: "{{ item.description }}",
          quantity: "{{ item.quantity }}",
          unit_price: "{{ format_money(item.unit_price) }}",
          total_amount: "{{ format_money(item.total_amount) }}",
        },
        style: { headerBackground: "#f8f9fa", headerTextColor: "#000000", rowBackground: "#ffffff", rowTextColor: "#000000" },
      }),
    },
    { key: "qr-code", label: t("QR Code"), make: (x, y) => ({ type: "qr_code", x, y, width: 80, height: 80, value: "{{ quote.display_number }}" }) },
    { key: "barcode", label: t("Barcode"), make: (x, y) => ({ type: "barcode", x, y, width: 200, height: 50, value: "{{ quote.display_number }}" }) },
    { key: "watermark", label: t("Watermark"), make: (x, y) => ({ ...textElement(t("DRAFT"), 48, true), x, y, opacity: 0.15 }) },
  ];
};

function Designer({ size, template, onSaved }: { size: string; template: QuotePdfTemplate; onSaved: () => void }) {
  const sees = useSees();
  const toast = useToast();
  const initialJson = (template.template_json ?? {}) as { page?: PageInfo; elements?: Omit<DesignElement, "id">[] };
  const [page, setPage] = useState<PageInfo>(initialJson.page ?? { size, margin: { top: 20, right: 20, bottom: 20, left: 20 } });
  const [elements, setElements] = useState<DesignElement[]>(() =>
    (initialJson.elements ?? []).map((element, index) => ({
      ...element,
      type: String(element.type ?? "text"),
      x: Number(element.x ?? 0),
      y: Number(element.y ?? 0),
      width: Number(element.width ?? 100),
      height: Number(element.height ?? 0),
      id: `el-${index + 1}`,
    }) as DesignElement),
  );
  const [selected, setSelected] = useState<string[]>([]);
  const [past, setPast] = useState<DesignElement[][]>([]);
  const [future, setFuture] = useState<DesignElement[][]>([]);
  const [zoom, setZoom] = useState(1);
  const [grid, setGrid] = useState(true);
  const [fullscreen, setFullscreen] = useState(false);
  const [showCode, setShowCode] = useState(false);
  const [previewUrl, setPreviewUrl] = useState<string | null>(null);
  const [previewOpen, setPreviewOpen] = useState(false);
  const [dateFormat, setDateFormat] = useState(template.date_format || "%d.%m.%Y");
  const [importOpen, setImportOpen] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const [dragging, setDragging] = useState<{ startX: number; startY: number; origins: Record<string, { x: number; y: number }> } | null>(null);
  const nextId = useRef(elements.length + 1);
  const pageRef = useRef<HTMLDivElement | null>(null);
  const zoomRef = useRef(1);
  zoomRef.current = zoom;

  const [mmW, mmH] = PAGE_MM[page.size] ?? PAGE_MM.A4 ?? [210, 297];

  const push = useCallback((next: DesignElement[]) => {
    setPast((old) => [...old.slice(-49), elements]);
    setFuture([]);
    setElements(next);
  }, [elements]);

  const update = (next: DesignElement[]) => {
    push(next);
  };

  const undo = useCallback(() => {
    setPast((old) => {
      if (!old.length) return old;
      const previous = old[old.length - 1];
      if (!previous) return old;
      setFuture((redo) => [elements, ...redo]);
      setElements(previous);
      return old.slice(0, -1);
    });
  }, [elements]);

  const redo = useCallback(() => {
    setFuture((old) => {
      if (!old.length) return old;
      const [next, ...rest] = old;
      if (!next) return old;
      setPast((back) => [...back, elements]);
      setElements(next);
      return rest;
    });
  }, [elements]);

  const add = (key: string) => {
    const part = palette().find((p) => p.key === key);
    if (!part) return;
    const created = { ...part.make(60, 60), id: `el-${nextId.current++}` } as DesignElement;
    update([...elements, created]);
    setSelected([created.id]);
  };

  const removeSelected = () => {
    if (!selected.length) return;
    update(elements.filter((e) => !selected.includes(e.id)));
    setSelected([]);
  };

  const copySelected = () => {
    if (!selected.length) return;
    const copies = elements
      .filter((e) => selected.includes(e.id))
      .map((e) => ({ ...e, id: `el-${nextId.current++}`, x: e.x + 10, y: e.y + 10 }));
    update([...elements, ...copies]);
    setSelected(copies.map((c) => c.id));
  };

  const duplicateSelected = () => copySelected();

  const currentJson = () => ({
    ...page,
    size: page.size,
    elements: elements.map(clean),
  });

  const save = async (formatValue?: string) => {
    setError(null);
    try {
      const answer = await api.put<{ message: string }>(layoutApi, {
        page_size: size,
        template_json: currentJson(),
        template_html: template.template_html ?? "",
        template_css: template.template_css ?? "",
        design_json: template.design_json ?? "",
        date_format: formatValue ?? dateFormat,
      });
      toast(answer.message || t("PDF layout updated successfully"));
      onSaved();
    } catch (problem) {
      setError(problem);
    }
  };

  const resetLayout = async () => {
    setError(null);
    try {
      const answer = await api.post<{ template: QuotePdfTemplate }>(`${layoutApi}/reset`, { page_size: size });
      const value = (answer.template.template_json ?? {}) as { page?: PageInfo; elements?: Omit<DesignElement, "id">[] };
      setPage(value.page ?? page);
      setElements((value.elements ?? []).map((element, index) => ({ ...element, type: String(element.type ?? "text"), id: `el-${index + 1}`, x: Number(element.x ?? 0), y: Number(element.y ?? 0), width: Number(element.width ?? 100), height: Number(element.height ?? 0) }) as DesignElement));
      setDateFormat(answer.template.date_format || "%d.%m.%Y");
      setPast([]);
      setFuture([]);
      setSelected([]);
      toast(t("PDF layout reset to defaults"));
      onSaved();
    } catch (problem) {
      setError(problem);
    }
  };

  const preview = async () => {
    setError(null);
    try {
      const response = await fetch(`${layoutApi}/preview`, {
        method: "POST",
        headers: { "Content-Type": "application/json", "X-TWB": "1" },
        credentials: "same-origin",
        body: JSON.stringify({ page_size: size, template_json: currentJson(), quote_id: null }),
      });
      if (!response.ok) throw new Error(t("Could not make the preview"));
      const blob = await response.blob();
      if (previewUrl) URL.revokeObjectURL(previewUrl);
      setPreviewUrl(URL.createObjectURL(blob));
      setPreviewOpen(true);
    } catch (problem) {
      setError(problem);
    }
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const key = event.key;
    if (event.ctrlKey || event.metaKey) {
      const lower = key.toLowerCase();
      if (lower === "z" && !event.shiftKey) {
        event.preventDefault();
        undo();
      } else if (lower === "y" || (lower === "z" && event.shiftKey)) {
        event.preventDefault();
        redo();
      } else if (lower === "c") {
        event.preventDefault();
        copySelected();
      } else if (lower === "v") {
        event.preventDefault();
        copySelected();
      } else if (lower === "d") {
        event.preventDefault();
        duplicateSelected();
      }
      return;
    }
    if (key === "Delete" || key === "Backspace") {
      event.preventDefault();
      removeSelected();
    } else if (key === "Escape") {
      setSelected([]);
    } else if (key === "F11") {
      event.preventDefault();
      setFullscreen((v) => !v);
    } else if (key === "+" || key === "=") {
      setZoom((z) => Math.min(3, Math.round((z + 0.1) * 10) / 10));
    } else if (key === "-" || key === "_") {
      setZoom((z) => Math.max(0.3, Math.round((z - 0.1) * 10) / 10));
    } else if (key === "0") {
      setZoom(1);
    } else if (key.startsWith("Arrow") && selected.length) {
      event.preventDefault();
      const step = event.shiftKey ? 10 : 1;
      const dx = key === "ArrowLeft" ? -step : key === "ArrowRight" ? step : 0;
      const dy = key === "ArrowUp" ? -step : key === "ArrowDown" ? step : 0;
      update(elements.map((e) => (selected.includes(e.id) ? { ...e, x: e.x + dx, y: e.y + dy } : e)));
    }
  };

  const fitWidth = () => {
    const container = pageRef.current?.parentElement;
    if (!container) return;
    const target = (mmW * MM_PX);
    setZoom(Math.max(0.2, Math.min(3, container.clientWidth / target)));
  };
  const fitHeight = () => {
    const container = pageRef.current?.parentElement;
    if (!container) return;
    const target = (mmH * MM_PX);
    setZoom(Math.max(0.2, Math.min(3, (container.clientHeight || 600) / target)));
  };
  const fitPage = () => {
    const container = pageRef.current?.parentElement;
    if (!container) return;
    const targetW = mmW * MM_PX;
    const targetH = mmH * MM_PX;
    setZoom(Math.max(0.2, Math.min(3, Math.min(container.clientWidth / targetW, 640 / targetH))));
  };
  const actualSize = () => setZoom(1);

  useEffect(() => () => { if (previewUrl) URL.revokeObjectURL(previewUrl); }, [previewUrl]);

  const selectedElements = elements.filter((e) => selected.includes(e.id));
  const single = selectedElements.length === 1 ? selectedElements[0] : undefined;

  const propertyFields = () => [
    { name: "x", label: t("X"), type: "number" as const },
    { name: "y", label: t("Y"), type: "number" as const },
    { name: "width", label: t("Width"), type: "number" as const },
    { name: "height", label: t("Height"), type: "number" as const },
    ...(single?.type === "text"
      ? ([
          { name: "text", label: t("Text"), type: "textarea" as const },
          { name: "font", label: t("Font"), type: "text" as const },
          { name: "size", label: t("Font Size"), type: "number" as const },
          { name: "color", label: t("Color"), type: "color" as const },
          {
            name: "align",
            label: t("Alignment"),
            type: "choice" as const,
            options: [
              { value: "left", label: t("Left") },
              { value: "center", label: t("Center") },
              { value: "right", label: t("Right") },
            ],
          },
        ])
      : []),
    { name: "rotation", label: t("Rotation"), type: "number" as const },
  ];

  const propertyValues = (): Values => {
    if (!single) return { x: 0, y: 0, width: 100, height: 0, rotation: 0 };
    const style = (single.style ?? {}) as { font?: string; size?: number; color?: string; align?: string };
    return {
      x: single.x,
      y: single.y,
      width: single.width,
      height: single.height,
      text: single.text ?? "",
      font: style.font ?? "Helvetica",
      size: style.size ?? 10,
      color: style.color ?? "#000000",
      align: style.align ?? "left",
      rotation: single.rotation ?? 0,
    };
  };

  const applyProperties = (values: Values) => {
    const num = (value: unknown, fallback: number) => {
      const n = Number(value);
      return Number.isFinite(n) ? n : fallback;
    };
    update(elements.map((element) => {
      if (!selected.includes(element.id)) return element;
      const next: DesignElement = {
        ...element,
        x: num(values.x, element.x),
        y: num(values.y, element.y),
        width: num(values.width, element.width),
        height: num(values.height, element.height),
        rotation: num(values.rotation, element.rotation ?? 0),
      };
      if (single?.type === "text") {
        next.text = String(values.text ?? "");
        next.style = { ...(element.style ?? {}), font: String(values.font ?? "Helvetica"), size: num(values.size, 10), color: String(values.color ?? "#000000"), align: String(values.align ?? "left") };
      }
      return next;
    }));
  };

  const applyMultiPosition = (values: Values) => {
    const x = Number(values.x);
    const y = Number(values.y);
    update(elements.map((element) => (selected.includes(element.id) ? { ...element, x: Number.isFinite(x) ? x : element.x, y: Number.isFinite(y) ? y : element.y } : element)));
  };

  const onElementPointerDown = (event: React.PointerEvent, element: DesignElement) => {
    event.stopPropagation();
    const withShift = event.shiftKey;
    let ids = selected;
    if (withShift) {
      ids = selected.includes(element.id) ? selected.filter((id) => id !== element.id) : [...selected, element.id];
    } else if (!selected.includes(element.id)) {
      ids = [element.id];
    }
    setSelected(ids);
    const origins: Record<string, { x: number; y: number }> = {};
    for (const el of elements) if (ids.includes(el.id)) origins[el.id] = { x: el.x, y: el.y };
    setPast((old) => [...old.slice(-49), elements]);
    setFuture([]);
    setDragging({ startX: event.clientX, startY: event.clientY, origins });
  };

  const onPointerMove = (event: React.PointerEvent) => {
    if (!dragging) return;
    const dx = (event.clientX - dragging.startX) / (PT_PX * zoomRef.current);
    const dy = (event.clientY - dragging.startY) / (PT_PX * zoomRef.current);
    setElements((old) => old.map((el) => {
      const origin = dragging.origins[el.id];
      if (!origin) return el;
      return { ...el, x: Math.round((origin.x + dx) * 10) / 10, y: Math.round((origin.y + dy) * 10) / 10 };
    }));
  };

  const elementStyle = (element: DesignElement): React.CSSProperties => {
    const style = (element.style ?? {}) as { fill?: string; stroke?: string; strokeWidth?: number; size?: number; color?: string; align?: string; font?: string; opacity?: number };
    const base: React.CSSProperties = {
      position: "absolute",
      left: element.x * PT_PX * zoom,
      top: element.y * PT_PX * zoom,
      width: Math.max(8, element.width * PT_PX * zoom),
      height: element.height > 0 ? element.height * PT_PX * zoom : undefined,
      transform: element.rotation ? `rotate(${element.rotation}deg)` : undefined,
      transformOrigin: "top left",
      opacity: typeof element.opacity === "number" ? element.opacity : 1,
      cursor: "move",
      outline: selected.includes(element.id) ? "2px solid var(--focus)" : "1px dashed var(--field-line)",
      background: element.type === "text" ? "transparent" : style.fill && style.fill !== "transparent" ? style.fill : element.type === "line" ? "transparent" : "var(--sunken)",
      border: element.type === "line" ? "none" : `${style.strokeWidth ?? 1}px solid ${style.stroke ?? "var(--field-line)"}`,
      color: style.color ?? "var(--text)",
      fontSize: ((style.size ?? 10) * PT_PX * zoom),
      fontFamily: style.font?.includes("Bold") ? "bold sans-serif" : "sans-serif",
      fontWeight: style.font?.includes("Bold") ? 700 : 400,
      fontStyle: style.font?.includes("Oblique") || style.font?.includes("Italic") ? "italic" : "normal",
      textAlign: (style.align as React.CSSProperties["textAlign"]) ?? "left",
      overflow: "hidden",
      whiteSpace: "pre-wrap",
      userSelect: "none",
      padding: 0,
      lineHeight: 1.15,
    };
    if (element.type === "line") {
      base.height = Math.max(2, (style.strokeWidth ?? 1) * zoom);
      base.top = element.y * PT_PX * zoom;
      base.background = style.stroke ?? "var(--text)";
    }
    if (element.type === "circle") {
      base.borderRadius = "50%";
    }
    return base;
  };

  const label = (element: DesignElement): string => {
    if (element.type === "text") return element.text ?? "";
    if (element.type === "image") return t("Image");
    if (element.type === "table") return t("Table");
    if (element.type === "qr_code") return t("QR Code");
    if (element.type === "barcode") return t("Barcode");
    if (element.type === "circle") return t("Circle");
    if (element.type === "rectangle") return t("Rectangle");
    if (element.type === "line") return t("Line");
    return element.type;
  };

  const canvas = (
    <div
      className="designer"
      tabIndex={0}
      onKeyDown={onKeyDown}
      aria-label={t("Quote PDF Layout")}
      style={{ outline: "none" }}
    >
      <Card title={t("Elements")} actions={<Row><Button small onClick={removeSelected} disabled={!selected.length} title={selected.length ? undefined : t("Select an element first")}>{t("Delete Selected")}</Button></Row>}>
        <Row>
          {palette().map((part) => (
            <Button key={part.key} small onClick={() => add(part.key)}>{part.label}</Button>
          ))}
        </Row>
      </Card>
      <Card
        title={t("Page")}
        actions={
          <Row>
            <Button small onClick={() => setZoom((z) => Math.min(3, Math.round((z + 0.1) * 10) / 10))}>{t("Zoom In")}</Button>
            <Button small onClick={() => setZoom((z) => Math.max(0.3, Math.round((z - 0.1) * 10) / 10))}>{t("Zoom Out")}</Button>
            <Button small onClick={() => setZoom(1)}>{t("Reset Zoom")}</Button>
            <Button small onClick={fitWidth}>{t("Fit Width")}</Button>
            <Button small onClick={fitHeight}>{t("Fit Height")}</Button>
            <Button small onClick={fitPage}>{t("Fit Page")}</Button>
            <Button small onClick={actualSize}>{t("Actual Size")}</Button>
            <Button small onClick={() => setGrid((v) => !v)}>{t("Grid")}</Button>
            <Button small onClick={() => setFullscreen((v) => !v)}>{t("Toggle Fullscreen")}</Button>
            <Button small onClick={undo} disabled={!past.length}>{t("Undo")}</Button>
            <Button small onClick={redo} disabled={!future.length}>{t("Redo")}</Button>
            <Button small variant="danger" onClick={() => { update([]); setSelected([]); }}>{t("Clear Canvas")}</Button>
          </Row>
        }
      >
        <Stack>
          {Boolean(error) && <ErrorBox error={error} />}
          <div
            style={{
              overflow: "auto",
              maxWidth: "100%",
              maxHeight: fullscreen ? "75vh" : "70vh",
              border: "1px solid var(--line)",
              borderRadius: "var(--radius)",
              background: "var(--sunken)",
              padding: "1rem",
            }}
          >
            <div
              ref={pageRef}
              onPointerMove={onPointerMove}
              onPointerUp={() => setDragging(null)}
              onPointerLeave={() => setDragging(null)}
              onPointerDown={() => setSelected([])}
              style={{
                position: "relative",
                width: mmW * MM_PX * zoom,
                height: mmH * MM_PX * zoom,
                background: grid
                  ? "repeating-linear-gradient(to right, var(--line) 0 1px, transparent 1px 20px), repeating-linear-gradient(to bottom, var(--line) 0 1px, transparent 1px 20px), var(--surface)"
                  : "var(--surface)",
                boxShadow: "var(--shadow)",
                margin: "0 auto",
              }}
            >
              {elements.map((element) => (
                <div
                  key={element.id}
                  style={elementStyle(element)}
                  onPointerDown={(event) => onElementPointerDown(event, element)}
                  aria-label={`${label(element)}`}
                  role="button"
                  tabIndex={-1}
                >
                  {element.type === "text" ? element.text : element.type === "table" ? `${t("Table")} (${Array.isArray(element.columns) ? element.columns.length : 0})` : label(element)}
                </div>
              ))}
            </div>
          </div>
          <Row between>
            <span className="muted">{t("Zoom {percent}%", { percent: Math.round(zoom * 100) })}</span>
            <span className="muted">{t("Selected: {count}", { count: selected.length })}</span>
          </Row>
        </Stack>
      </Card>
      <Card title={t("Properties")}>
        {!selectedElements.length && <p className="muted">{t("Choose an element on the page.")}</p>}
        {selectedElements.length > 1 && (
          <Form
            key="multi"
            fields={[
              { name: "x", label: t("X"), type: "number" },
              { name: "y", label: t("Y"), type: "number" },
            ]}
            submitLabel={t("Apply")}
            onSubmit={applyMultiPosition}
            onChange={(values) => applyMultiPosition(values)}
            noGuard
          />
        )}
        {single && (
          <Form
            key={single.id}
            fields={propertyFields()}
            values={propertyValues()}
            submitLabel={t("Apply")}
            onSubmit={applyProperties}
            onChange={(values) => applyProperties(values)}
            noGuard
          />
        )}
      </Card>
      <Card title={t("Layers")}>
        <Stack gap="small">
          {[...elements].reverse().map((element) => (
            <Row key={element.id} between>
              <Button small variant={selected.includes(element.id) ? "primary" : "plain"} aria-pressed={selected.length === 1 && selected[0] === element.id} onClick={() => setSelected([element.id])}>
                <span data-raw="">{`${element.type}: ${label(element)}`}</span>
              </Button>
              <span className="muted" data-fmt="">{`${element.x}, ${element.y}`}</span>
            </Row>
          ))}
        </Stack>
      </Card>
      <Card title={t("Template")}>
        <Form
          fields={[{ name: "date_format", label: t("Date Format"), type: "text" }]}
          values={{ date_format: dateFormat }}
          submitLabel={t("Save Design")}
          onChange={(values) => setDateFormat(String(values.date_format ?? "%d.%m.%Y"))}
          onSubmit={(values) => save(String(values.date_format ?? "%d.%m.%Y"))}
          noGuard
        >
          <Row>
            <a className="btn" href={`${layoutApi}/export-json/${encodeURIComponent(size)}`} download>{t("Export JSON")}</a>
            <Button onClick={() => setImportOpen(true)}>{t("Import JSON")}</Button>
            <Button onClick={() => setShowCode(true)}>{t("View Code")}</Button>
            {sees.prices && <Button onClick={() => void preview()}>{t("Generate Preview")}</Button>}
            <Button variant="danger" onClick={() => void resetLayout()}>{t("Reset")}</Button>
          </Row>
        </Form>
      </Card>
    </div>
  );

  // The dialogs stay there in both views, so their buttons work in full screen too.
  return (
    <>
      {fullscreen ? (
        <div style={{ position: "fixed", inset: 0, overflow: "auto", background: "var(--bg)", padding: "1rem", zIndex: 50 }}>
          <Stack gap="large">{canvas}</Stack>
        </div>
      ) : (
        <Stack gap="large">{canvas}</Stack>
      )}
      <Dialog title={t("Code")} open={showCode} onClose={() => setShowCode(false)} wide actions={<Button onClick={() => setShowCode(false)}>{t("Close")}</Button>}>
        <pre data-raw="" style={{ whiteSpace: "pre-wrap", maxHeight: "60vh", overflow: "auto", margin: 0 }}>
          {JSON.stringify(currentJson(), null, 2)}
        </pre>
      </Dialog>
      <Dialog
        title={t("Preview")}
        open={previewOpen}
        onClose={() => setPreviewOpen(false)}
        wide
        actions={
          <>
            <Button onClick={() => void preview()}>{t("Refresh Preview")}</Button>
            <Button onClick={() => setPreviewOpen(false)}>{t("Close Preview")}</Button>
          </>
        }
      >
        {previewUrl && (
          <iframe title={t("Preview")} src={previewUrl} style={{ width: "100%", height: "60vh", border: "1px solid var(--line)" }} />
        )}
      </Dialog>
      <Dialog title={t("Import JSON")} open={importOpen} onClose={() => setImportOpen(false)}>
        {importOpen && (
          <Form
            fields={[{ name: "json_file", label: t("Template JSON file"), type: "file", required: true, accept: ".json,application/json" }]}
            submitLabel={t("Import")}
            cancelLabel={t("Cancel")}
            onCancel={() => setImportOpen(false)}
            onSubmit={async (values) => {
              setError(null);
              try {
                await api.post(`${layoutApi}/import-json`, toFormData({ ...values, page_size: size }));
                setImportOpen(false);
                toast(t("Template imported successfully"));
                onSaved();
              } catch (problem) {
                setError(problem);
              }
            }}
            noGuard
          />
        )}
      </Dialog>
    </>
  );
}

export default function QuotePdfLayout() {
  const [size, setSize] = useState("A4");
  const query = useQuery({
    queryKey: ["quotes", "pdf-layout", size],
    queryFn: () => api.get<LayoutAnswer>(layoutApi, { size }),
  });
  const data = query.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Quote PDF Layout")}
        sub={t("Edit the quote PDF template by paper size")}
        back={{ to: "/quotes", label: t("Quotes") }}
        actions={<a className="btn" href={`${layoutApi}/export-json/${encodeURIComponent(size)}`} download>{t("Export JSON")}</a>}
      />
      <Card title={t("Paper Size")}>
        <Row>
          <label>
            <span>{t("Paper Size")}</span>
            <select aria-label={t("Paper Size")} value={size} onChange={(event) => setSize(event.target.value)}>
              {pageSizes().map((option) => (
                <option key={option.value} value={option.value}>{option.label}</option>
              ))}
            </select>
          </label>
          <Button onClick={() => void query.refetch()}>{t("Refresh")}</Button>
        </Row>
        {data && (
          <Facts
            items={[
              [t("Current Page Size"), <span key="size" data-raw="">{data.page_size}</span>],
              [t("Template Date Format"), <span key="fmt" data-raw="">{data.template.date_format}</span>],
              [t("Saved Templates"), <span key="n">{data.templates.length}</span>],
            ]}
          />
        )}
      </Card>
      <ErrorBox error={query.error} />
      {query.isPending && <Loading />}
      {data && <Designer key={`${size}-${data.template.updated_at}`} size={size} template={data.template} onSaved={() => void query.refetch()} />}
    </Stack>
  );
}
