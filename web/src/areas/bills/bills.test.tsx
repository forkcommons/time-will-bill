import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import Approvals from "./Approvals.tsx";
import Detail from "./Detail.tsx";
import List from "./List.tsx";
import New from "./New.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["see_prices", "see_costs"],
  modules: ["invoices", "invoice_approvals"],
  settings: { currency: "EUR", timezone: "UTC", date_format: "YYYY-MM-DD", time_format: "24h", week_start_day: 1 },
};

const show = (path: string, at: string, element: React.ReactNode, routes: MockRoute[] = mock()) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [at] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists the invoices with their sums", async () => {
  show("/invoices", "/invoices", <List />);
  expect(await screen.findByText("Total Invoices")).toBeTruthy();
  expect(await screen.findByText("INV-000002")).toBeTruthy();
  // An overpaid bill shows 0 to pay and names the excess.
  expect((await screen.findAllByText(/Paid more than the bill/)).length).toBeGreaterThan(0);
});

it("lets a draft be edited and keeps a sent one closed", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  expect(await screen.findByRole("button", { name: "Add line" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Mark sent" }));
  expect(await screen.findByRole("button", { name: "Make a link" }).catch(() => screen.findByRole("button", { name: "Copy link" }))).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Add line" })).toBeNull();
});

it("offers the unbilled work of the client, ticked", async () => {
  show("/invoices/new", "/invoices/new?client_id=1", <New />);
  expect(await screen.findByRole("checkbox", { name: "Call with the port office" })).toBeTruthy();
});

it("asks before it sends a printed number the client already has", async () => {
  show("/invoices/:id", "/invoices/5", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Mark sent" }));
  expect(await screen.findByText("Number already used")).toBeTruthy();
  expect(screen.getByText(/Send it out with the same number anyway/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Use the number anyway" }));
  expect(await screen.findByText("Sent")).toBeTruthy();
});

it("puts the line text back to the layout default with Reset", async () => {
  show("/invoices/new", "/invoices/new?client_id=1", <New />);
  const field = (await screen.findByLabelText("Text of the lines")) as HTMLInputElement;
  fireEvent.change(field, { target: { value: "my own {note}" } });
  fireEvent.click(screen.getByRole("button", { name: "Reset" }));
  expect(field.value).toBe("{task}");
});

it("asks before a draft goes back to step 1 and can stay on the draft", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Back to step 1" }));
  expect(await screen.findByText("Back to step 1?")).toBeTruthy();
  expect(screen.getByText(/go back to Unbilled/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Stay on the draft" }));
  expect(screen.queryByText("Back to step 1?")).toBeNull();
});

it("offers the next free number when the typed one is taken", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter(
    [
      { path: "/invoices/new", element: <New /> },
      { path: "/invoices/:id", element: <div>Opened bill</div> },
    ],
    { initialEntries: ["/invoices/new?client_id=1"] },
  );
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ToastProvider>
        <RouterProvider router={router} />
      </ToastProvider>
    </QueryClientProvider>,
  );
  const number = (await screen.findByLabelText("Invoice number")) as HTMLInputElement;
  fireEvent.change(number, { target: { value: "TAKEN-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Invoice" }));
  expect(await screen.findByText(/Number already taken by INV-000001/)).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Use next free: TAKEN-1-2" }));
  expect(await screen.findByText("Opened bill")).toBeTruthy();
});

it("shows the new entries of the period and adds them to matching lines", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  expect(await screen.findByText("1 new entry in this invoice's period")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Show" }));
  expect(await screen.findByText("Call with the port office")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Add to matching lines" }));
  expect(await screen.findByText("Added to the invoice")).toBeTruthy();
});

it("asks before it deletes a bill line", async () => {
  show("/invoices/:id", "/invoices/1", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Delete" }));
  expect(await screen.findByText("Delete line")).toBeTruthy();
  expect(screen.queryByText("Line deleted")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByText("Delete line")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Delete" }));
  const dialog = await screen.findByRole("dialog");
  fireEvent.click(within(dialog).getByRole("button", { name: "Delete" }));
  expect(await screen.findByText("Line deleted")).toBeTruthy();
});

it("asks before it deletes a picture on a bill", async () => {
  const picture = {
    id: 9, invoice_id: 1, filename: "logo.png", original_filename: "logo.png", file_size: 1024, mime_type: "image/png",
    position_x: 10, position_y: 10, width: 40, height: null, opacity: 1, z_index: 0, uploaded_by: 1,
    uploaded_at: "2026-03-01T08:00:00Z", file_extension: ".png", is_image: true, file_size_display: "1 KB", file_size_kb: 1, file_size_mb: 0,
  };
  const routes: MockRoute[] = [["GET", "/api/v1/invoices/:id/images", () => ({ status: 200, body: { images: [picture] } })], ...mock()];
  show("/invoices/:id", "/invoices/1", <Detail />, routes);
  expect(await screen.findByText("logo.png")).toBeTruthy();
  const deletes = screen.getAllByRole("button", { name: "Delete" });
  fireEvent.click(deletes[deletes.length - 1]!);
  expect(await screen.findByText("Delete picture")).toBeTruthy();
  expect(screen.queryByText("Picture removed")).toBeNull();
});

it("does not say the status changed when a repeated printed number asks first", async () => {
  show("/invoices/:id", "/invoices/5", <Detail />);
  fireEvent.click(await screen.findByRole("button", { name: "Mark sent" }));
  expect(await screen.findByText("Number already used")).toBeTruthy();
  expect(screen.queryByText("Status updated")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Use the number anyway" }));
  expect(await screen.findByText("Status updated")).toBeTruthy();
  expect(await screen.findByText("Sent")).toBeTruthy();
});

it("shows the real stage number and offers approval to the current approver", async () => {
  show("/invoice-approvals", "/invoice-approvals", <Approvals />);
  expect(await screen.findByText(/Stage 1 of 1/)).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Approve" })).toBeTruthy();
});

it("offers the UBL file and the electronic bill send buttons of the e-invoice settings", async () => {
  const einvoice = {
    invoice_id: 2, number: "INV-000002", status: "sent", currency_code: "EUR",
    peppol_enabled: true, peppol_recipient_ready: true, peppol_compliant: false,
    sdi_enabled: true, sdi_recipient_ready: true, peppol_history: [], sdi_history: [], peppol_compliance_warnings: [],
  };
  const routes: MockRoute[] = [
    ["GET", "/api/v1/invoices/:id/einvoice", () => ok(einvoice)],
    ["POST", "/api/v1/invoices/:id/send-peppol", () => ok({ success: true, message: "Invoice sent via Peppol" })],
    ...mock(),
  ];
  show("/invoices/:id", "/invoices/2", <Detail />, routes);
  expect(await screen.findByText("Download UBL")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Send via Peppol" }));
  expect(await screen.findByText("Send this invoice via Peppol?")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Send" }));
  expect(await screen.findByText("Invoice sent via Peppol")).toBeTruthy();
});
