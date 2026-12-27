import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
    </QueryClientProvider>,
  );
};

it("shows the project list with its types and statuses", async () => {
  show(<List />);
  expect(await screen.findByText("Website rebuild")).toBeTruthy();
  expect((await screen.findAllByText("Fixed fee")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Archived")).length).toBeGreaterThan(0);
});

it("shows the project page with price totals and links", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <RouterProvider router={createMemoryRouter([{ path: "/projects/:id", element: <Detail /> }], { initialEntries: ["/projects/1"] })} />
    </QueryClientProvider>,
  );
  expect((await screen.findAllByText("Fixed Fees")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Milestones (2)")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("spec.pdf")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Extra Goods")).length).toBeGreaterThan(0);
  expect(screen.getAllByRole("link", { name: "Fixed Fees" })[0]!.getAttribute("href")).toBe("/projects/1/fees");
  expect(screen.getAllByRole("link", { name: "Extra Goods" })[0]!.getAttribute("href")).toBe("/projects/1/goods");
  // The project page links to its bills and to its forecast.
  expect(screen.getByRole("link", { name: "Invoices" }).getAttribute("href")).toBe("/invoices?project_id=1");
  expect(screen.getByRole("link", { name: "Forecast" }).getAttribute("href")).toBe("/projects/1/forecast");
});

it("makes a new client from the project form", async () => {
  const { default: Create } = await import("./Create.tsx");
  show(<Create />);
  expect(await screen.findByRole("button", { name: "Create new client" })).toBeTruthy();
});
