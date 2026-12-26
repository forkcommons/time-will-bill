// Simple formatted text, stored as plain text with marks: **bold**, *italic*, "- " lists, [text](address).
// It is turned into React elements, never into HTML.
import { useRef, type ReactNode } from "react";
import { t } from "./t.ts";

const INLINE = /\*\*([^*]+)\*\*|\*([^*\n]+)\*|\[([^\]]+)\]\(((?:https?:\/\/|mailto:|\/)[^\s)]*)\)/g;

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  let from = 0;
  for (const m of text.matchAll(INLINE)) {
    out.push(text.slice(from, m.index));
    if (m[1]) out.push(<strong key={m.index}>{m[1]}</strong>);
    else if (m[2]) out.push(<em key={m.index}>{m[2]}</em>);
    else out.push(<a key={m.index} href={m[4]} rel="noreferrer noopener" target="_blank">{m[3]}</a>);
    from = m.index + m[0].length;
  }
  out.push(text.slice(from));
  return out;
}

export function RichText({ value }: { value: string | null | undefined }) {
  const blocks = (value ?? "").replace(/\r/g, "").split(/\n{2,}/).filter((b) => b.trim());
  return (
    <div className="richtext" data-raw="">
      {blocks.map((block, i) => {
        const lines = block.split("\n");
        if (lines.every((l) => /^\s*[-*] /.test(l))) {
          return <ul key={i}>{lines.map((l, j) => <li key={j}>{inline(l.replace(/^\s*[-*] /, ""))}</li>)}</ul>;
        }
        return <p key={i}>{lines.map((l, j) => <span key={j}>{j > 0 && <br />}{inline(l)}</span>)}</p>;
      })}
    </div>
  );
}

export function RichTextInput({ value, onChange, id, ...aria }: { value: string; onChange: (value: string) => void; id: string; "aria-invalid"?: boolean; "aria-describedby"?: string; required?: boolean }) {
  const area = useRef<HTMLTextAreaElement>(null);
  const wrap = (before: string, after: string) => {
    const el = area.current!;
    const { selectionStart: a, selectionEnd: b } = el;
    onChange(value.slice(0, a) + before + value.slice(a, b) + after + value.slice(b));
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(a + before.length, b + before.length);
    });
  };
  const list = () => {
    const el = area.current!;
    const start = value.lastIndexOf("\n", el.selectionStart - 1) + 1;
    const lines = value.slice(start, el.selectionEnd).split("\n").map((l) => `- ${l}`).join("\n");
    onChange(value.slice(0, start) + lines + value.slice(el.selectionEnd));
    el.focus();
  };
  return (
    <div className="rich-input">
      <div className="row toolbar" role="toolbar" aria-label={t("Formatting")}>
        <button type="button" className="btn quiet small" onClick={() => wrap("**", "**")}>{t("Bold")}</button>
        <button type="button" className="btn quiet small" onClick={() => wrap("*", "*")}>{t("Italic")}</button>
        <button type="button" className="btn quiet small" onClick={list}>{t("List")}</button>
        <button type="button" className="btn quiet small" onClick={() => wrap("[", "](https://)")}>{t("Link")}</button>
      </div>
      <textarea ref={area} id={id} rows={6} value={value} onChange={(e) => onChange(e.target.value)} {...aria} />
    </div>
  );
}
