// Review 9, the own look of the office: custom CSS and header or footer HTML.
import { expect, it } from "vitest";
import { sanitizeHtml, scopeCss } from "./brand.ts";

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
    `@font-face { font-family: a; }`,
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

it("keeps simple CSS", () => {
  const simple = `.a { content: "hello"; background: url('/uploads/portal_customization/a.png'); position: relative }`;
  expect(scopeCss(simple)).toBe(wrapped(simple));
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
