import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Inbox from "./Inbox.tsx";
import Invoice from "./Invoice.tsx";
import Setup from "./Setup.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_settings", "send_invoices", "see_prices"],
  modules: ["invoices"],
  settings: {
    currency: "EUR",
    language: "en",
    theme: "light",
    timezone: "UTC",
    date_format: "YYYY-MM-DD",
    time_format: "24h",
    hours_format: "decimal",
  },
};

const show = (element: React.ReactNode, path = "*") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={admin}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [path === "/einvoice/invoice/:id" ? "/einvoice/invoice/1" : "/"] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the inbox, opens a document and polls for new ones", async () => {
  show(<Inbox />);
  expect(await screen.findByRole("heading", { name: "E-invoices", level: 1 })).toBeTruthy();
  expect(await screen.findAllByText("SUP-42")).toBeTruthy();
  fireEvent.click((await screen.findAllByRole("button", { name: "View" }))[0]!);
  expect(await screen.findByText("Download UBL")).toBeTruthy();
  expect(await screen.findByText("UBL preview")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Back" }));
  fireEvent.click(screen.getByRole("button", { name: "Poll now" }));
  expect(await screen.findByText("Peppol inbox poll finished: 1 fetched, 1 new, 0 updated.")).toBeTruthy();
});

it("shows the e-invoice page of a bill with its history and actions", async () => {
  show(<Invoice />, "/einvoice/invoice/:id");
  expect(await screen.findByRole("heading", { name: "E-invoice", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Peppol history")).toBeTruthy();
  expect(await screen.findByText("SDI history")).toBeTruthy();
  expect(await screen.findByText("Send via Peppol")).toBeTruthy();
  expect(await screen.findByText("Download XRechnung")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
  expect(await screen.findByText("Transmission status refreshed")).toBeTruthy();
});

it("shows the Peppol setup wizard and checks the bridge", async () => {
  show(<Setup />);
  expect(await screen.findByRole("heading", { name: "Peppol Setup Wizard", level: 1 })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Check bridge" }));
  expect(await screen.findByText("Bridge OK (generic_custom)")).toBeTruthy();
  expect(await screen.findByRole("button", { name: "Send test via Peppol" })).toBeTruthy();
});
