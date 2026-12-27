// Review 9, the own look of the office: custom CSS and header or footer HTML.
import { expect, it } from "vitest";
import { cssProblems, sanitizeHtml, scopeCss } from "./brand.ts";

const wrapped = (css: string) => `@scope (.portal-root) {\n${css}\n}`;

it("refuses CSS that could leave the portal wrapper", () => {
  expect(scopeCss(`.a { content: "{" } } .x { position: fixed; inset: 0; z-index: 99999; }`)).toBe("");
  expect(scopeCss(`.a { content: "}" }`)).toBe("");
  expect(scopeCss(`.a { content: "/*" } } .x { color: red } /* " */`)).toBe("");
  expect(scopeCss(`.a { content: "x\n} } .x { color: red }`)).toBe("");
  expect(scopeCss(`.a { color: red } /* open`)).toBe("");
});

it("refuses addresses outside, fixed positions and @ rules other than media", () => {
  for (const css of [
    `.a { background-image: url('https://example.test/pixel.png'); }`,
    `.a { background: URL(//example.test/pixel.png) }`,
    `.a { background: url( /\\2f example.test) }`,
    `.a { background: image-set("https://example.test/a.png" 1x) }`,
    `@\\69 mport url('https://example.test/x.css'); .a { color: red; }`,
    `@font-face { font-family: a; src: url('https://example.test/a.woff2') }`,
    `@font-face { font-family: a; src: url("//example.test/a.woff2") }`,
    `@supports (display: grid) { .a { color: red } }`,
    `.a { position: fixed }`,
    `.a { POSITION : /* x */ Fixed !important }`,
    `.a { --p: fixed; position: var(--p) }`,
  ]) {
    expect(scopeCss(css), css).toBe("");
  }
});

it("never glues text together around a dropped rule", () => {
  for (const css of [
    `.a { background: ur@import x;l(https://example.test/p.png) }`,
    `.a { background: image-s@import x;et("https://example.test/p.png" 1x) }`,
    `.a { background: ur@import x;l( { ) } } .x { color: red }`,
  ]) {
    const out = scopeCss(css);
    expect(out, css).not.toMatch(/url\(|image-set\(/);
  }
});

it("keeps simple CSS, font faces with local fonts and keyframes with safe content", () => {
  const simple = `.a { content: "hello"; background: url('/uploads/portal_customization/a.png'); position: relative }`;
  expect(scopeCss(simple)).toBe(wrapped(simple));
  for (const css of [
    `@font-face { font-family: "Office"; src: url('/uploads/portal_customization/office.woff2') format("woff2"); font-weight: 400 }`,
    `@font-face { font-family: "Office"; src: url(data:font/woff2;base64,AAAA) }`,
    `@keyframes fade { from { opacity: 0 } to { opacity: 1 } }`,
    `@media (prefers-reduced-motion: no-preference) { @keyframes slide { 0% { transform: translateY(4px) } 100% { transform: translateY(0) } } }`,
  ]) {
    expect(scopeCss(css), css).toBe(wrapped(css));
  }
  const media = `@media (max-width: 600px) { .a { position: sticky; background-position: center } }`;
  expect(scopeCss(media)).toBe(wrapped(media));
  expect(scopeCss(`@import url('https://example.test/x.css'); .a { color: red; }`)).toBe(wrapped(".a { color: red; }"));
});

it("takes overlays, outside pictures and templates out of header HTML", () => {
  const clean = sanitizeHtml(
    '<p onclick="alert(1)">Hello</p><script>alert(2)</script>' +
      '<img src="https://example.test/pixel.png" srcset="https://example.test/2.png 2x">' +
      '<img src="/uploads/portal_customization/logo.png">' +
      '<a href="https://example.test/x">Go</a>' +
      '<a href="&#106;avascript:alert(3)">Bad</a>' +
      '<form action="/x"><input name="p"><button>Send</button></form>' +
      '<template><script>alert(4)</script></template>' +
      '<div style="position:fixed;inset:0;z-index:99999">Overlay</div>' +
      '<span style="color: red">Red</span>',
  );
  for (const gone of ["onclick", "javascript:", "<form", "<input", "<button", "pixel.png", "2.png", "<template", "<script", "position:fixed"]) {
    expect(clean, gone).not.toContain(gone);
  }
  expect(clean).toContain('src="/uploads/portal_customization/logo.png"');
  expect(clean).toContain('<a href="https://example.test/x">Go</a>');
  expect(clean).toContain('style="color: red"');
  expect(clean).toContain("Overlay");
});

it("names the line and the part that is not allowed, also at a later line", () => {
  const css = `.a { color: red }\n\n.b { position: fixed }`;
  expect(cssProblems(css)).toEqual([{ line: 3, code: "position", part: "fixed" }]);
  expect(scopeCss(css)).toBe("");
  const font = `/* note */\n@font-face {\n  src: url('https://example.test/a.woff2')\n}`;
  expect(cssProblems(font)).toEqual([{ line: 3, code: "address" }]);
  expect(cssProblems(`@supports (display: grid) {\n  .a { color: red }\n}`)).toEqual([
    { line: 1, code: "at-rule", part: "@supports" },
  ]);
  expect(cssProblems(`.a { color: red }\n/* open`)).toEqual([{ line: 2, code: "comment" }]);
  expect(cssProblems(`@import url('https://example.test/x.css');\n.a { color: red }`)).toEqual([
    { line: 1, code: "at-rule-dropped", part: "@import" },
  ]);
  expect(cssProblems(`.a {\n  color: red`)).toEqual([{ line: 1, code: "brace-open" }]);
});
