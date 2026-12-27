import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Dashboard from "./Dashboard.tsx";
import Survey from "./Survey.tsx";
import { mock } from "./mock.ts";
import { portalStyle, sanitizeHtml, scopeCss } from "./brand.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, entry = "/client-portal", path = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [entry] })} />
    </QueryClientProvider>,
  );
};

it("shows the client dashboard with totals and projects", async () => {
  show(<Dashboard />);
  expect(await screen.findByText("Harbour portal")).toBeTruthy();
  expect(await screen.findByText("Total Invoiced")).toBeTruthy();
  expect((await screen.findAllByText("Harbour lease")).length).toBeGreaterThan(0);
});

it("refuses a feedback score outside 0 to 10 and accepts a score", async () => {
  show(<Survey />, "/client-portal/survey/demo-token", "/client-portal/survey/:token");
  expect(await screen.findByText("How did we do?")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Submit feedback" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText("How likely are you to recommend us? (0–10)", { exact: false }), { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Submit feedback" }));
  expect(await screen.findByText("Thanks — your feedback was recorded.")).toBeTruthy();
});

it("keeps custom scripts out and custom CSS inside the portal page", () => {
  expect(scopeCss("body { display: none; }")).toBe("@scope (.portal-root) {\nbody { display: none; }\n}");
  expect(scopeCss("}.outside { color: red; }")).toBe("");
  expect(scopeCss("}.outside { color: red; ")).toBe("");
  const noImport = scopeCss("@import url('https://example.test/x.css'); .a { color: red; }");
  expect(noImport).not.toContain("@import");
  expect(noImport).toContain("@scope (.portal-root)");
  const clean = sanitizeHtml(
    '<p onclick="alert(1)">Hello<script>alert(2)</script><iframe src="x"></iframe><style>body{display:none}</style><a href="javascript:alert(3)">Go</a></p>',
  );
  expect(clean).not.toContain("script");
  expect(clean).not.toContain("iframe");
  expect(clean).not.toContain("onclick");
  expect(clean).not.toContain("javascript:");
  expect(clean).not.toContain("<style");
  expect(clean).toContain("Hello");
  expect(clean).toContain("Go");
});

it("takes the portal colours and fonts from the customization and refuses unsafe values", () => {
  const vars = "--portal-primary-color: #112233;\n--portal-heading-font: Lato;";
  const style = portalStyle(vars, null);
  expect(style["--display"]).toBe("Lato");
  expect(style["--portal-primary-color"]).toBe("#112233");
  const bad = portalStyle("", { primary_color: "red; background: url(https://example.test/x)", heading_font: "Lato; } body { display: none" });
  expect(bad["--portal-primary-color"]).toBeUndefined();
  expect(bad["--display"]).toBeUndefined();
});
