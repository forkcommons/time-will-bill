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

/** Scopes custom CSS to `.portal-root`. Unbalanced or import-based CSS is dropped, never leaked. */
export function scopeCss(css: string | null | undefined): string {
  if (!css) return "";
  let text = css.replace(/\/\*[\s\S]*?\*\//g, "");
  text = text.replace(/@(import|charset|namespace)\b[^;]*;?/gi, "");
  let depth = 0;
  for (const ch of text) {
    if (ch === "{") depth += 1;
    else if (ch === "}") {
      depth -= 1;
      if (depth < 0) return "";
    }
  }
  if (depth !== 0) return "";
  text = text.trim();
  return text ? `@scope (.portal-root) {\n${text}\n}` : "";
}

const FORBIDDEN_TAGS = new Set([
  "SCRIPT", "NOSCRIPT", "IFRAME", "FRAME", "FRAMESET", "OBJECT", "EMBED", "APPLET",
  "BASE", "META", "LINK", "STYLE", "FORM", "INPUT", "BUTTON", "TEXTAREA", "SELECT", "OPTION",
]);
const URL_ATTRS = new Set(["href", "src", "xlink:href", "action", "formaction", "poster", "background", "data"]);

/** Header and footer HTML without scripts, forms or dangerous links. */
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
        if (
          name.startsWith("on") ||
          name === "srcdoc" ||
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
