import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Compliance from "./Compliance.tsx";
import Geofences from "./Geofences.tsx";
import Reports from "./Reports.tsx";
import { mock } from "./mock.ts";

const base: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: false },
  permissions: [],
  modules: ["workday", "mileage"],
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

const admin: Me = {
  ...base,
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_settings"],
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function show(element: React.ReactNode, me: Me = base, initial = "/", route = "*") {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path: route, element }], { initialEntries: [initial] });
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

it("lists the geofences, changes one, creates one and deletes one after asking", async () => {
  show(<Geofences />, admin, "/belgium/geofences");
  expect(await screen.findByRole("heading", { name: "Geofences", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Main depot")).toBeTruthy();
  expect(await screen.findByText("North yard")).toBeTruthy();
  expect(screen.getByText("Inactive")).toBeTruthy();

  // Edit North yard in the dialog.
  const editButtons = screen.getAllByRole("button", { name: "Edit" });
  fireEvent.click(editButtons[1]!);
  const editDialog = await screen.findByRole("dialog");
  const name = within(editDialog).getByLabelText("Name", { exact: false }) as HTMLInputElement;
  fireEvent.change(name, { target: { value: "South yard" } });
  fireEvent.click(within(editDialog).getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Geofence updated")).toBeTruthy();
  expect(await screen.findByText("South yard")).toBeTruthy();

  // Create a new geofence.
  fireEvent.change(screen.getByLabelText("Name", { exact: false }), { target: { value: "New gate" } });
  fireEvent.change(screen.getByLabelText("Latitude", { exact: false }), { target: { value: "50.1" } });
  fireEvent.change(screen.getByLabelText("Longitude", { exact: false }), { target: { value: "4.1" } });
  fireEvent.click(screen.getByRole("button", { name: "Create Geofence" }));
  expect(await screen.findByText("Geofence created")).toBeTruthy();
  expect(await screen.findByText("New gate")).toBeTruthy();

  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  const deleteDialog = await screen.findByRole("dialog");
  expect(within(deleteDialog).getByText("Delete this geofence?")).toBeTruthy();
  expect(within(deleteDialog).getByText(/The geofence Main depot will be removed/)).toBeTruthy();
  fireEvent.click(within(deleteDialog).getByRole("button", { name: "Delete" }));
  expect(await screen.findByText("Geofence deleted")).toBeTruthy();
  await waitFor(() => expect(screen.queryByText("Main depot")).toBeNull());
});

it("shows the attendance report, the labor compliance export and the compliance tables", async () => {
  show(<Reports />, base, "/belgium/reports");
  expect(await screen.findByRole("heading", { name: "Attendance reports", level: 1 })).toBeTruthy();
  expect((await screen.findAllByText("Ann Example")).length).toBeGreaterThan(0);
  expect(await screen.findByText("Belgium Attendance CSV")).toBeTruthy();
  expect(await screen.findByText("Compliance audit events")).toBeTruthy();
  expect(await screen.findByText("Fixed the leave time")).toBeTruthy();
  expect(await screen.findByText("Locked periods")).toBeTruthy();
  expect(await screen.findByText("Month end")).toBeTruthy();

  // Switch the labor preset to EU WTD: the weekly row with its overtime and earning code.
  const preset = (await screen.findByLabelText("Preset", { exact: false })) as HTMLSelectElement;
  await waitFor(() => expect(preset.options.length).toBeGreaterThan(1));
  fireEvent.change(preset, { target: { value: "eu-wtd" } });
  fireEvent.click(screen.getByRole("button", { name: "Show export" }));
  expect(await screen.findByText("OVER_LIMIT")).toBeTruthy();
  expect((await screen.findAllByText("Overtime")).length).toBeGreaterThan(0);
});

it("applies the Belgium rules and saves and tests the Slack attendance connection", async () => {
  show(<Compliance />, admin, "/belgium/compliance");
  expect(await screen.findByRole("heading", { name: "Belgium attendance rules and Slack", level: 1 })).toBeTruthy();
  expect(await screen.findByText("Own rules")).toBeTruthy();
  expect(await screen.findByText("Slack Attendance")).toBeTruthy();

  fireEvent.click(screen.getByRole("button", { name: "Use Belgium rules" }));
  expect(await screen.findByText("Belgium rules applied")).toBeTruthy();
  expect((await screen.findAllByText("Belgium")).length).toBeGreaterThan(0);

  fireEvent.change(screen.getByLabelText(/Bot token/), { target: { value: "xoxb-example-token" } });
  fireEvent.change(screen.getByLabelText("Signing secret", { exact: false }), {
    target: { value: "example-signing-secret" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect(await screen.findByText("Connected")).toBeTruthy();
  fireEvent.click(await screen.findByRole("button", { name: "Send test message" }));
  expect(await screen.findByText("Test message sent")).toBeTruthy();
  expect(screen.getByText(/\/api\/integrations\/slack\/attendance/)).toBeTruthy();
});
