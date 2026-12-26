import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider } from "../../kit/overlay.tsx";
import { MeContext, type Me } from "../../kit/me.ts";
import { mockFetch } from "../../../mock/handle.ts";
import Approvals from "./Approvals.tsx";
import Categories from "./Categories.tsx";
import Create from "./Create.tsx";
import Dashboard from "./Dashboard.tsx";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["expenses"],
  settings: { currency: "EUR", timezone: "UTC" },
};

const show = (element: React.ReactNode, path = "/", routePath = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <MeContext.Provider value={me}>
      <ToastProvider>
        <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
          <RouterProvider
            router={createMemoryRouter([{ path: routePath, element }], { initialEntries: [path] })}
          />
        </QueryClientProvider>
      </ToastProvider>
    </MeContext.Provider>,
  );
};

it("shows the expenses list with its totals and rows", async () => {
  show(<List />);
  expect(await screen.findByRole("heading", { name: "Expenses" })).toBeTruthy();
  expect(await screen.findByText("Taxi to the airport")).toBeTruthy();
  expect(await screen.findByText("4 entries")).toBeTruthy();
  expect(await screen.findByText("Total Expenses")).toBeTruthy();
  expect(screen.getByRole("link", { name: "New Expense" })).toBeTruthy();
});

it("refuses an expense without its required fields and creates one", async () => {
  show(<Create />);
  fireEvent.click(await screen.findByRole("button", { name: "Create Expense" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  fireEvent.change(screen.getByLabelText(/^Title/), { target: { value: "Train ticket" } });
  fireEvent.change(screen.getByLabelText(/^Category/), { target: { value: "travel" } });
  fireEvent.change(screen.getByLabelText(/^Amount/), { target: { value: "12.50" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Expense" }));
  expect(await screen.findByText("Expense created successfully")).toBeTruthy();
});

it("shows one expense and approves it", async () => {
  show(<Detail />, "/expenses/1", "/expenses/:id");
  expect(await screen.findByRole("heading", { name: "Expense Details" })).toBeTruthy();
  expect(await screen.findByText("Taxi to the airport")).toBeTruthy();
  expect(screen.getByRole("link", { name: "View Receipt" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByText("Expense approved successfully")).toBeTruthy();
});

it("shows the pending approvals", async () => {
  show(<Approvals />);
  expect(await screen.findByRole("heading", { name: "Expense Approvals" })).toBeTruthy();
  expect((await screen.findAllByText("Taxi to the airport")).length).toBeGreaterThan(0);
  expect(screen.getAllByRole("button", { name: "Reject" }).length).toBeGreaterThan(0);
});

it("shows the category directory and its budgets", async () => {
  show(<Categories />);
  expect(await screen.findByRole("heading", { name: "Expense Categories" })).toBeTruthy();
  expect(await screen.findByText("Travel")).toBeTruthy();
  expect(await screen.findByText("Meals")).toBeTruthy();
  expect(screen.getByText("Total Categories")).toBeTruthy();
  expect(screen.getByText("With Budgets")).toBeTruthy();
});

it("shows the dashboard numbers and recent expenses", async () => {
  show(<Dashboard />);
  expect(await screen.findByRole("heading", { name: "Expense Dashboard" })).toBeTruthy();
  expect(await screen.findByText("Pending Approval")).toBeTruthy();
  expect(await screen.findByText("By Category")).toBeTruthy();
  expect(await screen.findByText("Recent Expenses")).toBeTruthy();
});
