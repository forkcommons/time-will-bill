// A form from a description of its fields. Errors of the server appear at their field,
// and leaving with unsaved changes asks first.
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useBlocker } from "react-router";
import { ApiError } from "./api.ts";
import { FileInput, SearchChoice, TagsInput, type Option } from "./choose.tsx";
import { formatHours, parseHours, secondsToDecimal } from "./format.ts";
import { useSettings } from "./me.ts";
import { Dialog } from "./overlay.tsx";
import { MentionTextarea } from "./mentions.tsx";
import { RichTextInput } from "./richtext.tsx";
import { t } from "./t.ts";
import { HelpBox, HelpTip, type HelpTopic } from "./tips.tsx";
import { Button, cx, ErrorBox } from "./ui.tsx";

export type FieldType =
  | "text" | "textarea" | "richtext" | "number" | "money" | "hours" | "date" | "daterange" | "time"
  | "choice" | "search" | "multi" | "tags" | "color" | "file" | "switch" | "password";

export interface Field {
  name: string;
  /** Already translated: t("Target hours"). */
  label: string;
  type: FieldType;
  required?: boolean;
  help?: string;
  /** A short help tip next to the field label. Already translated with t(). */
  tip?: string;
  /** A help box next to the field label: a title and short help points. Already translated. */
  helpBox?: HelpTopic;
  placeholder?: string;
  /** choice and multi. */
  options?: Option[];
  /** tags: recent tags offered as suggestions. */
  suggestions?: string[];
  /** money: defaults to the currency of the office. */
  currency?: string;
  /** hours: what onSubmit gets, whole "seconds" or a "decimal" text of hours (the default). */
  unit?: "seconds" | "decimal";
  /** number, money, hours: buttons that fill the field. */
  presets?: { label: string; value: string }[];
  /** search */
  load?: (query: string) => Promise<Option[]>;
  create?: (name: string) => Promise<Option>;
  /** file */
  accept?: string;
  multiple?: boolean;
  current?: string;
  maxLength?: number;
  autoComplete?: string;
  /** textarea: the @ name help of this program's people. */
  mentions?: boolean;
  /** A small button that fills this field from the other values (for example "Suggest"). */
  suggest?: { label: string; value: (values: Values) => string };
  /** Shown only while this is true. */
  showIf?: (values: Values) => boolean;
}

export type Values = Record<string, unknown>;
type Errors = Record<string, string>;

/** The value in the form (text for numbers) from the value of the program. */
function toInput(field: Field, value: unknown, style: "decimal" | "hm"): unknown {
  switch (field.type) {
    case "switch":
      return Boolean(value);
    case "multi":
    case "tags":
      return Array.isArray(value) ? value : [];
    case "file":
      return [];
    case "search":
      return value ?? null;
    case "daterange":
      return value ?? { from: "", to: "" };
    case "hours":
      if (value === null || value === undefined || value === "") return "";
      {
      // Plain digits, not the writing of the language: the box must be able to read them again.
      const seconds = field.unit === "seconds" ? Number(value) : Math.round(Number(value) * 3600);
      return style === "hm" ? formatHours(seconds, "hm") : secondsToDecimal(seconds);
    }
    default:
      return value === null || value === undefined ? "" : String(value);
  }
}

/** The value for the program; throws the text of the problem. */
export function toOutput(field: Field, value: unknown): unknown {
  const empty =
    value === "" || value === null || (Array.isArray(value) && !value.length) ||
    (field.type === "daterange" && !(value as { from: string }).from && !(value as { to: string }).to);
  if (empty) {
    if (field.required && !(field.type === "file" && field.current)) throw t("Please fill in this field.");
    if (field.type === "multi" || field.type === "tags") return [];
    return null;
  }
  switch (field.type) {
    case "number":
    case "money": {
      const text = String(value).replace(/\s/g, "").replace(",", ".");
      if (!/^-?(\d+(\.\d{0,4})?|\.\d{1,4})$/.test(text)) throw t("Please enter a number, for example 12.50.");
      return text;
    }
    case "hours": {
      const seconds = parseHours(String(value));
      if (seconds === null) throw t("Please enter hours as 1:30 or 1.5.");
      return field.unit === "seconds" ? seconds : secondsToDecimal(seconds);
    }
    case "daterange": {
      const range = value as { from: string; to: string };
      if (range.from && range.to && range.to < range.from) throw t("The end is before the start.");
      return range;
    }
    case "search":
      return (value as Option).value;
    case "file":
      return field.multiple ? value : (value as File[])[0];
    default:
      return value;
  }
}

const snapshot = (values: Values) =>
  JSON.stringify(values, (_, v: unknown) => (v instanceof File ? `${v.name}:${v.size}` : v));

function LeaveGuard({ saving }: { saving: { current: boolean } }) {
  const blocker = useBlocker(({ currentLocation, nextLocation }) => !saving.current && currentLocation.pathname !== nextLocation.pathname);
  useEffect(() => {
    const warn = (e: BeforeUnloadEvent) => e.preventDefault();
    addEventListener("beforeunload", warn);
    return () => removeEventListener("beforeunload", warn);
  }, []);
  return (
    <Dialog
      open={blocker.state === "blocked"}
      title={t("Leave without saving?")}
      onClose={() => blocker.reset?.()}
      actions={
        <>
          <Button onClick={() => blocker.reset?.()}>{t("Stay on this page")}</Button>
          <Button variant="danger" onClick={() => blocker.proceed?.()}>{t("Leave")}</Button>
        </>
      }
    >
      <p>{t("Your changes are not saved yet.")}</p>
    </Dialog>
  );
}

export function Form({ fields, values, onSubmit, submitLabel, cancelLabel, onCancel, onChange, onClearSecret, children, noGuard }: {
  fields: Field[];
  values?: Values;
  onSubmit: (values: Values) => Promise<unknown> | void;
  submitLabel?: string;
  cancelLabel?: string;
  onCancel?: () => void;
  onChange?: (values: Values) => void;
  /** Clears a saved secret field; the button beside each password field calls it. */
  onClearSecret?: (name: string) => Promise<void>;
  children?: ReactNode;
  noGuard?: boolean;
}) {
  const settings = useSettings();
  const style = settings.hours_format ?? "decimal";
  const [state, setState] = useState<Values>(() => Object.fromEntries(fields.map((f) => [f.name, toInput(f, values?.[f.name], style)])));
  const [saved, setSaved] = useState(() => snapshot(state));
  const [errors, setErrors] = useState<Errors>({});
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [clearing, setClearing] = useState<string | null>(null);
  const saving = useRef(false);
  const form = useRef<HTMLFormElement>(null);
  const base = useId();
  const dirty = snapshot(state) !== saved;
  const shown = fields.filter((f) => !f.showIf || f.showIf(state));

  const set = (name: string, value: unknown) => {
    const next = { ...state, [name]: value };
    setState(next);
    setErrors((old) => ({ ...old, [name]: "" }));
    onChange?.(next);
  };
  const focusFirst = () =>
    requestAnimationFrame(() => form.current?.querySelector<HTMLElement>("[aria-invalid=true]")?.focus());

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    const out: Values = {};
    const found: Errors = {};
    for (const field of shown) {
      try {
        out[field.name] = toOutput(field, state[field.name]);
      } catch (problem) {
        found[field.name] = String(problem);
      }
    }
    setErrors(found);
    setError(null);
    if (Object.keys(found).length) return focusFirst();
    setBusy(true);
    saving.current = true;
    try {
      await onSubmit(out);
      setSaved(snapshot(state));
    } catch (problem) {
      const atFields = problem instanceof ApiError ? problem.fields : {};
      setErrors(atFields);
      // A text for a field that is not on the form goes to the top.
      const elsewhere = Object.keys(atFields).filter((name) => !shown.some((f) => f.name === name));
      const onlyFields = Object.keys(atFields).length > 0 && !elsewhere.length;
      setError(onlyFields ? new ApiError(422, t("Some entries are not right. Please check them.")) : problem);
      focusFirst();
    } finally {
      saving.current = false;
      setBusy(false);
    }
  };

  const control = (field: Field, id: string) => {
    const value = state[field.name];
    const aria = {
      id,
      required: field.required,
      "aria-invalid": errors[field.name] ? true : undefined,
      "aria-describedby": [errors[field.name] && `${id}-error`, field.help && `${id}-help`].filter(Boolean).join(" ") || undefined,
    };
    const text = {
      ...aria,
      value: value as string,
      placeholder: field.placeholder,
      maxLength: field.maxLength,
      autoComplete: field.autoComplete,
      onChange: (e: { target: { value: string } }) => set(field.name, e.target.value),
    };
    switch (field.type) {
      case "textarea":
        return field.mentions
          ? (
            <MentionTextarea
              {...aria}
              value={value as string}
              rows={4}
              placeholder={field.placeholder}
              maxLength={field.maxLength}
              onChange={(v) => set(field.name, v)}
            />
          )
          : <textarea rows={4} {...text} />;
      case "richtext":
        return <RichTextInput {...aria} value={value as string} onChange={(v) => set(field.name, v)} />;
      case "password":
        if (!onClearSecret) return <input type="password" {...text} />;
        return (
          <span className="row">
            <input type="password" {...text} />
            <Button
              small
              disabled={clearing === field.name}
              aria-label={t("Clear {label}", { label: field.label })}
              onClick={async () => {
                setClearing(field.name);
                setError(null);
                setErrors((old) => ({ ...old, [field.name]: "" }));
                try {
                  await onClearSecret(field.name);
                  set(field.name, "");
                } catch (problem) {
                  setError(problem);
                } finally {
                  setClearing(null);
                }
              }}
            >
              {t("Clear")}
            </Button>
          </span>
        );
      case "date":
        return <input type="date" {...text} />;
      case "time":
        return <input type="time" {...text} />;
      case "color":
        return <input type="color" {...text} value={(value as string) || "#1b4d89"} />;
      case "number":
      case "hours":
        return <input type="text" inputMode={field.type === "hours" ? "text" : "decimal"} className="num-input" {...text} />;
      case "money":
        return (
          <span className="affix">
            <input type="text" inputMode="decimal" className="num-input" {...text} />
            <span data-raw="">{field.currency ?? settings.currency ?? "EUR"}</span>
          </span>
        );
      case "daterange": {
        const range = value as { from: string; to: string };
        return (
          <span className="row">
            <input {...aria} type="date" aria-label={t("From")} value={range.from} onChange={(e) => set(field.name, { ...range, from: e.target.value })} />
            <span aria-hidden="true">–</span>
            <input type="date" aria-label={t("To")} value={range.to} min={range.from} onChange={(e) => set(field.name, { ...range, to: e.target.value })} />
          </span>
        );
      }
      case "choice":
        return (
          <select {...aria} value={value as string} onChange={(e) => set(field.name, e.target.value)}>
            {(!field.required || value === "") && <option value="">{field.placeholder ?? t("Choose…")}</option>}
            {field.options?.map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
          </select>
        );
      case "multi": {
        const chosen = value as (string | number)[];
        return (
          <div className="checks" role="group" id={id} aria-labelledby={`${id}-label`} aria-invalid={aria["aria-invalid"]} aria-describedby={aria["aria-describedby"]} tabIndex={-1}>
            {field.options?.map((o) => (
              <label key={o.value} className="check">
                <input type="checkbox" checked={chosen.includes(o.value)} onChange={(e) => set(field.name, e.target.checked ? [...chosen, o.value] : chosen.filter((x) => x !== o.value))} />
                <span>{o.label}</span>
              </label>
            ))}
          </div>
        );
      }
      case "search":
        return <SearchChoice {...aria} value={value as Option | null} load={field.load!} create={field.create} onChange={(v) => set(field.name, v)} />;
      case "tags":
        return <TagsInput {...aria} value={value as string[]} suggestions={field.suggestions} onChange={(v) => set(field.name, v)} />;
      case "file":
        return <FileInput {...aria} value={value as File[]} accept={field.accept} multiple={field.multiple} current={field.current} onChange={(v) => set(field.name, v)} />;
      default:
        return <input type="text" {...text} />;
    }
  };

  return (
    <form ref={form} className="form" onSubmit={submit} noValidate>
      {!noGuard && dirty && <LeaveGuard saving={saving} />}
      <ErrorBox error={error} />
      {shown.map((field) => {
        const id = `${base}-${field.name}`;
        const help = field.help && <p className="help" id={`${id}-help`}>{field.help}</p>;
        const problem = errors[field.name] && <p className="field-error" id={`${id}-error`}>{errors[field.name]}</p>;
        if (field.type === "switch") {
          return (
            <div key={field.name} className="field">
              <label className="check switch">
                <input type="checkbox" role="switch" id={id} checked={state[field.name] as boolean} aria-describedby={field.help ? `${id}-help` : undefined} onChange={(e) => set(field.name, e.target.checked)} />
                <span>{field.label}</span>
              </label>
              {(field.tip || field.helpBox) && (
                <span className="row">
                  {field.tip && <HelpTip text={field.tip} label={t("Help about {label}", { label: field.label })} />}
                  {field.helpBox && <HelpBox title={field.helpBox.title} points={field.helpBox.points} label={t("Help about {label}", { label: field.label })} />}
                </span>
              )}
              {help}
              {problem}
            </div>
          );
        }
        return (
          <div key={field.name} className={cx("field", errors[field.name] && "invalid")}>
            <div className="label-row">
              <label htmlFor={id} id={`${id}-label`}>
                {field.label}
                {field.required && <span className="required" aria-hidden="true"> *</span>}
              </label>
              {field.tip && <HelpTip text={field.tip} label={t("Help about {label}", { label: field.label })} />}
              {field.helpBox && <HelpBox title={field.helpBox.title} points={field.helpBox.points} label={t("Help about {label}", { label: field.label })} />}
            </div>
            {control(field, id)}
            {field.presets && (
              <div className="row presets">
                {field.presets.map((p) => <Button key={p.value} small aria-pressed={String(state[field.name] ?? "") === p.value} onClick={() => set(field.name, p.value)}>{p.label}</Button>)}
              </div>
            )}
            {field.suggest && (
              <div className="row presets">
                <Button small onClick={() => set(field.name, field.suggest!.value(state))}>{field.suggest.label}</Button>
              </div>
            )}
            {help}
            {problem}
          </div>
        );
      })}
      {children}
      <div className="row end form-actions">
        {onCancel && <Button onClick={onCancel}>{cancelLabel ?? t("Cancel")}</Button>}
        <Button type="submit" variant="primary" disabled={busy}>{submitLabel ?? t("Save")}</Button>
      </div>
    </form>
  );
}
