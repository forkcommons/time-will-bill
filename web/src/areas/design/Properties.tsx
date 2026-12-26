// The right-hand properties panel of the designer: every field of the selected element.
import { useId } from "react";
import { t } from "../../kit";
import { numOf, strOf, styleOf, type DesignElement } from "./parts.tsx";

interface Props {
  element: DesignElement;
  onChange: (next: DesignElement) => void;
}

function Field({ label, children }: { label: string; children: (id: string) => React.ReactNode }) {
  const id = useId();
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {children(id)}
    </div>
  );
}

function Num({
  label,
  value,
  onChange,
  min,
  step = 1,
}: {
  label: string;
  value: number;
  onChange: (n: number) => void;
  min?: number;
  step?: number;
}) {
  return (
    <Field label={label}>
      {(id) => (
        <input
          id={id}
          type="number"
          value={Number.isFinite(value) ? value : 0}
          min={min}
          step={step}
          onChange={(e) => onChange(numOf(e.target.value))}
        />
      )}
    </Field>
  );
}

function Text({
  label,
  value,
  onChange,
  placeholder,
}: {
  label: string;
  value: string;
  onChange: (v: string) => void;
  placeholder?: string;
}) {
  return (
    <Field label={label}>
      {(id) => <input id={id} type="text" value={value} placeholder={placeholder} onChange={(e) => onChange(e.target.value)} />}
    </Field>
  );
}

function Area({ label, value, onChange }: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <Field label={label}>
      {(id) => <textarea id={id} rows={3} value={value} onChange={(e) => onChange(e.target.value)} />}
    </Field>
  );
}

function Color({ label, value, fallback = "#000000", onChange }: { label: string; value: string; fallback?: string; onChange: (v: string) => void }) {
  const shown = /^#[0-9a-fA-F]{6}$/.test(value) ? value : fallback;
  return (
    <Field label={label}>
      {(id) => (
        <span className="row">
          <input id={id} type="color" value={shown} onChange={(e) => onChange(e.target.value)} />
          <input
            type="text"
            aria-label={t("Colour code")}
            value={value}
            style={{ inlineSize: "7rem" }}
            onChange={(e) => onChange(e.target.value)}
          />
        </span>
      )}
    </Field>
  );
}

function Choice({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: string;
  options: { value: string; label: string }[];
  onChange: (v: string) => void;
}) {
  return (
    <Field label={label}>
      {(id) => (
        <select id={id} value={value} onChange={(e) => onChange(e.target.value)}>
          {options.map((o) => (
            <option key={o.value} value={o.value}>{o.label}</option>
          ))}
        </select>
      )}
    </Field>
  );
}

const FONTS: { value: string; label: string }[] = [
  { value: "Helvetica", label: t("Sans") },
  { value: "Times-Roman", label: t("Serif") },
  { value: "Courier", label: t("Mono") },
];

function splitFont(font: string): { family: string; style: string } {
  const lower = font.toLowerCase();
  const style = lower.includes("bold") && (lower.includes("italic") || lower.includes("oblique"))
    ? "bolditalic"
    : lower.includes("bold")
      ? "bold"
      : lower.includes("italic") || lower.includes("oblique")
        ? "italic"
        : "normal";
  const family = lower.includes("times") || lower.includes("serif")
    ? "Times-Roman"
    : lower.includes("courier") || lower.includes("mono")
      ? "Courier"
      : "Helvetica";
  return { family, style };
}

function joinFont(family: string, style: string): string {
  if (style === "normal") return family;
  const suffix = family === "Times-Roman" ? (style === "bold" ? "Bold" : style === "italic" ? "Italic" : "BoldItalic") : style === "bold" ? "Bold" : style === "italic" ? "Oblique" : "BoldOblique";
  return family === "Times-Roman" ? `Times-${suffix}` : `${family}-${suffix}`;
}

interface Column {
  header: string;
  width: number;
  field: string;
  align: string;
}

function columnsOf(element: DesignElement): Column[] {
  const raw = element.columns;
  if (!Array.isArray(raw)) return [];
  return raw.map((c) => {
    const obj = (c && typeof c === "object" ? c : {}) as Record<string, unknown>;
    return {
      header: strOf(obj.header),
      width: numOf(obj.width, 100),
      field: strOf(obj.field),
      align: strOf(obj.align, "left"),
    };
  });
}

function rowTemplatesOf(element: DesignElement): Record<string, string> {
  const raw = element.row_template;
  const out: Record<string, string> = {};
  if (raw && typeof raw === "object" && !Array.isArray(raw)) {
    for (const [key, value] of Object.entries(raw as Record<string, unknown>)) out[key] = strOf(value);
  }
  return out;
}

export default function Properties({ element, onChange }: Props) {
  const style = styleOf(element);
  const set = (patch: Partial<DesignElement>) => onChange({ ...element, ...patch });
  const setStyle = (patch: Record<string, unknown>) => set({ style: { ...style, ...patch } });
  const type = element.type;
  const opacity = numOf(element.opacity ?? style.opacity, 1);
  const rotation = numOf(element.rotation, 0);
  const hidden = Boolean(element.hidden);
  const width = numOf(element.width, type === "text" ? 400 : type === "line" ? 200 : 100);
  const height = numOf(element.height, 100);

  const common = (
    <>
      <Num label={t("Position X")} value={numOf(element.x)} onChange={(x) => set({ x })} />
      <Num label={t("Position Y")} value={numOf(element.y)} onChange={(y) => set({ y })} />
      {type !== "circle" && type !== "spacer" && (
        <Num label={t("Width")} value={width} min={1} onChange={(w) => set({ width: Math.max(1, w) })} />
      )}
      {(type === "rectangle" || type === "image" || type === "table" || type === "qr_code" || type === "barcode" || type === "text") && (
        <Num label={t("Height")} value={height} min={0} onChange={(h) => set({ height: Math.max(0, h) })} />
      )}
      {type !== "spacer" && (
        <>
          <Num label={t("Rotation")} value={rotation} onChange={(r) => set({ rotation: r })} />
          <Field label={t("Opacity")}>
            {(id) => (
              <span className="row">
                <input
                  id={id}
                  type="range"
                  min="0"
                  max="1"
                  step="0.05"
                  value={opacity}
                  onChange={(e) => set({ opacity: Number(e.target.value) })}
                />
                <span className="muted" data-fmt="">{Math.round(opacity * 100)}%</span>
              </span>
            )}
          </Field>
        </>
      )}
      <label className="check switch">
        <input type="checkbox" role="switch" checked={hidden} onChange={(e) => set({ hidden: e.target.checked })} />
        <span>{t("Hidden")}</span>
      </label>
    </>
  );

  if (type === "text") {
    const { family, style: fontStyle } = splitFont(strOf(style.font, "Helvetica"));
    return (
      <>
        <Area label={t("Text content")} value={strOf(element.text)} onChange={(text) => set({ text })} />
        <Num label={t("Font size")} value={numOf(style.size, 10)} min={1} onChange={(size) => setStyle({ size })} />
        <Choice
          label={t("Font")}
          value={family}
          options={FONTS}
          onChange={(next) => setStyle({ font: joinFont(next, fontStyle) })}
        />
        <Choice
          label={t("Font style")}
          value={fontStyle}
          options={[
            { value: "normal", label: t("Normal") },
            { value: "bold", label: t("Bold") },
            { value: "italic", label: t("Italic") },
          ]}
          onChange={(next) => setStyle({ font: joinFont(family, next) })}
        />
        <Color label={t("Text colour")} value={strOf(style.color, "#000000")} onChange={(color) => setStyle({ color })} />
        <Choice
          label={t("Text align")}
          value={strOf(style.align, "left")}
          options={[
            { value: "left", label: t("Left") },
            { value: "center", label: t("Centre") },
            { value: "right", label: t("Right") },
            { value: "justify", label: t("Justified") },
          ]}
          onChange={(align) => setStyle({ align })}
        />
        <Choice
          label={t("Vertical align")}
          value={strOf(style.verticalAlign, "top")}
          options={[
            { value: "top", label: t("Top") },
            { value: "middle", label: t("Middle") },
            { value: "bottom", label: t("Bottom") },
          ]}
          onChange={(verticalAlign) => setStyle({ verticalAlign })}
        />
        {common}
      </>
    );
  }

  if (type === "image") {
    return (
      <>
        <Text label={t("Image source")} value={strOf(element.source)} placeholder={t("logo or a picture name")} onChange={(source) => set({ source })} />
        <label className="check switch">
          <input type="checkbox" role="switch" checked={Boolean(element.decorative)} onChange={(e) => set({ decorative: e.target.checked })} />
          <span>{t("Stretch to the box")}</span>
        </label>
        <Field label={t("Upload a picture")}>
          {(id) => (
            <input
              id={id}
              type="file"
              accept="image/png,image/jpeg,image/svg+xml"
              onChange={(e) => {
                const file = e.target.files?.[0];
                if (!file) return;
                const reader = new FileReader();
                reader.onload = () => {
                  if (typeof reader.result === "string") set({ source: reader.result, decorative: true });
                };
                reader.readAsDataURL(file);
              }}
            />
          )}
        </Field>
        {common}
      </>
    );
  }

  if (type === "rectangle" || type === "circle") {
    const fill = style.fill ?? element.fill;
    const noFill = fill === null || fill === undefined || fill === "" || fill === "transparent" || fill === "none";
    return (
      <>
        <label className="check switch">
          <input
            type="checkbox"
            role="switch"
            checked={noFill}
            onChange={(e) => setStyle({ fill: e.target.checked ? null : "#ffffff" })}
          />
          <span>{t("No fill")}</span>
        </label>
        {!noFill && <Color label={t("Fill colour")} value={strOf(fill, "#ffffff")} fallback="#ffffff" onChange={(c) => setStyle({ fill: c })} />}
        <Color label={t("Line colour")} value={strOf(style.stroke ?? element.stroke, "#000000")} onChange={(c) => setStyle({ stroke: c })} />
        <Num label={t("Line width")} value={numOf(style.strokeWidth ?? element.strokeWidth, 1)} min={0} step={0.5} onChange={(w) => setStyle({ strokeWidth: w })} />
        {common}
      </>
    );
  }

  if (type === "line") {
    return (
      <>
        <Color label={t("Line colour")} value={strOf(style.stroke ?? element.stroke, "#000000")} onChange={(c) => setStyle({ stroke: c })} />
        <Num label={t("Line width")} value={numOf(style.strokeWidth ?? element.strokeWidth, 1)} min={0} step={0.5} onChange={(w) => setStyle({ strokeWidth: w })} />
        {common}
      </>
    );
  }

  if (type === "table") {
    const cols = columnsOf(element);
    const templates = rowTemplatesOf(element);
    const setColumns = (next: Column[]) => set({ columns: next });
    const setTemplate = (field: string, value: string) => {
      const next = { ...templates };
      if (value) next[field] = value;
      else delete next[field];
      set({ row_template: next });
    };
    return (
      <>
        <Area label={t("Data source")} value={strOf(element.data)} onChange={(data) => set({ data })} />
        <h3>{t("Columns")}</h3>
        {cols.map((col, index) => (
          <div key={index} className="stack small" style={{ paddingBlockEnd: "0.5rem", borderBlockEnd: "1px solid var(--line)" }}>
            <Text
              label={t("Header")}
              value={col.header}
              onChange={(header) => setColumns(cols.map((c, i) => (i === index ? { ...c, header } : c)))}
            />
            <Text
              label={t("Field")}
              value={col.field}
              onChange={(field) => setColumns(cols.map((c, i) => (i === index ? { ...c, field } : c)))}
            />
            <Num
              label={t("Column width")}
              value={col.width}
              min={10}
              onChange={(width) => setColumns(cols.map((c, i) => (i === index ? { ...c, width: Math.max(10, width) } : c)))}
            />
            <Choice
              label={t("Align")}
              value={col.align}
              options={[
                { value: "left", label: t("Left") },
                { value: "center", label: t("Centre") },
                { value: "right", label: t("Right") },
              ]}
              onChange={(align) => setColumns(cols.map((c, i) => (i === index ? { ...c, align } : c)))}
            />
            <Text
              label={t("Row template for {field}", { field: col.field || String(index + 1) })}
              value={templates[col.field] ?? ""}
              placeholder={t("{{ item.%s }}", { s: col.field })}
              onChange={(v) => setTemplate(col.field, v)}
            />
          </div>
        ))}
        <Color label={t("Header background")} value={strOf(style.headerBackground, "#f8f9fa")} fallback="#f8f9fa" onChange={(c) => setStyle({ headerBackground: c })} />
        <Color label={t("Header text colour")} value={strOf(style.headerTextColor, "#000000")} onChange={(c) => setStyle({ headerTextColor: c })} />
        <Color label={t("Row background")} value={strOf(style.rowBackground, "#ffffff")} fallback="#ffffff" onChange={(c) => setStyle({ rowBackground: c })} />
        <Color label={t("Row text colour")} value={strOf(style.rowTextColor, "#000000")} onChange={(c) => setStyle({ rowTextColor: c })} />
        <Color label={t("Border colour")} value={strOf(style.borderColor, "#e2e8f0")} fallback="#e2e8f0" onChange={(c) => setStyle({ borderColor: c })} />
        <Num label={t("Border width")} value={numOf(style.borderWidth, 0.5)} min={0} step={0.25} onChange={(w) => setStyle({ borderWidth: w })} />
        <Num label={t("Header font size")} value={numOf(style.headerFontSize, 12)} min={1} onChange={(s) => setStyle({ headerFontSize: s })} />
        <Num label={t("Row font size")} value={numOf(style.rowFontSize, 10)} min={1} onChange={(s) => setStyle({ rowFontSize: s })} />
        {common}
      </>
    );
  }

  if (type === "qr_code" || type === "barcode") {
    return (
      <>
        <Text label={t("Value")} value={strOf(element.value)} onChange={(value) => set({ value })} />
        {type === "qr_code" && (
          <label className="check switch">
            <input type="checkbox" role="switch" checked={Boolean(element.epc)} onChange={(e) => set({ epc: e.target.checked })} />
            <span>{t("Payment code (EPC / GiroCode)")}</span>
          </label>
        )}
        {common}
      </>
    );
  }

  return <>{common}</>;
}
