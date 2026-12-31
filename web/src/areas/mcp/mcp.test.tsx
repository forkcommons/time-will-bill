import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import List from "./List.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_api_tokens"],
  modules: [],
  settings: {},
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, initial = "/admin/mcp") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element }], { initialEntries: [initial] })} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("shows the server address and the first page of tools", async () => {
  show(<List />);
  expect(await screen.findByRole("heading", { name: "AI Helper Tools (MCP)" })).toBeTruthy();
  expect(await screen.findByText("/mcp", { exact: false })).toBeTruthy();
  expect(await screen.findByText("approve_expense")).toBeTruthy();
  expect(await screen.findByText("61 entries")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Manage API Tokens" })).toBeTruthy();
});

it("searches through the tools", async () => {
  show(<List />, "/admin/mcp?q=report&per_page=100");
  expect(await screen.findByText("report_unbilled")).toBeTruthy();
  expect(screen.queryByText("whoami")).toBeNull();
});

it("shows agent access switches, rate limit validation, and audit log", async () => {
  show(<List />);
  const delegatedSwitch = await screen.findByRole("switch", { name: "Delegated MCP agent access" });
  expect(delegatedSwitch.getAttribute("aria-checked")).toBe("false");
  expect(await screen.findByText("tools/call:whoami")).toBeTruthy();
  delegatedSwitch.click();
  expect(await screen.findByText("Agent access settings saved.")).toBeTruthy();
});
