import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import ExportTime from "./ExportTime.tsx";
import Hub from "./Hub.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "admin1", name: "Admin", is_admin: true },
  permissions: ["create_clients", "create_projects", "create_tasks", "create_time_entries", "create_users", "see_prices"],
  modules: ["import_export"],
  settings: {},
};

const show = (element: React.ReactNode) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={admin}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the histories and makes a JSON export", async () => {
  show(<Hub />);
  expect(await screen.findByText("Import/Export Data")).toBeTruthy();
  expect(await screen.findByText("gdpr")).toBeTruthy();
  expect(await screen.findByText("csv_clients")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Export as JSON" }));
  expect(await screen.findByText("Download gdpr_export_3.json")).toBeTruthy();
  expect(await screen.findByText("Import from Toggl")).toBeTruthy();
});

it("previews a chosen file, loads the rows and undoes them", async () => {
  const base = mockFetch(mock());
  const inspect = {
    upload_id: "mock-upload",
    file_name: "clients.csv",
    row_count: 2,
    columns: ["name", "email"],
    sample: [["Good Client", "good@example.test"]],
    import_type: "clients",
    types: [
      {
        key: "clients",
        label: "Clients",
        fields: [
          { key: "name", label: "Name", required: true, kind: "text" },
          { key: "email", label: "Email", required: false, kind: "text" },
        ],
      },
    ],
    fields: [
      { key: "name", label: "Name", required: true, kind: "text" },
      { key: "email", label: "Email", required: false, kind: "text" },
    ],
    mapping: { name_column: 0, email_column: 1 },
  };
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    if (init?.body instanceof FormData) {
      return new Response(JSON.stringify(inspect), { status: 200, headers: { "content-type": "application/json" } });
    }
    return base(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={admin}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element: <Hub /> }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Import/Export Data")).toBeTruthy();
  const input = document.querySelector<HTMLInputElement>('input[type="file"]');
  expect(input).toBeTruthy();
  const file = new File(["name,email\nGood Client,good@example.test\n"], "clients.csv", { type: "text/csv" });
  fireEvent.change(input!, { target: { files: [file] } });
  expect(await screen.findByText("Match the columns")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Preview" }));
  expect(await screen.findByText(/Good Client/)).toBeTruthy();
  expect(await screen.findByText("Email is not a valid e-mail address")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Load 1 rows" }));
  expect(await screen.findByText("Import result")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Undo the whole load" }));
  expect(await screen.findByText(/Every client, project, task, time entry, expense and contact/)).toBeTruthy();
  expect(screen.queryByText("The import was taken back")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Undo the import" }));
  expect(await screen.findByText("The import was taken back")).toBeTruthy();
});

it("offers the detailed time export with format, dates and filters", async () => {
  show(<ExportTime />);
  expect(await screen.findByText("Export Time Entries")).toBeTruthy();
  expect(screen.getByLabelText("Start Date", { exact: false })).toBeTruthy();
  expect(screen.getByLabelText("End Date", { exact: false })).toBeTruthy();
  expect(screen.getByLabelText("Billable Status")).toBeTruthy();
  expect(screen.getByLabelText("Export format", { exact: false })).toBeTruthy();
  expect(screen.getByRole("button", { name: "Export to CSV" })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Export format", { exact: false }), { target: { value: "excel" } });
  expect(screen.getByRole("button", { name: "Export to Excel" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Reset Filters" }));
  expect(screen.getByRole("button", { name: "Export to CSV" })).toBeTruthy();
});
