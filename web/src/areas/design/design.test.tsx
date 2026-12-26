import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Designer from "./Designer.tsx";
import Look from "./Look.tsx";
import TemplateEdit from "./TemplateEdit.tsx";
import Templates from "./Templates.tsx";
import CodeEditor from "./CodeEditor.tsx";
import { mock } from "./mock.ts";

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
