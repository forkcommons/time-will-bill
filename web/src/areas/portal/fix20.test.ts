// fix20: the portal look refuses an absolute overlay too.
import { expect, it } from "vitest";
import { sanitizeHtml, scopeCss } from "./brand.ts";

it("drops an absolute position in a style attribute and in custom CSS", () => {
  const html = `<div style="position:absolute;inset:0;z-index:99999;background:white">Pay here</div>`;
  const clean = sanitizeHtml(html);
  expect(clean).toBe("<div>Pay here</div>");
  expect(scopeCss(`.a { position: absolute; inset: 0 }`)).toBe("");
});
