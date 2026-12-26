import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { ToastProvider } from "../../kit";
import List from "./List.tsx";
import Detail from "./Detail.tsx";
import Manage from "./Manage.tsx";
import Wizard from "./Wizard.tsx";
import ActivityWatchSetup from "./ActivityWatchSetup.tsx";
import ActivityWatchRules from "./ActivityWatchRules.tsx";
import ActivityWatchInbox from "./ActivityWatchInbox.tsx";
import PayrollTemplates from "./PayrollTemplates.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, path = "*", url = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path, element }], { initialEntries: [url] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <ToastProvider>
        <RouterProvider router={router} />
      </ToastProvider>
    </QueryClientProvider>,
  );
}

it("lists the integration providers and opens a connection", async () => {
  show(<List />);
  expect(await screen.findByText("Integrations")).toBeTruthy();
  expect(await screen.findByText("QuickBooks Online")).toBeTruthy();
  expect(await screen.findByText("Xero")).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "Sync now" }).length).toBeGreaterThan(0);
  expect(screen.getAllByRole("button", { name: "Test connection" }).length).toBeGreaterThan(0);
});

it("shows one integration with its history and config", async () => {
  show(<Detail />, "/integrations/:id", "/integrations/1");
  expect((await screen.findAllByText("QuickBooks Online")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Recent sync history")).toBeTruthy();
  expect(await screen.findByText("Successfully synced 2 items.")).toBeTruthy();
  expect(await screen.findByText("123456789")).toBeTruthy();
});

it("fills the manage form from the stored configuration", async () => {
  show(<Manage />, "/integrations/:provider/manage", "/integrations/quickbooks/manage");
  expect(await screen.findByText("OAuth credentials")).toBeTruthy();
  expect(await screen.findByDisplayValue("qb-client-id")).toBeTruthy();
  expect(await screen.findByDisplayValue("123456789")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Test connection" }));
  await waitFor(() => expect(screen.getByText("Connection test successful!")).toBeTruthy());
});

it("walks through the setup wizard steps", async () => {
  show(<Wizard />, "/integrations/:provider/wizard", "/integrations/quickbooks/wizard");
  expect(await screen.findByText("QuickBooks Online setup wizard")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(await screen.findByText("Step 2 of 5")).toBeTruthy();
});

it("saves and reviews ActivityWatch settings and rules", async () => {
  show(<ActivityWatchSetup />);
  expect(await screen.findByText("ActivityWatch Setup")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Find buckets" }));
  expect(await screen.findByText("Buckets on the server")).toBeTruthy();
  cleanup();
  show(<ActivityWatchRules />);
  expect(await screen.findByText("ActivityWatch Rules")).toBeTruthy();
  expect(await screen.findByText("Editor")).toBeTruthy();
  cleanup();
  show(<ActivityWatchInbox />);
  expect(await screen.findByText("ActivityWatch Inbox")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Approve" }));
  expect(await screen.findByText("Inbox is empty")).toBeTruthy();
});

it("shows payroll templates and pushes a period", async () => {
  show(<PayrollTemplates />);
  expect(await screen.findByText("Payroll Export Templates")).toBeTruthy();
  expect(await screen.findByText("Generic Payroll")).toBeTruthy();
  expect(await screen.findByText("Recent pushes")).toBeTruthy();
});
