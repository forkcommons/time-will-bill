import type { ButtonHTMLAttributes, CSSProperties, ReactNode } from "react";
import { Link } from "react-router";
import { ApiError } from "./api.ts";
import { formatDate, formatDateTime, formatHours, formatMoney, formatNumber, formatRate } from "./format.ts";
import { useSettings } from "./me.ts";
import { t } from "./t.ts";

export const cx = (...names: (string | false | null | undefined)[]) => names.filter(Boolean).join(" ");

type Variant = "primary" | "plain" | "quiet" | "danger";
type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; small?: boolean };

export function Button({ variant = "plain", small, className, type = "button", ...rest }: ButtonProps) {
  return <button type={type} className={cx("btn", variant, small && "small", className)} {...rest} />;
}

export function LinkButton({ to, variant = "plain", small, children }: { to: string; variant?: Variant; small?: boolean; children: ReactNode }) {
  return <Link to={to} className={cx("btn", variant, small && "small")}>{children}</Link>;
}

export type Tone = "neutral" | "good" | "warn" | "bad" | "info";

export function Badge({ tone = "neutral", children }: { tone?: Tone; children: ReactNode }) {
  return <span className={cx("badge", tone)}>{children}</span>;
}

export function Card({ title, actions, children, id }: { title?: string; actions?: ReactNode; children: ReactNode; id?: string }) {
  return (
    <section className="card" id={id}>
      {(title || actions) && (
        <header className="card-head">
          {title && <h2>{title}</h2>}
          {actions && <div className="row">{actions}</div>}
        </header>
      )}
      {children}
    </section>
  );
}

export function StatTile({ label, value, hint, tone }: { label: string; value: ReactNode; hint?: ReactNode; tone?: Tone }) {
  return (
    <div className={cx("stat", tone)}>
      <span className="stat-label">{label}</span>
      <span className="stat-value">{value}</span>
      {hint && <span className="stat-hint">{hint}</span>}
    </div>
  );
}

/** Text that a person typed or that came from the database: never translated. */
export function Data({ children }: { children: ReactNode }) {
  return <span data-raw="">{children}</span>;
}

/** `raw` marks a title that is a name from the database. */
export function PageHead({ title, raw, sub, back, actions }: { title: string; raw?: boolean; sub?: ReactNode; back?: { to: string; label: string }; actions?: ReactNode }) {
  return (
    <header className="page-head">
      <div>
        {back && <Link to={back.to} className="back">{back.label}</Link>}
        <h1 data-raw={raw ? "" : undefined}>{title}</h1>
        {sub && <p className="muted">{sub}</p>}
      </div>
      {actions && <div className="row">{actions}</div>}
    </header>
  );
}

/** `page`: it is all that the page shows, so its title is the main heading. */
export function EmptyState({ title, text, children, page }: { title: string; text?: string; children?: ReactNode; page?: boolean }) {
  const Heading = page ? "h1" : "h3";
  return (
    <div className="empty">
      <Heading>{title}</Heading>
      {text && <p>{text}</p>}
      {children && <div className="row center">{children}</div>}
    </div>
  );
}

export function Loading() {
  return (
    <div className="loading" role="status">
      <span className="spinner" aria-hidden="true" />
      {t("Loading…")}
    </div>
  );
}

export function ErrorBox({ error, retry }: { error: unknown; retry?: () => void }) {
  if (!error) return null;
  // What could not be loaded because it is not this person's (or is gone) is a page of its own.
  if (error instanceof ApiError && (error.read || retry) && (error.status === 403 || error.status === 404)) {
    return (
      <EmptyState page title={error.status === 403 ? t("No permission") : t("Not found")} text={error.message}>
        <a className="btn primary" href={location.pathname.startsWith("/client-portal") ? "/client-portal" : "/"}>{t("Go to the start page")}</a>
      </EmptyState>
    );
  }
  const text = error instanceof ApiError ? error.message : t("Something went wrong. Please try again.");
  return (
    <div className="error-box" role="alert">
      <span data-raw={error instanceof ApiError ? "" : undefined}>{text}</span>
      {retry && <Button small onClick={retry}>{t("Try again")}</Button>}
    </div>
  );
}

export function Avatar({ name, src, size = 32 }: { name: string; src?: string | null; size?: number }) {
  const style: CSSProperties = { width: size, height: size, fontSize: size * 0.4 };
  if (src) return <img className="avatar" src={src} alt={name} style={style} />;
  const initials = name.split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0]?.toUpperCase()).join("");
  return <span className="avatar" style={style} role="img" aria-label={name} data-raw="">{initials}</span>;
}

/** Progress from 0 to 100. */
export function Progress({ value, label, tone = "info" }: { value: number; label: string; tone?: Tone }) {
  const v = Math.max(0, Math.min(100, value));
  return (
    <div className={cx("progress", tone)} role="progressbar" aria-label={label} aria-valuenow={Math.round(v)} aria-valuemin={0} aria-valuemax={100}>
      <span style={{ inlineSize: `${v}%` }} />
    </div>
  );
}

export function Money({ value, currency, rate }: { value: number | string | null | undefined; currency?: string; rate?: boolean }) {
  const settings = useSettings();
  // A price that the person may not see is missing from the reply.
  if (value === null || value === undefined) return <span className="muted">—</span>;
  const format = rate ? formatRate : formatMoney;
  return <span className="num" data-fmt="">{format(value, currency || settings.currency)}</span>;
}

/** Give seconds (durations) or hours (Dec4 numbers from the API). */
export function Hours({ seconds, hours }: { seconds?: number | null; hours?: number | string | null }) {
  const settings = useSettings();
  if (seconds === null || seconds === undefined) {
    if (hours === null || hours === undefined) return <span className="muted">—</span>;
    seconds = Math.round(Number(hours) * 3600);
  }
  return <span className="num" data-fmt="">{t("{hours} h", { hours: formatHours(seconds, settings.hours_format) })}</span>;
}

export function Num({ value, decimals }: { value: number | string; decimals?: number }) {
  return <span className="num" data-fmt="">{formatNumber(value, decimals)}</span>;
}

/** A date "YYYY-MM-DD" or an instant "…THH:MM:SSZ". */
export function DateText({ value, weekday }: { value: string | null | undefined; weekday?: boolean }) {
  const settings = useSettings();
  if (!value) return <span className="muted">—</span>;
  return (
    <time dateTime={value}>{value.includes("T") ? formatDateTime(value, settings) : formatDate(value, settings, weekday)}</time>
  );
}

export function Stack({ children, gap }: { children: ReactNode; gap?: "small" | "large" }) {
  return <div className={cx("stack", gap)}>{children}</div>;
}
export function Row({ children, between }: { children: ReactNode; between?: boolean }) {
  return <div className={cx("row", between && "between")}>{children}</div>;
}
/** Columns that fold to one on a narrow screen. `min` is the smallest width of a column in rem. */
export function Grid({ children, min = 14 }: { children: ReactNode; min?: number }) {
  return <div className="grid" style={{ "--min": `${min}rem` } as CSSProperties}>{children}</div>;
}
/** Label and value pairs. */
export function Facts({ items }: { items: [string, ReactNode][] }) {
  return (
    <dl className="facts">
      {items.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}
