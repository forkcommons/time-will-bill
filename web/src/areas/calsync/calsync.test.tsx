import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { ToastProvider } from "../../kit";
import { MeContext, type Me } from "../../kit/me.ts";
import List from "./List.tsx";
import Detail from "./Detail.tsx";
import CaldavSetup from "./CaldavSetup.tsx";
import IcsSetup from "./IcsSetup.tsx";
import Proposals from "./Proposals.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const admin: Me = {
  user: { id: 1, username: "admin", name: "Admin", is_admin: true },
  permissions: ["manage_settings", "see_prices"],
  modules: ["calendar"],
  settings: {},
};

function show(element: React.ReactNode, path = "*", url = "/") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path, element }], { initialEntries: [url] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={admin}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
}

it("lists the calendar connections and their buttons", async () => {
  show(<List />);
  expect(await screen.findByText("Calendar Integrations")).toBeTruthy();
  expect(await screen.findByText("Team calendar")).toBeTruthy();
  expect(screen.getAllByText("Google Calendar").length).toBeGreaterThan(0);
  expect(screen.getAllByRole("button", { name: "Connect Google Calendar" }).length).toBeGreaterThan(0);
  expect(screen.getAllByRole("button", { name: "Sync now" }).length).toBe(2);
  expect(screen.getAllByRole("button", { name: "Test connection" }).length).toBe(2);
  expect(screen.getAllByRole("button", { name: "Disconnect" }).length).toBe(2);
});

it("shows one connection with its settings and sync history", async () => {
  show(<Detail />, "/calendar/integrations/:id", "/calendar/integrations/1");
  expect(await screen.findByText("Calendar connection")).toBeTruthy();
  expect((await screen.findAllByText("Work Calendar")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Recent sync history")).toBeTruthy();
  expect(screen.getByDisplayValue("primary")).toBeTruthy();
  const sync = screen.getByRole("button", { name: "Sync now" });
  fireEvent.click(sync);
  await waitFor(() => expect(screen.getByText("Sync completed. 1 proposed hours, 2 skipped, 1 exported.")).toBeTruthy());
});

it("fills the CalDAV setup from the saved connection", async () => {
  show(<CaldavSetup />);
  expect(await screen.findByText("CalDAV Calendar Setup")).toBeTruthy();
  expect(await screen.findByDisplayValue("https://mail.example.test/dav")).toBeTruthy();
  expect(screen.getByDisplayValue("ann")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Save Configuration" })).toBeTruthy();
  expect(screen.getAllByRole("button", { name: "Test Connection" }).length).toBeGreaterThan(0);
});

it("offers an ICS feed and an ICS file form", async () => {
  show(<IcsSetup />);
  expect(await screen.findByText("ICS Calendar")).toBeTruthy();
  expect(await screen.findByText("ICS feed")).toBeTruthy();
  expect(screen.getAllByText("ICS file").length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole("button", { name: "Save feed" }));
  expect((await screen.findAllByText("Feed URL is required.")).length).toBeGreaterThan(0);
});

it("accepts and dismisses proposed hours", async () => {
  show(<Proposals />);
  expect(await screen.findByText("Proposed hours")).toBeTruthy();
  expect(await screen.findByText("Client meeting")).toBeTruthy();
  expect(screen.getByText("Board meeting")).toBeTruthy();
  const accepts = screen.getAllByRole("button", { name: "Accept" });
  expect(accepts.length).toBe(2);
  fireEvent.click(accepts[0]!);
  expect(await screen.findByText("Time entry #13")).toBeTruthy();
  const dismiss = screen.getAllByRole("button", { name: "Dismiss" });
  fireEvent.click(dismiss[0]!);
  await waitFor(() => expect(screen.getAllByRole("button", { name: "Accept" }).length).toBe(1));
  fireEvent.click(screen.getByRole("button", { name: "Accept all" }));
  await waitFor(() => expect(screen.queryAllByRole("button", { name: "Accept" }).length).toBe(0));
});

it("shows the server certificate fingerprint and lets an administrator approve it", async () => {
  show(<CaldavSetup />);
  expect(await screen.findByText("CalDAV Calendar Setup")).toBeTruthy();
  expect(await screen.findByText("Server certificate")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Show certificate fingerprint" }));
  expect(await screen.findByText("AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99")).toBeTruthy();
  expect(screen.getByText("mail.example.test:443")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Trust this certificate" }));
  expect(await screen.findByText("The certificate is approved for this server.")).toBeTruthy();
  expect(await screen.findByText("This certificate is approved.")).toBeTruthy();
});
