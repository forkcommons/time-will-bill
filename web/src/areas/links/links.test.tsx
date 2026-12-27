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
import { applyPayrollMapping, prepareConfig } from "./parts.tsx";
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

it("shows the payroll employee mapping as named fields and saves it as a mapping", async () => {
  const schema = mockSchema("gusto");
  const users = [{ id: 2, username: "ada", name: "Ada Lovelace" }];
  const prepared = prepareConfig(
    schema,
    "gusto",
    users,
    { employee_mapping: { "2": { employee_uuid: "E-1", job_uuid: "J-1" } } },
  );
  expect(prepared.schema.fields.some((f) => f.name === "employee_mapping")).toBe(false);
  expect(prepared.values["employee_mapping_2_employee_uuid"]).toBe("E-1");
  expect(prepared.values["employee_mapping_2_job_uuid"]).toBe("J-1");
  const body = applyPayrollMapping(
    { company_uuid: "COMP1", employee_mapping_2_employee_uuid: "E-2", employee_mapping_2_job_uuid: "J-2" },
    "gusto",
    users,
    {},
  );
  expect(body.employee_mapping).toEqual({ "2": { employee_uuid: "E-2", job_uuid: "J-2" } });
  expect(body["employee_mapping_2_employee_uuid"]).toBeUndefined();

  show(<Manage />, "/integrations/:provider/manage", "/integrations/gusto/manage");
  expect(await screen.findByLabelText("Sam Example: Gusto employee ID")).toBeTruthy();
  expect(await screen.findByLabelText("Ada Lovelace: Gusto job ID")).toBeTruthy();
  expect(screen.queryByText("Employee mapping")).toBeNull();
  fireEvent.change(screen.getByLabelText(/Company UUID/), { target: { value: "COMP1" } });
  fireEvent.change(screen.getByLabelText("Sam Example: Gusto employee ID"), { target: { value: "EMPLOYEE-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Save configuration" }));
  expect(await screen.findByText("Configuration saved")).toBeTruthy();
});

it("shows the Sage settings as switches, not raw text", async () => {
  show(<Manage />, "/integrations/:provider/manage", "/integrations/sage/manage");
  expect(await screen.findByText("OAuth credentials")).toBeTruthy();
  expect(await screen.findByLabelText("Push Invoices")).toBeTruthy();
  expect(await screen.findByLabelText("Auto Sync")).toBeTruthy();
  expect(document.querySelector("textarea")).toBeNull();
});

function mockSchema(provider: string) {
  // The same shape the program sends for a payroll provider.
  if (provider === "gusto") {
    return {
      fields: [
        { name: "company_uuid", kind: "text", label: "Company UUID", description: "", help: "", placeholder: null, default: null, required: true, options: [], section: "Company" },
        { name: "employee_mapping", kind: "json", label: "Employee mapping", description: "", help: "", placeholder: null, default: null, required: false, options: [], section: "Company" },
      ],
      required: ["company_uuid"],
      sections: [{ title: "Company", description: "", fields: ["company_uuid", "employee_mapping"] }],
      sync_settings: {},
      steps: ["OAuth", "Company", "Review"],
    };
  }
  return { fields: [], required: [], sections: [], sync_settings: {}, steps: [] };
}
