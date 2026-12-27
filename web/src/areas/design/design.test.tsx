import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, type MockRoute } from "../../../mock/handle.ts";
import Designer from "./Designer.tsx";
import Look from "./Look.tsx";
import TemplateEdit from "./TemplateEdit.tsx";
import Templates from "./Templates.tsx";
import CodeEditor from "./CodeEditor.tsx";
import { mock } from "./mock.ts";
import { MeContext, type Me } from "../../kit/me.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, routes?: { path: string; element: React.ReactNode }[], at = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter(routes ?? [{ path: "*", element }], { initialEntries: [at] })} />
    </QueryClientProvider>,
  );
};

it("shows the bill look and its texts", async () => {
  show(<Look />);
  expect(await screen.findByRole("heading", { name: "Bill design" })).toBeTruthy();
  expect(await screen.findByLabelText(/Accent colour/)).toBeTruthy();
  expect(screen.getByLabelText(/Default bill template/)).toBeTruthy();
  expect(screen.getByLabelText(/Notes on bills/)).toBeTruthy();
  expect(screen.getByLabelText(/HTML template editor for administrators/)).toBeTruthy();
  expect(screen.getByRole("button", { name: "Preview PDF" })).toBeTruthy();
});

it("keeps the HTML and CSS editor page closed by default", async () => {
  show(<CodeEditor />);
  expect(await screen.findByText(/This page is for administrators who made a bill template in HTML and CSS/)).toBeTruthy();
  expect(screen.getByText(/It is closed/)).toBeTruthy();
  expect(screen.queryByLabelText("Template HTML and CSS")).toBeNull();
});

it("opens the HTML editor with upload and built-in copy buttons", async () => {
  const routes: MockRoute[] = mock().map((r): MockRoute => {
    if (r[0] === "GET" && r[1] === "/api/v1/settings/bill_design") {
      return [r[0], r[1], (input) => {
        const reply = r[2](input);
        return { ...reply, body: { ...(reply.body as object), bill_design_code_editor: true } };
      }];
    }
    return r;
  });
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element: <CodeEditor /> }])} />
    </QueryClientProvider>,
  );
  expect(await screen.findByRole("button", { name: "Upload .html" })).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Copy built-in template" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copy built-in template" }));
  const area = (await screen.findByLabelText("Template HTML and CSS")) as HTMLTextAreaElement;
  expect(area.value).toContain("Built-in");
});

it("lists the saved templates and opens one to edit", async () => {
  show(<Templates />);
  expect(await screen.findByText("Classic warm")).toBeTruthy();
  expect(screen.getByText("Minimal")).toBeTruthy();
  expect(screen.getByRole("link", { name: "New template" })).toBeTruthy();
  cleanup();
  show(<TemplateEdit />, [{ path: "/bill-design/templates/:id", element: <TemplateEdit /> }], "/bill-design/templates/1");
  expect(await screen.findByRole("heading", { name: "Edit bill template" })).toBeTruthy();
  expect((await screen.findByLabelText(/^Name/) as HTMLInputElement).value).toBe("Classic warm");
});

it("opens the designer and adds and edits an element", async () => {
  show(<Designer />);
  expect(await screen.findByRole("heading", { name: "Bill designer" })).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Heading" }));
  expect(await screen.findByLabelText("Text content")).toBeTruthy();
  const text = screen.getByLabelText("Text content") as HTMLTextAreaElement;
  expect(text.value).toBe("INVOICE");
  fireEvent.change(text, { target: { value: "BILL" } });
  expect((screen.getByLabelText("Text content") as HTMLTextAreaElement).value).toBe("BILL");
  expect(screen.getByRole("button", { name: "Generate preview" })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Save design" })).toBeTruthy();
});

it("does not offer Preview HTML to a person who may not see prices", async () => {
  const person = {
    user: { id: 2, username: "setter", name: "Setter", is_admin: false },
    permissions: ["manage_settings"],
    modules: ["bill_design"],
    settings: {},
  } as unknown as Me;
  const routes: MockRoute[] = mock().map((r): MockRoute => {
    if (r[0] === "GET" && r[1] === "/api/v1/settings/bill_design") {
      return [r[0], r[1], (input) => {
        const reply = r[2](input);
        return { ...reply, body: { ...(reply.body as object), bill_design_code_editor: true } };
      }];
    }
    return r;
  });
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <MeContext.Provider value={person}>
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <RouterProvider router={createMemoryRouter([{ path: "*", element: <CodeEditor /> }])} />
      </QueryClientProvider>
    </MeContext.Provider>,
  );
  expect(await screen.findByRole("button", { name: "Upload .html" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Preview HTML" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Preview PDF" })).toBeNull();
});
