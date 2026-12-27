import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import { mock as ownreportsMock } from "./mock.ts";
import { mock as timeMock } from "../time/mock.ts";
import Builder from "./Builder.tsx";
import SavedViews from "./SavedViews.tsx";
import SharedView from "./SharedView.tsx";
import View from "./View.tsx";

const me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: ["custom_reports", "timer"],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h" },
} as unknown as Me;

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(routes: { path: string; element: React.ReactNode }[], initial: string) {
  vi.stubGlobal("fetch", mockFetch([...ownreportsMock(), ...timeMock()]));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter(routes, { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
}

it("builds a report with the unpaid preset, previews it and saves it", async () => {
  show(
    [
      { path: "/reports/builder", element: <Builder /> },
      { path: "/reports/builder/saved", element: <h1>Saved list</h1> },
    ],
    "/reports/builder",
  );
  expect(await screen.findByRole("heading", { name: "Custom Report Builder", level: 1 })).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Unpaid time entries" }));
  expect(await screen.findByText("Data source")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Table" }));
  fireEvent.click(screen.getByRole("button", { name: "Preview" }));
  const preview = await screen.findByRole("dialog", { name: "Report Preview" });
  expect(await within(preview).findByText("Total entries")).toBeTruthy();
  expect(await within(preview).findByText("Website")).toBeTruthy();
  fireEvent.click(within(preview).getByRole("button", { name: "Close" }));
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  const save = await screen.findByRole("dialog", { name: "Save Report" });
  fireEvent.change(within(save).getByLabelText("Report Name", { exact: false }), { target: { value: "Built report" } });
  fireEvent.click(within(save).getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Report created successfully!")).toBeTruthy();
  expect(await screen.findByRole("heading", { name: "Saved list", level: 1 })).toBeTruthy();
});

it("shows a saved report with its table and summary", async () => {
  show([{ path: "/reports/builder/:id", element: <View /> }], "/reports/builder/1");
  expect(await screen.findByRole("heading", { name: "March work", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Data Table")).toBeTruthy();
  expect(await screen.findByText("First pass")).toBeTruthy();
  expect(await screen.findByText("Total entries")).toBeTruthy();
  expect(await screen.findByText("Summary by Client")).toBeTruthy();
});

it("lists saved views, creates a share link and revokes it", async () => {
  show([{ path: "/reports/builder/saved", element: <SavedViews /> }], "/reports/builder/saved");
  expect(await screen.findByRole("heading", { name: "Saved Report Views", level: 1 })).toBeTruthy();
  expect(await screen.findByText("March work")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share Report" });
  expect(
    within(dialog).getByText(/sees what you may see at the moment the link is opened/),
  ).toBeTruthy();
  fireEvent.click(within(dialog).getByRole("button", { name: "Create Link" }));
  expect(await screen.findByText("Share link created successfully")).toBeTruthy();
  const url = (await within(dialog).findByLabelText("Share link")) as HTMLInputElement;
  expect(url.value).toContain("/reports/shared/");
  fireEvent.click(within(dialog).getAllByRole("button", { name: "Revoke" })[0]!);
  const confirm = await screen.findByRole("dialog", { name: "Revoke this share link?" });
  fireEvent.click(within(confirm).getByRole("button", { name: "Revoke" }));
  expect(await screen.findByText("Share link revoked successfully")).toBeTruthy();
});

it("opens a shared report without sign-in", async () => {
  show([{ path: "/reports/shared/:token", element: <SharedView /> }], "/reports/shared/demo-token");
  expect(await screen.findByRole("heading", { name: "March work", level: 1 })).toBeTruthy();
  expect(await screen.findByText("First pass")).toBeTruthy();
  expect(await screen.findByText("Summary by Client")).toBeTruthy();
});
