// Formatted text. The old program stores Markdown (and, in some old records, HTML). Both are turned
// into React elements from a list of allowed parts; nothing is ever put into the page as HTML.
import { createElement, useRef, type ReactNode } from "react";
import { t } from "./t.ts";

const SAFE_LINK = /^(https?:\/\/|mailto:|\/(?!\/)|#)/i;
const SAFE_PICTURE = /^\/(?!\/)/;

const INLINE = /\\([\\`*_{}[\]()#+\-.!>~|])|`([^`]+)`|!\[([^\]]*)\]\(([^\s)]+)[^)]*\)|\[([^\]]+)\]\(([^\s)]+)[^)]*\)|\*\*(.+?)\*\*|__(.+?)__|~~(.+?)~~|\*([^*\n]+)\*|(?<![\w])_([^_\n]+)_(?![\w])|(https?:\/\/[^\s<>()]+[^\s<>().,;:!?])/g;

const link = (key: number, href: string, children: ReactNode) =>
  SAFE_LINK.test(href) ? <a key={key} href={href} rel="noreferrer noopener" target="_blank">{children}</a> : <span key={key}>{children}</span>;

/** Pictures of other servers are not loaded; their description is shown. */
const picture = (key: number, src: string, alt: string) =>
  SAFE_PICTURE.test(src) ? <img key={key} src={src} alt={alt} /> : <span key={key}>{alt}</span>;

function inline(text: string): ReactNode[] {
  const out: ReactNode[] = [];
  let from = 0;
  for (const m of text.matchAll(INLINE)) {
    const [all, escaped, code, alt, src, label, href, bold, bold2, struck, italic, italic2, bare] = m;
    const key = m.index;
    out.push(text.slice(from, key));
    if (escaped) out.push(escaped);
    else if (code) out.push(<code key={key}>{code}</code>);
    else if (src) out.push(picture(key, src, alt ?? ""));
    else if (href) out.push(link(key, href, inline(label!)));
    else if (bold || bold2) out.push(<strong key={key}>{inline((bold || bold2)!)}</strong>);
    else if (struck) out.push(<del key={key}>{inline(struck)}</del>);
    else if (italic || italic2) out.push(<em key={key}>{inline((italic || italic2)!)}</em>);
    else out.push(link(key, bare!, bare));
    from = key + all.length;
  }
  out.push(text.slice(from));
  return out;
}

const ITEM = /^(\s*)([-*+]|\d+[.)]) +(.*)$/;
const RULE = /^ {0,3}([-*_])( *\1){2,} *$/;
const HEADING = /^(#{1,6}) +(.*?)#*$/;
const cells = (line: string) => line.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
const startsBlock = (line: string) => !line.trim() || ITEM.test(line) || HEADING.test(line) || RULE.test(line) || /^ *(>|```)/.test(line);

/** A list and the lists inside it, from line `at`. */
function list(lines: string[], at: number): [ReactNode, number] {
  const first = ITEM.exec(lines[at]!)!;
  const depth = first[1]!.length;
  const ordered = /\d/.test(first[2]!);
  const items: { text: string[]; inner: ReactNode[] }[] = [];
  let i = at;
  while (i < lines.length) {
    const m = ITEM.exec(lines[i]!);
    if (m && m[1]!.length === depth && /\d/.test(m[2]!) === ordered) {
      items.push({ text: [m[3]!], inner: [] });
      i++;
    } else if (m && m[1]!.length > depth) {
      const [inner, next] = list(lines, i);
      items[items.length - 1]!.inner.push(inner);
      i = next;
    } else if (!m && /^\s+\S/.test(lines[i]!)) {
      items[items.length - 1]!.text.push(lines[i]!.trim());
      i++;
    } else if (!lines[i]!.trim() && ITEM.test(lines[i + 1] ?? "")) i++;
    else break;
  }
  const children = items.map((item, n) => {
    const task = /^\[([ xX])\] +/.exec(item.text[0]!);
    if (task) item.text[0] = item.text[0]!.slice(task[0].length);
    return (
      <li key={n}>
        {task && <input type="checkbox" checked={task[1] !== " "} disabled aria-label={item.text[0]} />}
        {inline(item.text.join(" "))}
        {item.inner}
      </li>
    );
  });
  const start = ordered ? Number.parseInt(first[2]!, 10) : undefined;
  return [ordered ? <ol key={at} start={start}>{children}</ol> : <ul key={at}>{children}</ul>, i];
}

function blocks(lines: string[]): ReactNode[] {
  const out: ReactNode[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i]!;
    const heading = HEADING.exec(line);
    if (!line.trim()) i++;
    else if (/^ *```/.test(line)) {
      let end = i + 1;
      while (end < lines.length && !/^ *```/.test(lines[end]!)) end++;
      out.push(<pre key={i} tabIndex={0}><code>{lines.slice(i + 1, end).join("\n")}</code></pre>);
      i = end + 1;
    } else if (heading) {
      // The page has its own main heading, so a heading in a text starts two levels down.
      out.push(createElement(`h${Math.min(heading[1]!.length + 2, 6)}`, { key: i }, inline(heading[2]!.trim())));
      i++;
    } else if (RULE.test(line)) {
      out.push(<hr key={i} />);
      i++;
    } else if (/^ *>/.test(line)) {
      let end = i;
      while (end < lines.length && /^ *>/.test(lines[end]!)) end++;
      out.push(<blockquote key={i}>{blocks(lines.slice(i, end).map((l) => l.replace(/^ *> ?/, "")))}</blockquote>);
      i = end;
    } else if (ITEM.test(line)) {
      const [node, next] = list(lines, i);
      out.push(node);
      i = next;
    } else if (line.includes("|") && /^[\s|:-]*-[\s|:-]*$/.test(lines[i + 1] ?? "")) {
      let end = i + 2;
      while (end < lines.length && lines[end]!.includes("|")) end++;
      out.push(
        <div key={i} className="table-wrap">
          <table>
            <thead><tr>{cells(line).map((c, n) => <th key={n}>{inline(c)}</th>)}</tr></thead>
            <tbody>{lines.slice(i + 2, end).map((row, r) => <tr key={r}>{cells(row).map((c, n) => <td key={n}>{inline(c)}</td>)}</tr>)}</tbody>
          </table>
        </div>,
      );
      i = end;
    } else {
      let end = i + 1;
      while (end < lines.length && !startsBlock(lines[end]!)) end++;
      out.push(<p key={i}>{lines.slice(i, end).map((l, n) => <span key={n}>{n > 0 && <br />}{inline(l.replace(/\\$| +$/, ""))}</span>)}</p>);
      i = end;
    }
  }
  return out;
}

const TAGS = new Set("p pre code h1 h2 h3 h4 h5 h6 table thead tbody tr th td hr br ul ol li strong em b i u s strike blockquote a div span sub sup del ins mark small big img".split(" "));
const DROPPED = new Set(["script", "style", "iframe", "object", "template", "noscript"]);

function fromHtml(node: Node, key: number): ReactNode {
  if (node.nodeType === Node.TEXT_NODE) return node.textContent;
  if (!(node instanceof Element)) return null;
  const tag = node.localName;
  if (DROPPED.has(tag)) return null;
  const inside = [...node.childNodes].map(fromHtml);
  if (!TAGS.has(tag)) return inside;
  if (tag === "a") return link(key, node.getAttribute("href") ?? "", inside);
  if (tag === "img") return picture(key, node.getAttribute("src") ?? "", node.getAttribute("alt") ?? "");
  if (tag === "br" || tag === "hr") return createElement(tag, { key });
  const heading = /^h([1-6])$/.exec(tag);
  // Spaces between rows are not allowed inside a table.
  const children = /^(table|thead|tbody|tr)$/.test(tag) ? inside.filter((c) => typeof c !== "string" || c.trim()) : inside;
  return createElement(heading ? `h${Math.min(Number(heading[1]) + 2, 6)}` : tag, { key }, ...children);
}

export function RichText({ value }: { value: string | null | undefined }) {
  const text = (value ?? "").replace(/\r/g, "");
  // The same test as the old program: does it start with a tag?
  const content = /^\s*<[a-z]/i.test(text)
    ? [...new DOMParser().parseFromString(text, "text/html").body.childNodes].map(fromHtml)
    : blocks(text.split("\n"));
  return (
    <div className="richtext" data-raw="">
      {content}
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
  const bullets = () => {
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
        <button type="button" className="btn quiet small" onClick={bullets}>{t("List")}</button>
        <button type="button" className="btn quiet small" onClick={() => wrap("[", "](https://)")}>{t("Link")}</button>
      </div>
      <textarea ref={area} id={id} rows={6} value={value} onChange={(e) => onChange(e.target.value)} {...aria} />
    </div>
  );
}
