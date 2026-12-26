import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MeContext, ToastProvider, type Me } from "../../kit";
import { mockFetch } from "../../../mock/handle.ts";
import Monitoring from "./Monitoring.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_telemetry"],
  modules: [],
  settings: { currency: "EUR", language: "en", theme: "light", timezone: "UTC" },
};

const show = () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element: <Monitoring /> }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows what is off and saves an OpenTelemetry address", async () => {
  show();
  expect(await screen.findByText("What is on now")).toBeTruthy();
  expect(screen.getAllByText("Not set").length).toBeGreaterThan(0);
  expect(screen.getAllByText("Off").length).toBeGreaterThan(0);
  const address = screen.getByLabelText(/OpenTelemetry address/);
  fireEvent.change(address, { target: { value: "https://otel.example.com/otlp" } });
  fireEvent.change(screen.getByLabelText(/OpenTelemetry token/), { target: { value: "secret" } });
  fireEvent.change(screen.getByLabelText(/Export interval/), { target: { value: "30000" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved")).toBeTruthy();
  expect(await screen.findByText("https://otel.example.com/otlp")).toBeTruthy();
  expect(screen.getAllByText("On").length).toBeGreaterThanOrEqual(2);
});

it("keeps a wrong interval at the field", async () => {
  show();
  const interval = await screen.findByLabelText(/Export interval/);
  fireEvent.change(interval, { target: { value: "0" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect((await screen.findAllByText("Enter a number from 1 to 86400000.")).length).toBeGreaterThan(0);
});

it("clears a saved secret after asking first", async () => {
  show();
  fireEvent.change(await screen.findByLabelText(/OpenTelemetry token/), { target: { value: "secret-token" } });
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved")).toBeTruthy();
  const trigger = await screen.findByRole("button", { name: "Clear OpenTelemetry token" });
  fireEvent.click(trigger);
  expect(await screen.findByText("Clear the OpenTelemetry token?")).toBeTruthy();
  // Cancelling keeps the token and the button.
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(screen.queryByText("Clear the OpenTelemetry token?")).toBeNull();
  expect(screen.getByRole("button", { name: "Clear OpenTelemetry token" })).toBeTruthy();
  // Clearing asks once more and then removes it.
  fireEvent.click(screen.getByRole("button", { name: "Clear OpenTelemetry token" }));
  fireEvent.click(await screen.findByRole("button", { name: "Clear" }));
  expect(await screen.findByText("Cleared")).toBeTruthy();
  expect(screen.queryByRole("button", { name: "Clear OpenTelemetry token" })).toBeNull();
});
