// Own SVG charts. Each has its numbers as a table for screen readers (and behind "Show as table").
import { useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { formatNumber } from "./format.ts";
import { t } from "./t.ts";

export interface ChartProps {
  /** Says what the chart shows; already translated. */
  label: string;
  /** Names along the axis (already translated, or names from the database). */
  categories: string[];
  series: { name: string; values: number[] }[];
  format?: (value: number) => string;
}

const plain = (value: number) => formatNumber(value, undefined);
const color = (i: number) => `var(--c${(i % 8) + 1})`;

function Frame({ label, categories, series, format = plain, legend, children }: ChartProps & { legend: string[]; children: ReactNode }) {
  const [table, setTable] = useState(false);
  return (
    <figure className="chart" data-fmt="">
      {legend.length > 1 && (
        <ul className="legend">
          {legend.map((name, i) => (
            <li key={name}>
              <span style={{ background: color(i) }} aria-hidden="true" />
              {name}
            </li>
          ))}
        </ul>
      )}
      {children}
      <div className={table ? "table-wrap" : "sr-only"}>
        <table>
          <caption>{label}</caption>
          <thead>
            <tr>
              <td />
              {series.map((s) => <th key={s.name} scope="col">{s.name}</th>)}
            </tr>
          </thead>
          <tbody>
            {categories.map((category, i) => (
              <tr key={category}>
                <th scope="row">{category}</th>
                {series.map((s) => <td key={s.name} className="end">{format(s.values[i] ?? 0)}</td>)}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <button type="button" className="link-btn" onClick={() => setTable(!table)}>
        {table ? t("Hide table") : t("Show as table")}
      </button>
    </figure>
  );
}

/** A round step for the scale, so that the lines have easy numbers. */
export function niceMax(max: number): number {
  if (max <= 0) return 1;
  const power = 10 ** Math.floor(Math.log10(max));
  return ([1, 2, 2.5, 5, 10].find((m) => m * power >= max) ?? 10) * power;
}

const H = 240;

/** The width in pixels, so that the letters of the chart keep their size. */
function useWidth(): [RefObject<SVGSVGElement | null>, number] {
  const ref = useRef<SVGSVGElement>(null);
  const [width, setWidth] = useState(600);
  useEffect(() => {
    const box = ref.current?.parentElement;
    if (!box || typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(([entry]) => entry && entry.contentRect.width > 0 && setWidth(Math.round(entry.contentRect.width)));
    watch.observe(box);
    return () => watch.disconnect();
  }, []);
  return [ref, width];
}
const LEFT = 46;
const BOTTOM = 22;

function Axes({ W, max, min, categories, format, x }: { W: number; max: number; min: number; categories: string[]; format: (v: number) => string; x: (i: number) => number }) {
  const every = Math.ceil(categories.length / Math.max(1, Math.floor((W - LEFT) / 55)));
  return (
    <g>
      {[0, 0.5, 1].map((f) => {
        const y = 8 + (1 - f) * (H - BOTTOM - 8);
        return (
          <g key={f}>
            <line x1={LEFT} x2={W} y1={y} y2={y} className="gridline" />
            <text x={LEFT - 6} y={y + 4} textAnchor="end">{format(min + f * (max - min))}</text>
          </g>
        );
      })}
      {categories.map((c, i) => i % every === 0 && <text key={c} x={x(i)} y={H - 6} textAnchor="middle">{c}</text>)}
    </g>
  );
}

export function BarChart(props: ChartProps) {
  const [ref, W] = useWidth();
  const { categories, series, format = plain, label } = props;
  const values = series.flatMap((s) => s.values);
  const max = niceMax(Math.max(0, ...values));
  const min = Math.min(0, ...values) && -niceMax(-Math.min(...values));
  const slot = (W - LEFT) / Math.max(categories.length, 1);
  const bar = Math.min(40, (slot * 0.7) / series.length);
  const y = (v: number) => 8 + (1 - (v - min) / (max - min)) * (H - BOTTOM - 8);
  return (
    <Frame {...props} legend={series.map((s) => s.name)}>
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={label}>
        <Axes W={W} max={max} min={min} categories={categories} format={format} x={(i) => LEFT + slot * (i + 0.5)} />
        {series.map((s, j) =>
          s.values.map((v, i) => (
            <rect key={`${j}-${i}`} className="mark" x={LEFT + slot * i + (slot - bar * series.length) / 2 + bar * j} y={Math.min(y(v), y(0))} width={Math.max(bar - 2, 1)} height={Math.abs(y(v) - y(0))} rx={Math.min(3, bar / 4)} fill={color(j)}>
              <title>{`${categories[i]} · ${s.name}: ${format(v)}`}</title>
            </rect>
          )),
        )}
      </svg>
    </Frame>
  );
}

export function LineChart(props: ChartProps) {
  const [ref, W] = useWidth();
  const { categories, series, format = plain, label } = props;
  const values = series.flatMap((s) => s.values);
  const max = niceMax(Math.max(0, ...values));
  const min = Math.min(0, ...values) && -niceMax(-Math.min(...values));
  const step = (W - LEFT - 24) / Math.max(categories.length - 1, 1);
  const x = (i: number) => LEFT + 12 + step * i;
  const y = (v: number) => 8 + (1 - (v - min) / (max - min)) * (H - BOTTOM - 8);
  return (
    <Frame {...props} legend={series.map((s) => s.name)}>
      <svg ref={ref} viewBox={`0 0 ${W} ${H}`} role="img" aria-label={label}>
        <Axes W={W} max={max} min={min} categories={categories} format={format} x={x} />
        {series.map((s, j) => (
          <g key={s.name}>
            <polyline fill="none" stroke={color(j)} strokeWidth="2" points={s.values.map((v, i) => `${x(i)},${y(v)}`).join(" ")} />
            {s.values.map((v, i) => (
              <circle key={i} className="mark" cx={x(i)} cy={y(v)} r="4" fill={color(j)}>
                <title>{`${categories[i]} · ${s.name}: ${format(v)}`}</title>
              </circle>
            ))}
          </g>
        ))}
      </svg>
    </Frame>
  );
}

/** Parts of a whole. Only the first series is used; more than 8 parts are put together. */
export function PieChart(props: ChartProps) {
  const { categories, series, format = plain, label } = props;
  let parts = categories.map((name, i) => ({ name, value: Math.max(0, series[0]?.values[i] ?? 0) }));
  if (parts.length > 8) {
    const rest = parts.slice(7).reduce((sum, p) => sum + p.value, 0);
    parts = [...parts.slice(0, 7), { name: t("Other"), value: rest }];
  }
  const total = parts.reduce((sum, p) => sum + p.value, 0);
  let turn = 0;
  const point = (f: number, r: number) => `${100 + r * Math.sin(2 * Math.PI * f)},${100 - r * Math.cos(2 * Math.PI * f)}`;
  return (
    <Frame {...props} legend={parts.map((p) => p.name)}>
      <svg viewBox="0 0 200 200" className="pie" role="img" aria-label={label}>
        {total > 0 && parts.map((part, i) => {
          const from = turn;
          const share = Math.min(part.value / total, 0.99999);
          turn += share;
          const large = share > 0.5 ? 1 : 0;
          return (
            <path key={part.name} className="mark slice" fill={color(i)} d={`M${point(from, 96)}A96,96 0 ${large} 1 ${point(from + share, 96)}L${point(from + share, 52)}A52,52 0 ${large} 0 ${point(from, 52)}Z`}>
              <title>{`${part.name}: ${format(part.value)}`}</title>
            </path>
          );
        })}
      </svg>
    </Frame>
  );
}

/** One square per category (column) and series (row); darker means more. */
export function HeatMap(props: ChartProps) {
  const [ref, W] = useWidth();
  const { categories, series, format = plain, label } = props;
  const max = Math.max(0, ...series.flatMap((s) => s.values)) || 1;
  const left = 90;
  const cell = (W - left) / Math.max(categories.length, 1);
  const size = Math.min(cell, 34);
  const height = series.length * size + BOTTOM;
  const every = Math.ceil(categories.length / Math.max(1, Math.floor((W - left) / 40)));
  return (
    <Frame {...props} legend={[]}>
      <svg ref={ref} viewBox={`0 0 ${W} ${height}`} role="img" aria-label={label}>
        {series.map((s, j) => (
          <g key={s.name}>
            <text x={left - 8} y={j * size + size / 2 + 4} textAnchor="end">{s.name}</text>
            {s.values.map((v, i) => (
              <rect key={i} className="mark" x={left + i * cell + 1} y={j * size + 1} width={Math.max(cell - 2, 1)} height={size - 2} rx="3" style={{ fill: `color-mix(in oklab, var(--heat) ${Math.round((Math.max(v, 0) / max) * 100)}%, var(--sunken))` }}>
                <title>{`${s.name} · ${categories[i]}: ${format(v)}`}</title>
              </rect>
            ))}
          </g>
        ))}
        {categories.map((c, i) => i % every === 0 && <text key={c} x={left + i * cell + cell / 2} y={height - 6} textAnchor="middle">{c}</text>)}
      </svg>
    </Frame>
  );
}
