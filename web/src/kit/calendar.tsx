// Calendar grid parts: a month, and a week or day with hours. Dates are "YYYY-MM-DD".
import type { ReactNode } from "react";
import { addDays, formatDate, startOfWeek, today } from "./format.ts";
import { useSettings } from "./me.ts";
import { language, t } from "./t.ts";
import { Button, cx } from "./ui.tsx";

const name = (date: string, options: Intl.DateTimeFormatOptions) =>
  new Intl.DateTimeFormat(language() === "no" ? "nb" : language(), { ...options, timeZone: "UTC" }).format(new Date(`${date}T00:00:00Z`));

/** Title with previous, today and next. */
export function CalendarNav({ title, onPrevious, onNext, onToday }: { title: string; onPrevious: () => void; onNext: () => void; onToday: () => void }) {
  return (
    <div className="row between cal-nav">
      <h2 aria-live="polite" data-fmt="">{title}</h2>
      <span className="row">
        <Button small onClick={onPrevious}>{t("Previous")}</Button>
        <Button small onClick={onToday}>{t("Today")}</Button>
        <Button small onClick={onNext}>{t("Next")}</Button>
      </span>
    </div>
  );
}

export const monthTitle = (month: string) => name(`${month.slice(0, 7)}-01`, { month: "long", year: "numeric" });
export function addMonths(month: string, count: number): string {
  const [y = 0, m = 1] = month.split("-").map(Number);
  return new Date(Date.UTC(y, m - 1 + count, 1)).toISOString().slice(0, 10);
}

/** A month. `day` gives what stands in a day; `onPick` makes the day number a button. */
export function MonthGrid({ month, day, onPick }: { month: string; day: (date: string) => ReactNode; onPick?: (date: string) => void }) {
  const settings = useSettings();
  const first = `${month.slice(0, 7)}-01`;
  const start = startOfWeek(first, settings.week_start_day ?? 1);
  const end = addDays(addMonths(first, 1), -1);
  const weeks: string[][] = [];
  for (let d = start; d <= end; d = addDays(d, 7)) weeks.push(Array.from({ length: 7 }, (_, i) => addDays(d, i)));
  const now = today(settings.timezone);
  return (
    <table className="month">
      <caption className="sr-only" data-fmt="">{monthTitle(first)}</caption>
      <thead>
        <tr>{weeks[0]!.map((d) => <th key={d} scope="col" data-fmt="">{name(d, { weekday: "short" })}</th>)}</tr>
      </thead>
      <tbody>
        {weeks.map((week) => (
          <tr key={week[0]}>
            {week.map((d) => (
              <td key={d} className={cx(d.slice(0, 7) !== first.slice(0, 7) && "outside", d === now && "today")}>
                {onPick ? (
                  <button type="button" className="day-number" onClick={() => onPick(d)} aria-label={`${Number(d.slice(8))}, ${formatDate(d, settings, true)}`} data-fmt="">{Number(d.slice(8))}</button>
                ) : (
                  <span className="day-number" data-fmt="">{Number(d.slice(8))}</span>
                )}
                {day(d)}
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

export interface GridBlock {
  id: string | number;
  date: string;
  /** Minutes from midnight. */
  start: number;
  end: number;
  label: ReactNode;
  onClick?: () => void;
}

/** A week or a few days with hours. Blocks that overlap stand side by side. */
export function TimeGrid({ days, blocks, fromHour = 0, toHour = 24, onSlot }: { days: string[]; blocks: GridBlock[]; fromHour?: number; toHour?: number; onSlot?: (date: string, minute: number) => void }) {
  const settings = useSettings();
  const hours = Array.from({ length: toHour - fromHour }, (_, i) => fromHour + i);
  const span = (toHour - fromHour) * 60;
  const pct = (minute: number) => (Math.max(0, Math.min(span, minute - fromHour * 60)) / span) * 100;
  const hourLabel = (h: number) => (settings.time_format === "12h" ? `${h % 12 || 12} ${h < 12 ? "AM" : "PM"}` : `${String(h).padStart(2, "0")}:00`);
  return (
    <div className="timegrid-scroll" tabIndex={0} role="group" aria-label={t("Calendar")}>
      <div className="timegrid" style={{ gridTemplateColumns: `3.5rem repeat(${days.length}, minmax(5.5rem, 1fr))` }}>
        <span />
        {days.map((d) => <span key={d} className={cx("timegrid-head", d === today(settings.timezone) && "today")} data-fmt="">{name(d, { weekday: "short", day: "numeric" })}</span>)}
        <div className="timegrid-hours" data-fmt="">
          {hours.map((h) => <span key={h}>{hourLabel(h)}</span>)}
        </div>
        {days.map((d) => {
          const mine = blocks.filter((b) => b.date === d).sort((a, b) => a.start - b.start);
          const lanes: number[] = [];
          const placed = mine.map((block) => {
            let lane = lanes.findIndex((end) => end <= block.start);
            if (lane < 0) lane = lanes.length;
            lanes[lane] = block.end;
            return { block, lane };
          });
          return (
            <div key={d} className="timegrid-day" style={{ blockSize: `${hours.length * 2.75}rem` }}>
              {onSlot && hours.map((h) => (
                <button key={h} type="button" className="slot" style={{ insetBlockStart: `${pct(h * 60)}%`, blockSize: `${100 / hours.length}%` }} aria-label={`${formatDate(d, settings, true)} ${hourLabel(h)}`} data-fmt="" onClick={() => onSlot(d, h * 60)} />
              ))}
              {placed.map(({ block, lane }) => (
                <button key={block.id} type="button" className="block" onClick={block.onClick} style={{ insetBlockStart: `${pct(block.start)}%`, blockSize: `${Math.max(pct(block.end) - pct(block.start), 2)}%`, insetInlineStart: `${(lane / lanes.length) * 100}%`, inlineSize: `${100 / lanes.length}%` }}>
                  {block.label}
                </button>
              ))}
            </div>
          );
        })}
      </div>
    </div>
  );
}
