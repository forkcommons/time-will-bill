import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import List from "./List.tsx";
import Create from "./Create.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: [],
  settings: { currency: "EUR", language: "en", theme: "light" },
};

function show(element: React.ReactNode, path: string, onRequest?: (path: string, init?: RequestInit) => void) {
  const base = mockFetch(mock());
  vi.stubGlobal("fetch", async (input: string | URL, init?: RequestInit) => {
    onRequest?.(String(input), init);
    return base(input, init);
  });
  const router = createMemoryRouter(
    [
      { path: "/reports/scheduled", element: <div>List page</div> },
      { path: "/reports/scheduled/new", element },
    ],
    { initialEntries: [path] },
  );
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

function showList() {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: "/reports/scheduled", element: <List /> }], {
    initialEntries: ["/reports/scheduled"],
  });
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

it("lists the scheduled reports with their status and actions", async () => {
  showList();
  expect(await screen.findByText("Weekly time by client")).toBeTruthy();
  expect(screen.getByText("Unpaid hours by salesman")).toBeTruthy();
  expect(screen.getAllByText("Active").length).toBeGreaterThan(0);
  expect(screen.getByText("Inactive")).toBeTruthy();
  expect(screen.getAllByText("Error").length).toBeGreaterThan(0);
  expect(screen.getByText("Split by:")).toBeTruthy();
  expect(screen.getByText("Active")).toBeTruthy();
});

it("sends a report now, pauses it, fixes a broken one and deletes after asking", async () => {
  showList();
  await screen.findByText("Weekly time by client");
  const row = screen.getByText("Weekly time by client").closest("tr")!;
  fireEvent.click(within(row).getByRole("button", { name: "Send Now" }));
  expect(await screen.findByText("Report sent to 2 recipients.")).toBeTruthy();

  fireEvent.click(within(row).getByRole("button", { name: "Pause" }));
  await waitFor(() => expect(within(row).getByRole("button", { name: "Resume" })).toBeTruthy());

  const brokenRow = screen.getByText("broken@example.test").closest("tr")!;
  fireEvent.click(within(brokenRow).getByRole("button", { name: "Fix" }));
  expect(await screen.findByText("Scheduled report validated and reactivated.")).toBeTruthy();

  fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  expect(within(dialog).getByText(/The schedule is removed; the report itself stays\./)).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
  await waitFor(() => expect(screen.queryByText("Weekly time by client")).toBeNull());
});

it("creates a schedule from a saved view and refuses an empty form", async () => {
  show(<Create />, "/reports/scheduled/new");
  expect(await screen.findByRole("heading", { name: "Schedule Report" })).toBeTruthy();
  expect(await screen.findByRole("option", { name: "Weekly time by client" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create Schedule" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);

  fireEvent.change(screen.getByRole("combobox", { name: /Report View/ }), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText(/Email Recipients/), { target: { value: "me@example.test" } });
  fireEvent.change(screen.getByRole("combobox", { name: /Frequency/ }), { target: { value: "weekly" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Schedule" }));
  expect(await screen.findByText("Scheduled report created successfully.")).toBeTruthy();
  expect(await screen.findByText("List page")).toBeTruthy();
});

it("chooses the days and the hour of a custom schedule and says who sees amounts", async () => {
  let posted: Record<string, unknown> | null = null;
  show(<Create />, "/reports/scheduled/new", (path, init) => {
    if (path === "/api/reports/scheduled" && init?.method === "POST") posted = JSON.parse(String(init.body)) as Record<string, unknown>;
  });
  expect(await screen.findByRole("heading", { name: "Schedule Report" })).toBeTruthy();
  expect(await screen.findByText(/An emailed report shows amounts and costs only when the person who made this schedule may see prices/)).toBeTruthy();
  expect(screen.queryByText(/Cron/)).toBeNull();
  fireEvent.change(screen.getByRole("combobox", { name: /Report View/ }), { target: { value: "1" } });
  fireEvent.change(screen.getByLabelText(/Email Recipients/), { target: { value: "me@example.test" } });
  fireEvent.change(screen.getByRole("combobox", { name: /Frequency/ }), { target: { value: "custom-cron" } });
  // Choose Monday, Wednesday and Friday at 09:00.
  for (const day of ["Tuesday", "Thursday", "Saturday", "Sunday"]) {
    fireEvent.click(screen.getByRole("checkbox", { name: day }));
  }
  fireEvent.change(screen.getByRole("combobox", { name: /Hour/ }), { target: { value: "9" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Schedule" }));
  expect(await screen.findByText("Scheduled report created successfully.")).toBeTruthy();
  const body = posted as Record<string, unknown> | null;
  expect(body?.cadence).toBe("custom-cron");
  expect(body?.cron).toBe("0 9 * * 1,3,5");
});
