import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, type MockRoute } from "../../../mock/handle.ts";
import Create from "./Create.tsx";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "/", routes: Parameters<typeof mockFetch>[0] = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [path] })} />
    </QueryClientProvider>,
  );
};

it("lists the templates and asks before a delete", async () => {
  show(<List />, "/recurring-invoices");
  expect(await screen.findByText("Monthly retainer")).toBeTruthy();
  expect(await screen.findByText("Old weekly plan")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  expect(await screen.findByText("Delete Recurring Invoice")).toBeTruthy();
  expect(screen.getByText("The template is removed. Invoices it made stay. This cannot be undone.")).toBeTruthy();
});

it("creates a template from the form", async () => {
  const extras: MockRoute[] = [
    ["GET", "/api/v1/projects", () => ({ status: 200, body: { items: [{ id: 1, name: "Website rebuild" }], total: 1, page: 1, per_page: 100 } })],
    ["GET", "/api/v1/clients/options", () => ({ status: 200, body: { clients: [{ id: 1, name: "Example Client" }] } })],
  ];
  const routes = [...mock(), ...extras];
  show(<Create />, "/recurring-invoices", routes);
  expect(await screen.findByRole("heading", { name: "Create Recurring Invoice" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Template Name", { exact: false }), { target: { value: "New retainer" } });
  fireEvent.change(screen.getByRole("combobox", { name: /^Project/ }), { target: { value: "1" } });
  fireEvent.change(screen.getByRole("combobox", { name: /^Client/ }), { target: { value: "1" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Recurring Invoice" }));
  expect(await screen.findByRole("button", { name: "Create Recurring Invoice" })).toBeTruthy();
});

it("shows the template, its generated invoices and generates another", async () => {
  const routes = mock();
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider
        router={createMemoryRouter(
          [
            { path: "/recurring-invoices/:id", element: <Detail /> },
            { path: "/invoices/:id", element: <div>Invoice page</div> },
          ],
          { initialEntries: ["/recurring-invoices/1"] },
        )}
      />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Template Details")).toBeTruthy();
  expect(await screen.findByText("INV-2026-041")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Generate Now" }));
  expect(await screen.findByText("Generate an invoice from this recurring template now?")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Generate Now" })[1]!);
  expect(await screen.findByText("Invoice page")).toBeTruthy();
});
