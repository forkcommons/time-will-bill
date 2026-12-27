import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import LdapPage from "./LdapPage.tsx";
import Overview from "./Overview.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, routes: MockRoute[]) => {
  vi.stubGlobal("fetch", mockFetch(routes));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element }], { initialEntries: ["/"] })} />
    </QueryClientProvider>,
  );
};

it("asks before no-password sign-in is switched on and explains it plainly", async () => {
  let saved: unknown = null;
  const routes = mock().map((r): MockRoute => {
    if (r[0] === "PUT" && r[1] === "/api/v1/settings/sso_ldap") {
      return ["PUT", r[1], ({ body }) => {
        saved = body;
        return ok(body);
      }];
    }
    return r;
  });
  const calls: string[] = [];
  const inner = mockFetch(routes);
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push(String(path));
    return inner(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element: <LdapPage /> }], { initialEntries: ["/"] })} />
    </QueryClientProvider>,
  );
  const method = await screen.findByRole("combobox");
  expect(screen.getByText(/a local password does not sign in/)).toBeTruthy();
  fireEvent.change(method, { target: { value: "none" } });
  const before = calls.filter((c) => c === "/api/v1/settings/sso_ldap").length;
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Sign in without a password?")).toBeTruthy();
  expect(screen.getByText(/anyone who types the user name of an active person signs in without a password/)).toBeTruthy();
  expect(saved).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Turn it on" }));
  await waitFor(() => expect(saved).not.toBeNull());
  expect((saved as { auth_method?: string }).auth_method).toBe("none");
  expect(calls.length).toBeGreaterThan(before);
});

it("Overviews the way back with the setup-link command in plain words", async () => {
  show(<Overview />, mock());
  expect(await screen.findByText(/one-time sign-in link on the computer that runs Time Will Bill/)).toBeTruthy();
});
