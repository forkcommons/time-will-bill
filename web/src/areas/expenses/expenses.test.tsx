import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { ToastProvider } from "../../kit/overlay.tsx";
import { MeContext, type Me } from "../../kit/me.ts";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import Approvals from "./Approvals.tsx";
import Categories from "./Categories.tsx";
import Create from "./Create.tsx";
import Dashboard from "./Dashboard.tsx";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import Edit from "./Edit.tsx";
import Scan from "./Scan.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["view_all_time_entries", "approve_expenses", "see_prices", "see_costs"],
  modules: ["expenses"],
  settings: { currency: "EUR", timezone: "UTC" },
};

const show = (element: React.ReactNode, path = "/", routePath = "*", routes: MockRoute[] = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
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

it("asks for a quantity when the chosen category has a unit price", async () => {
  show(<Create />);
  await screen.findByLabelText(/^Title/);
  expect(screen.queryByLabelText(/^Quantity/)).toBeNull();
  fireEvent.change(screen.getByLabelText(/^Category/), { target: { value: "meals" } });
  expect(await screen.findByLabelText(/^Quantity/)).toBeTruthy();
  expect(screen.queryByLabelText(/^Amount/)).toBeNull();
});

it("keeps the amount of an old expense after its category gets a unit price", async () => {
  show(<Edit />, "/expenses/2/edit", "/expenses/:id/edit");
  expect(await screen.findByRole("heading", { name: "Edit Expense" })).toBeTruthy();
  expect(screen.getByLabelText(/^Amount/)).toBeTruthy();
  expect(screen.queryByLabelText(/^Quantity/)).toBeNull();
});

it("asks for a quantity on the scan screen for a unit-priced category", async () => {
  const base = mockFetch(mock());
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    if (String(path).endsWith("/scan-receipt")) {
      return new Response(JSON.stringify({
        success: true,
        receipt_data: {
          vendor: "Example Store", date: "2026-03-04", total: 12.5, tax: 2, subtotal: 10.5,
          items: [], currency: "EUR", raw_text: "",
        },
        suggestions: {
          vendor: "Example Store", title: "Receipt from Example Store", amount: 12.5,
          tax_amount: 2, expense_date: "2026-03-04", currency_code: "EUR",
        },
      }), { status: 200, headers: { "content-type": "application/json" } });
    }
    return base(path, init);
  });
  render(
    <MeContext.Provider value={me}>
      <ToastProvider>
        <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
          <RouterProvider router={createMemoryRouter([{ path: "*", element: <Scan /> }])} />
        </QueryClientProvider>
      </ToastProvider>
    </MeContext.Provider>,
  );
  const fileInput = (await screen.findByLabelText(/Choose a file/)) as HTMLInputElement;
  const file = new File(["receipt"], "receipt.pdf", { type: "application/pdf" });
  fireEvent.change(fileInput, { target: { files: [file] } });
  fireEvent.click(screen.getByRole("button", { name: "Scan Receipt" }));
  expect(await screen.findByText("Create Expense from Scan")).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/^Category/), { target: { value: "meals" } });
  expect(await screen.findByLabelText(/^Quantity/)).toBeTruthy();
  expect(screen.queryByLabelText(/^Amount/)).toBeNull();
});

it("shows the dashboard numbers and recent expenses", async () => {
  show(<Dashboard />);
  expect(await screen.findByRole("heading", { name: "Expense Dashboard" })).toBeTruthy();
  expect(await screen.findByText("Pending Approval")).toBeTruthy();
  expect(await screen.findByText("By Category")).toBeTruthy();
  expect(await screen.findByText("Recent Expenses")).toBeTruthy();
});

it("turns the scan button off with plain words when receipt reading is not set up", async () => {
  const routes = mock().map((route) =>
    route[0] === "GET" && route[1] === "/api/v1/expenses/ocr-status"
      ? (["GET", route[1], () => ok({ available: false })] as MockRoute)
      : route,
  );
  show(<List />, "/", "*", routes);
  expect(await screen.findByText("Receipt reading is not available")).toBeTruthy();
  expect(
    await screen.findByText(
      "This computer does not have the helper that reads receipt pictures, so the Scan Receipt button is off. Add the expense by hand.",
    ),
  ).toBeTruthy();
  expect((screen.getByRole("button", { name: "Scan Receipt" }) as HTMLButtonElement).disabled).toBe(true);
  cleanup();
  show(<Scan />, "/", "*", routes);
  expect((await screen.findAllByText("Receipt reading is not available")).length).toBeGreaterThan(0);
  expect(
    await screen.findByText(
      "This computer does not have the helper that reads receipt pictures. You can still add the expense by hand.",
    ),
  ).toBeTruthy();
  expect(screen.queryByText(/Tesseract|pytesseract|OCR support/)).toBeNull();
});
