// The look of a client portal: the customization colours, fonts, header, footer and custom CSS.
// Scripts never run and custom CSS can only reach elements inside `.portal-root`.

export interface PortalLook {
  primary_color?: string | null;
  secondary_color?: string | null;
  accent_color?: string | null;
  font_family?: string | null;
  heading_font?: string | null;
  custom_css?: string | null;
  custom_header_html?: string | null;
  custom_footer_html?: string | null;
}

const COLOR = /^#[0-9a-fA-F]{3,8}$/;
const FONT = /^[A-Za-z0-9 ,._'-]{1,100}$/;

function safeColor(value: string | null | undefined): string | null {
  const text = (value ?? "").trim();
  return COLOR.test(text) ? text : null;
}

function safeFont(value: string | null | undefined): string | null {
  const text = (value ?? "").trim();
  return FONT.test(text) ? text : null;
}

const CSS_VAR = /^--portal-[a-z-]+$/;

/** Reads the `--portal-*` variables the program sends. Anything else is dropped. */
export function parseCssVariables(text: string | null | undefined): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of (text ?? "").split(/[;\n]/)) {
    const at = part.indexOf(":");
    if (at < 0) continue;
    const name = part.slice(0, at).trim();
    const value = part.slice(at + 1).trim().replace(/;$/, "");
    if (!CSS_VAR.test(name) || !value) continue;
    if (name.endsWith("color") ? !COLOR.test(value) : !FONT.test(value)) continue;
    out[name] = value;
  }
  return out;
}

/** The style of the portal wrapper: the portal variables and the kit's colour and font names. */
export function portalStyle(cssVariables: string | null | undefined, look?: PortalLook | null): Record<string, string> {
  const vars = parseCssVariables(cssVariables);
  const put = (name: string, value: string | null) => {
    if (value && !(name in vars)) vars[name] = value;
  };
  put("--portal-primary-color", safeColor(look?.primary_color));
  put("--portal-secondary-color", safeColor(look?.secondary_color));
  put("--portal-accent-color", safeColor(look?.accent_color));
  put("--portal-font-family", safeFont(look?.font_family));
  put("--portal-heading-font", safeFont(look?.heading_font));
  const style: Record<string, string> = { ...vars };
  // The colours stay under the portal names: in the dark theme the kit keeps its readable accent.
  if (vars["--portal-font-family"]) style["--body"] = vars["--portal-font-family"];
  if (vars["--portal-heading-font"]) style["--display"] = vars["--portal-heading-font"];
  return style;
}

/** An address on this program, or a picture or font written into the text itself. */
function isLocal(address: string): boolean {
  const text = address.toLowerCase().replace(/[\u0000-\u0020]+/g, "");
  if (
    text.startsWith("data:image/") ||
    text.startsWith("data:font/") ||
    text.startsWith("data:application/font") ||
    text.startsWith("data:application/vnd.ms-fontobject") ||
    text.startsWith("data:application/x-font")
  ) {
    return true;
  }
  return !/^[a-z][a-z0-9+.-]*:/.test(text) && !text.startsWith("//") && !text.includes("\\");
}

// A string in quotes, on one line, without braces.
const STRING = /^(?:"[^"{}\r\n\f]*"|'[^'{}\r\n\f]*')/;
const DROPPED_RULE = /^@(import|charset|namespace)\b(?:"[^"{}\r\n]*"|'[^'{}\r\n]*'|[^;{}"'])*;?/i;
const URL_CALL = /^url\(\s*(?:"([^"{}\r\n\f]*)"|'([^'{}\r\n\f]*)'|([^\s"'(){}]*))\s*\)/i;
/** These take addresses as plain strings. */
const OTHER_PICTURES = /^(image-set|image|cross-fade|element|src)\(/i;
const POSITION = /(?<![\w.#-])position\s*:\s*([^;{}]*)/gi;
const ALLOWED_POSITION = /^(?:static|relative|absolute|sticky)\s*(?:!\s*important)?\s*$/i;
const ALLOWED_AT_RULE = /^@(?:media|font-face|keyframes|-(?:webkit|moz)-keyframes)(?![\w-])/i;
const AT_KEYWORD = /^@[A-Za-z-][\w-]*/;

/** Why a piece of custom CSS cannot be used. `part` is the rule or value that was refused. */
export type CssProblemCode =
  | "escape"
  | "comment"
  | "string"
  | "brace-open"
  | "brace-close"
  | "at-rule"
  | "at-rule-dropped"
  | "position"
  | "picture"
  | "address";

export interface CssProblem {
  /** 1-based line in the custom CSS text. */
  line: number;
  code: CssProblemCode;
  part?: string;
}

function lineAt(text: string, index: number): number {
  let line = 1;
  const end = Math.min(index, text.length);
  for (let i = 0; i < end; i++) if (text[i] === "\n") line++;
  return line;
}

/**
 * Reads the CSS once, with its comments and strings. Returns it without comments, and the
 * problems found. `css` is empty when the text is not simple: escapes, braces in strings,
 * open comments or strings, unbalanced braces, addresses outside this program, `position` that
 * could be fixed, or `@` rules other than media, font-face and keyframes.
 */
function parseCss(css: string): { css: string; problems: CssProblem[] } {
  const problems: CssProblem[] = [];
  const failed = (problem: CssProblem) => ({ css: "", problems: [problem] });
  if (css.includes("\\")) {
    return failed({ line: lineAt(css, css.indexOf("\\")), code: "escape" });
  }
  let out = "";
  let bare = ""; // the same without the content of strings
  const open: number[] = [];
  let i = 0;
  while (i < css.length) {
    const ch = css[i]!;
    const rest = css.slice(i);
    const line = lineAt(css, i);
    let take = ch;
    let shown = ch;
    if (rest.startsWith("/*")) {
      const end = css.indexOf("*/", i + 2);
      if (end < 0) return failed({ line, code: "comment" });
      const chunk = css.slice(i, end + 2);
      const newlines = (chunk.match(/\n/g) ?? []).length;
      const filler = "\n".repeat(newlines) + " ".repeat(chunk.length - newlines);
      out += filler;
      bare += filler;
      i = end + 2;
      continue;
    }
    if (ch === '"' || ch === "'") {
      const found = STRING.exec(rest);
      if (!found) return failed({ line, code: "string" });
      take = found[0];
      shown = '""';
    } else if (ch === "@") {
      const dropped = DROPPED_RULE.exec(rest);
      if (dropped) {
        const keyword = AT_KEYWORD.exec(rest)?.[0] ?? "@";
        problems.push({ line, code: "at-rule-dropped", part: keyword });
        const newlines = (dropped[0].match(/\n/g) ?? []).length;
        // A space, so that the text on both sides never joins into a new word.
        const filler = " " + "\n".repeat(newlines);
        out += filler;
        bare += filler;
        i += dropped[0].length;
        continue;
      }
      if (!ALLOWED_AT_RULE.test(rest)) {
        const keyword = AT_KEYWORD.exec(rest)?.[0] ?? "@";
        return failed({ line, code: "at-rule", part: keyword });
      }
    } else if (OTHER_PICTURES.test(rest)) {
      const call = OTHER_PICTURES.exec(rest)?.[0] ?? "";
      return failed({ line, code: "picture", part: call.replace(/\($/, "()") });
    } else if (/^url\(/i.test(rest)) {
      const found = URL_CALL.exec(rest);
      const address = found?.[1] ?? found?.[2] ?? found?.[3] ?? "";
      if (!found || !isLocal(address)) return failed({ line, code: "address" });
      take = found[0];
      shown = "url()";
    } else if (ch === "{") {
      open.push(line);
    } else if (ch === "}") {
      if (open.length === 0) return failed({ line, code: "brace-close" });
      open.pop();
    }
    out += take;
    bare += shown;
    i += take.length;
  }
  if (open.length > 0) {
    return failed({ line: open[open.length - 1]!, code: "brace-open" });
  }
  for (const match of bare.matchAll(POSITION)) {
    if (!ALLOWED_POSITION.test(match[1]!.trim())) {
      return failed({
        line: lineAt(bare, match.index ?? 0),
        code: "position",
        part: match[1]!.trim(),
      });
    }
  }
  return { css: out, problems };
}

/** Scopes custom CSS to `.portal-root`. CSS that is not simple is dropped whole, never leaked. */
export function scopeCss(css: string | null | undefined): string {
  if (!css) return "";
  const text = parseCss(css).css.trim();
  return text ? `@scope (.portal-root) {\n${text}\n}` : "";
}

/**
 * What is not allowed in the custom CSS, each with its line: the settings page shows these so
 * that a saved look or a new one says why the portal does not use it.
 */
export function cssProblems(css: string | null | undefined): CssProblem[] {
  if (!css) return [];
  return parseCss(css).problems;
}

const FORBIDDEN_TAGS = new Set([
  "SCRIPT", "NOSCRIPT", "IFRAME", "FRAME", "FRAMESET", "OBJECT", "EMBED", "APPLET",
  "BASE", "META", "LINK", "STYLE", "TEMPLATE", "FORM", "INPUT", "BUTTON", "TEXTAREA", "SELECT", "OPTION",
]);
const URL_ATTRS = new Set(["href", "src", "xlink:href", "action", "formaction", "poster", "background", "data"]);

/** Header and footer HTML without scripts, forms, dangerous links, outside pictures or overlays. */
export function sanitizeHtml(html: string | null | undefined): string {
  if (!html) return "";
  if (typeof DOMParser === "undefined") return "";
  const doc = new DOMParser().parseFromString(html, "text/html");
  const clean = (parent: Element) => {
    for (const child of Array.from(parent.children)) {
      if (FORBIDDEN_TAGS.has(child.tagName.toUpperCase())) {
        child.remove();
        continue;
      }
      for (const attr of Array.from(child.attributes)) {
        const name = attr.name.toLowerCase();
        const compact = attr.value.trim().toLowerCase().replace(/[\u0000-\u0020]+/g, "");
        // A link may lead anywhere; everything that is loaded stays on this program.
        const loads = name !== "href" || !["A", "AREA"].includes(child.tagName.toUpperCase());
        if (
          name.startsWith("on") ||
          name === "srcdoc" ||
          name === "srcset" ||
          // The attribute is written back as typed, so nothing that could read differently (`@`, comment).
          (name === "style" && (/[{}@]|\/\*/.test(attr.value) || !scopeCss(`a{${attr.value}}`))) ||
          (URL_ATTRS.has(name) && loads && !isLocal(attr.value)) ||
          (URL_ATTRS.has(name) &&
            (compact.startsWith("javascript:") || compact.startsWith("vbscript:") || compact.startsWith("data:text/html")))
        ) {
          child.removeAttribute(attr.name);
        }
      }
      clean(child);
    }
  };
  clean(doc.body);
  return doc.body.innerHTML;
}
