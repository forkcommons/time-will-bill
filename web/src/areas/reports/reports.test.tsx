import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Analytics from "./Analytics.tsx";
import Profit from "./Profit.tsx";
import Receivables from "./Receivables.tsx";
import Reports from "./Reports.tsx";
import TimeReport from "./TimeReport.tsx";
import Uninvoiced from "./Uninvoiced.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["see_prices", "see_costs", "view_all_reports"],
  modules: ["reports", "analytics", "timer"],
  settings: { currency: "EUR", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h", week_start_day: 1 },
};

const show = (element: React.ReactNode, path = "*", initial = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the reports hub with the summary and the report links", async () => {
  show(<Reports />, "/reports", "/reports");
  expect(await screen.findByText("Total Payments")).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Time Report" })).toBeTruthy();
  expect(await screen.findByRole("link", { name: "Receivables Aging" })).toBeTruthy();
});

it("shows the time report by project with its totals and saved view", async () => {
  show(<TimeReport />, "/reports/time", "/reports/time?group_by=project");
  expect(await screen.findByRole("heading", { name: "Time Report" })).toBeTruthy();
  expect((await screen.findAllByText("Website")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Saved views")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Apply view" }));
  expect(await screen.findByText("Time Report")).toBeTruthy();
});

it("shows the uninvoiced warning and the projects", async () => {
  show(<Uninvoiced />, "/reports/uninvoiced", "/reports/uninvoiced");
  expect(await screen.findByText("Uninvoiced Report")).toBeTruthy();
  expect(await screen.findByText(/pending approval/)).toBeTruthy();
  expect((await screen.findAllByText("Website")).length).toBeGreaterThan(0);
});

it("shows the receivables aging buckets per currency", async () => {
  show(<Receivables />, "/reports/receivables", "/reports/receivables");
  expect(await screen.findByText("Receivables Aging")).toBeTruthy();
  expect(await screen.findByText("Open amounts by client")).toBeTruthy();
  expect((await screen.findAllByText("Acme")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Total open")).length).toBeGreaterThan(0);
});

it("shows the profit report with the margin", async () => {
  show(<Profit />, "/reports/profit", "/reports/profit");
  expect(await screen.findByText("Profit Report")).toBeTruthy();
  expect(await screen.findByText("Profit by project")).toBeTruthy();
  expect((await screen.findAllByText("Profit Work")).length).toBeGreaterThan(0);
});

it("shows the analytics charts and insights", async () => {
  show(<Analytics />, "/analytics", "/analytics");
  expect(await screen.findByRole("heading", { name: "Analytics" })).toBeTruthy();
  expect((await screen.findAllByText("Hours by day")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Insights")).toBeTruthy();
});
