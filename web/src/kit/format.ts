// Money, hours and dates by the settings of the person. No float arithmetic on amounts or durations.
import { language } from "./t.ts";

export interface FormatSettings {
  currency?: string;
  timezone?: string;
  /** YYYY-MM-DD, MM/DD/YYYY, DD/MM/YYYY or DD.MM.YYYY, as in the old program. */
  date_format?: string;
  time_format?: "24h" | "12h";
  /** 0 = Sunday, 1 = Monday, ... */
  week_start_day?: number;
  hours_format?: "decimal" | "hm";
}

const locale = () => (language() === "no" ? "nb" : language());

/** A Dec4 number from the API as an exact decimal text, so that Intl rounds half away from zero. */
const exact = (value: number | string) =>
  (typeof value === "number" ? value.toFixed(4) : value) as `${number}`;

export function formatMoney(value: number | string, currency = "EUR"): string {
  return new Intl.NumberFormat(locale(), { style: "currency", currency }).format(exact(value));
}

/** A rate: as many decimals as it has, at least the currency's and at most four. */
export function formatRate(value: number | string, currency = "EUR"): string {
  const base = new Intl.NumberFormat(locale(), { style: "currency", currency });
  const currencyDigits = base.resolvedOptions().maximumFractionDigits ?? 2;
  const text = exact(value);
  const frac = text.includes(".") ? text.split(".")[1]!.replace(/0+$/, "") : "";
  const digits = Math.max(currencyDigits, Math.min(4, frac.length));
  return new Intl.NumberFormat(locale(), {
    style: "currency",
    currency,
    minimumFractionDigits: digits,
    maximumFractionDigits: digits,
  }).format(text);
}

export function formatNumber(value: number | string, decimals?: number): string {
  const fixed = decimals === undefined ? {} : { minimumFractionDigits: decimals, maximumFractionDigits: decimals };
  return new Intl.NumberFormat(locale(), { maximumFractionDigits: 4, ...fixed }).format(exact(value));
}

/** "1:30", "1.5", "1,5" or "90m" to whole seconds; null if the text is not a duration. */
export function parseHours(text: string): number | null {
  const s = text.trim();
  let m = /^(\d{1,6}):([0-5]?\d)$/.exec(s);
  if (m) return Number(m[1]) * 3600 + Number(m[2]) * 60;
  m = /^(\d{1,6})\s*m(in)?$/i.exec(s);
  if (m) return Number(m[1]) * 60;
  m = /^(\d{0,6})(?:[.,](\d{0,4}))?\s*h?$/i.exec(s);
  if (!m || (!m[1] && !m[2])) return null;
  const tenThousandths = Number((m[2] ?? "").padEnd(4, "0"));
  return Number(m[1] || 0) * 3600 + Math.round((tenThousandths * 3600) / 10000);
}

/** Whole seconds as a Dec4 text of hours ("1.5"), rounded half-up. */
export function secondsToDecimal(seconds: number): string {
  const tenThousandths = Math.floor((Math.abs(seconds) * 10000 + 1800) / 3600);
  const frac = String(tenThousandths % 10000).padStart(4, "0").replace(/0+$/, "");
  return `${seconds < 0 ? "-" : ""}${Math.floor(tenThousandths / 10000)}${frac ? "." + frac : ""}`;
}

export function formatHours(seconds: number, style: "decimal" | "hm" = "decimal"): string {
  if (style === "hm") {
    const minutes = Math.round(Math.abs(seconds) / 60);
    return `${seconds < 0 ? "-" : ""}${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
  }
  return formatNumber(secondsToDecimal(seconds), 2);
}

function arrange(y: string, m: string, d: string, format: string): string {
  return format.replace("YYYY", y).replace("MM", m).replace("DD", d);
}

/** A date "YYYY-MM-DD". It is never turned into an instant, so no time zone can shift it. */
export function formatDate(date: string, settings: FormatSettings = {}, weekday = false): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})/.exec(date);
  if (!m) return date;
  const [, y = "", mo = "", d = ""] = m;
  const utc = new Date(Date.UTC(Number(y), Number(mo) - 1, Number(d)));
  const day = weekday ? new Intl.DateTimeFormat(locale(), { weekday: "short", timeZone: "UTC" }).format(utc) + " " : "";
  if (settings.date_format) return day + arrange(y, mo, d, settings.date_format);
  return day + new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeZone: "UTC" }).format(utc);
}

/** An instant "YYYY-MM-DDTHH:MM:SSZ" in the time zone of the person. */
export function formatDateTime(instant: string, settings: FormatSettings = {}): string {
  const when = new Date(instant);
  if (Number.isNaN(when.getTime())) return instant;
  const timeZone = settings.timezone || undefined;
  const iso = new Intl.DateTimeFormat("en-CA", { timeZone, year: "numeric", month: "2-digit", day: "2-digit" }).format(when);
  const time = new Intl.DateTimeFormat(locale(), {
    timeZone, hour: "2-digit", minute: "2-digit", hourCycle: settings.time_format === "12h" ? "h12" : "h23",
  }).format(when);
  return `${formatDate(iso, settings)} ${time}`;
}

// Date arithmetic on "YYYY-MM-DD" texts.
const toUtc = (date: string) => Date.parse(`${date.slice(0, 10)}T00:00:00Z`);
const fromUtc = (ms: number) => new Date(ms).toISOString().slice(0, 10);
export const addDays = (date: string, days: number) => fromUtc(toUtc(date) + days * 86400000);
export const weekdayOf = (date: string) => new Date(toUtc(date)).getUTCDay();
export const startOfWeek = (date: string, weekStartDay = 1) => addDays(date, -((weekdayOf(date) - weekStartDay + 7) % 7));
export function today(timezone?: string): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: timezone || undefined, year: "numeric", month: "2-digit", day: "2-digit" }).format(new Date());
}
