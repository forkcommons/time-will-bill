import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok } from "../../../mock/handle.ts";
import { MeContext, SettingsPage, ToastProvider, msg, type Me, type SettingsPageDef } from "../../kit";
import System from "./System.tsx";
import Network from "./Network.tsx";
import Diagnostics from "./Diagnostics.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: [],
  modules: [],
  settings: {},
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("shows the proxy warning and failed events with Try again", async () => {
  const routes = mock().filter(([method, path]) => !(method === "GET" && path === "/api/v1/system/status") && !(method === "POST" && path === "/api/v1/system/events/:id/retry"));
  routes.push(
    ["GET", "/api/v1/system/status", () => ok({
      warnings: ["A proxy at 127.0.0.1 sends requests, but it is not in the list of trusted proxies."],
      failed_events: [{ id: 4, name: "invoice.paid", at: "2026-03-04T10:00:00Z", listener: "activity:*", error: "not now" }],
    })],
    ["POST", "/api/v1/system/events/:id/retry", () => ok({ ok: true })],
  );
  vi.stubGlobal("fetch", mockFetch(routes));
  const router = createMemoryRouter([{ path: "/settings/system", element: <System /> }], { initialEntries: ["/settings/system"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByText(/A proxy at 127.0.0.1/)).toBeTruthy();
  expect(await screen.findByText("invoice.paid")).toBeTruthy();
  expect(screen.getByText("not now")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: /Try again/ }));
  expect(await screen.findByText("The event is ready to try again.")).toBeTruthy();
});

it("shows the network and diagnostics pages for administrators with plain words", async () => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const renderPage = (element: React.ReactNode, id: string) => {
    const router = createMemoryRouter([{ path: `/settings/${id}`, element }], { initialEntries: [`/settings/${id}`] });
    return render(
      <QueryClientProvider client={new QueryClient()}>
        <MeContext.Provider value={me}>
          <ToastProvider>
            <RouterProvider router={router} />
          </ToastProvider>
        </MeContext.Provider>
      </QueryClientProvider>,
    );
  };
  renderPage(<Network />, "network");
  expect(await screen.findByText("Allow calls to addresses in your own network")).toBeTruthy();
  expect(screen.getByText(/Turn it on only when you trust those servers/)).toBeTruthy();
  cleanup();
  renderPage(<Diagnostics />, "diagnostics");
  expect(await screen.findByText("Log SQL statements slower than milliseconds (0 = off)")).toBeTruthy();
  expect(screen.getByText(/never the values/)).toBeTruthy();
});

it("gives each secret field a Clear button that sends null", async () => {
  const calls: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    mockFetch([
      ["GET", "/api/v1/settings/demo", () => ok({ api_key: "", name: "Example" })],
      [
        "PUT",
        "/api/v1/settings/demo",
        ({ body }) => {
          calls.push(body);
          return ok({ api_key: "", name: "Example" });
        },
      ],
    ]),
  );
  const page: SettingsPageDef = {
    id: "demo",
    title: msg("Demo"),
    scope: "office",
    path: "/api/v1/settings/demo",
    fields: () => [
      { name: "api_key", label: "API key", type: "password" },
      { name: "name", label: "Name", type: "text" },
    ],
  };
  const router = createMemoryRouter([{ path: "/settings/demo", element: <SettingsPage page={page} /> }], { initialEntries: ["/settings/demo"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByLabelText("API key")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Clear API key" }));
  expect(await screen.findByText("Cleared")).toBeTruthy();
  expect(calls).toEqual([{ api_key: null }]);
});
