// fix18: a style attribute cannot hide a rule behind a comment or an @ sign.
import { expect, it } from "vitest";
import { sanitizeHtml } from "./brand.ts";

it("drops a style attribute that could read differently in the browser", () => {
  const clean = sanitizeHtml(`<div style='@import /*;"*/;position:fixed;inset:0;z-index:99999;/*"*/'>Pay here</div>`);
  expect(clean).toBe("<div>Pay here</div>");
  for (const style of [`@import x;color:red`, `color:red;/* a */`, `content:"/*";position:fixed`]) {
    expect(sanitizeHtml(`<p style='${style}'>x</p>`), style).toBe("<p>x</p>");
  }
  expect(sanitizeHtml('<p style="color: red; position: relative">x</p>')).toBe(
    '<p style="color: red; position: relative">x</p>',
  );
});
