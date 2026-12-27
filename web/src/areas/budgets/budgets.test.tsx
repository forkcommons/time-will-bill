import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider, type Me } from "../../kit";
import { MeContext } from "../../kit/me.ts";
import { mockFetch } from "../../../mock/handle.ts";
import Budgets from "./Budgets.tsx";
import BudgetDetail from "./BudgetDetail.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["see_prices"],
  modules: ["budget_alerts"],
  settings: { currency: "EUR" },
};

function show(element: React.ReactNode, path = "/", me: Me = admin) {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const pattern = path.startsWith("/budgets/") ? "/budgets/:id" : "*";
  const router = createMemoryRouter([{ path: pattern, element }], { initialEntries: [path] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
}

it("shows the budget dashboard with alerts and project status", async () => {
  show(<Budgets />);
  expect(await screen.findByRole("heading", { level: 1, name: "Budget Alerts & Forecasting" })).toBeTruthy();
  expect(await screen.findByText("Active Alerts")).toBeTruthy();
  expect((await screen.findAllByText("Website rebuild")).length).toBeGreaterThan(0);
  expect((await screen.findAllByText("Mobile app")).length).toBeGreaterThan(0);
  expect(screen.getByRole("button", { name: "Refresh" })).toBeTruthy();
});

it("acknowledges an alert from the dashboard", async () => {
  show(<Budgets />);
  await screen.findAllByText("Website rebuild");
  const buttons = screen.getAllByRole("button", { name: "Acknowledge" });
  fireEvent.click(buttons[0]!);
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Acknowledge" }).length).toBe(1));
});

it("shows the detail of a project budget with people and task budgets", async () => {
  show(<BudgetDetail />, "/budgets/1");
  expect(await screen.findByRole("heading", { level: 1, name: "Website rebuild" })).toBeTruthy();
  expect(screen.getByText("Burn Rate Analysis")).toBeTruthy();
  expect(screen.getByText("Completion Estimate")).toBeTruthy();
  expect(screen.getByText("Budget per Person")).toBeTruthy();
  expect(screen.getByText("Budget per Task")).toBeTruthy();
  expect(screen.getAllByText("Sam Example").length).toBeGreaterThan(0);
  expect(screen.getAllByText("Design").length).toBeGreaterThan(0);
  expect(screen.getByRole("link", { name: "View Project" })).toBeTruthy();
});

it("removes a task budget after asking", async () => {
  show(<BudgetDetail />, "/budgets/1");
  await screen.findAllByText("Design");
  expect(screen.getAllByRole("button", { name: "Remove" }).length).toBe(2);
  fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[1]!);
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(dialog.querySelector("button.btn.danger") as HTMLButtonElement);
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Remove" }).length).toBe(1));
});

const reader: Me = {
  user: { id: 2, username: "pat", name: "Pat Example", is_admin: false },
  permissions: ["see_prices"],
  modules: ["budget_alerts"],
  settings: { currency: "EUR" },
};

it("hides the budget edit controls from a person who may not manage project costs", async () => {
  show(<BudgetDetail />, "/budgets/1", reader);
  expect(await screen.findByRole("heading", { level: 1, name: "Website rebuild" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Remove" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Save person budget" })).toBeNull();
  expect(screen.queryByRole("button", { name: "Save task budget" })).toBeNull();
  expect(screen.queryByText("Monthly Reset")).toBeNull();
});

it("shows Check alerts only to administrators, who are the only people the door allows", async () => {
  show(<BudgetDetail />, "/budgets/1", admin);
  expect(await screen.findByRole("button", { name: "Check alerts" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Check alerts" }));
  expect(await screen.findByText("Checked alerts for project Website rebuild")).toBeTruthy();
  cleanup();
  vi.unstubAllGlobals();
  show(<BudgetDetail />, "/budgets/1", reader);
  expect(await screen.findByRole("heading", { level: 1, name: "Website rebuild" })).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Check alerts" })).toBeNull();
});
