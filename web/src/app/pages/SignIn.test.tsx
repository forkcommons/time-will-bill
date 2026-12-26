import { afterEach, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import SignIn, { safeNext } from "./SignIn.tsx";

afterEach(() => {
  cleanup();
  localStorage.clear();
  window.history.replaceState({}, "", "/");
  vi.unstubAllGlobals();
});

const renderSignIn = (routes: MockRoute[]) => {
  localStorage.setItem("twb.language", "en");
  vi.stubGlobal("fetch", mockFetch(routes));
  const router = createMemoryRouter([{ path: "*", element: <SignIn /> }], { initialEntries: ["/sign-in"] });
  return render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
};

const setupAndProviders: MockRoute[] = [
  ["GET", "/api/v1/setup/state", () => ok({ needed: false })],
];

it("offers the SSO sign-in when the office uses OIDC and hides the local password form", async () => {
  const calls: string[] = [];
  const inner = mockFetch([
    ...setupAndProviders,
    ["GET", "/api/v1/auth/providers", () => ok({
      auth_method: "oidc",
      includes_local: false,
      includes_ldap: false,
      includes_oidc: true,
      includes_saml: false,
      requires_password_form: false,
      allows_passwordless_login: false,
      forgot_password_available: false,
      oidc_configured: true,
      ldap_enabled: false,
      saml_enabled: false,
    })],
  ]);
  localStorage.setItem("twb.language", "en");
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push(String(path));
    return inner(path, init);
  });
  const router = createMemoryRouter([{ path: "*", element: <SignIn /> }], { initialEntries: ["/sign-in"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  const link = await screen.findByRole("link", { name: "Sign in with OpenID Connect" });
  expect(link.getAttribute("href")).toBe("/login/oidc");
  await waitFor(() => expect(calls.some((c) => c.includes("/api/v1/auth/providers"))).toBe(true));
  expect(screen.queryByLabelText("Password")).toBeNull();
});

it("keeps the address after sign-in inside this program", () => {
  expect(safeNext("/projects/2?x=1")).toBe("/projects/2?x=1");
  expect(safeNext("/")).toBe("/");
  for (const bad of [
    null,
    "",
    "//evil.test",
    "/\\evil.test",
    "https://evil.test",
    "/%0a/x",
    "/\t/evil.test",
    "/%2F%2Fevil.test",
    "/http://evil.test",
    "javascript:alert(1)",
  ]) {
    expect(safeNext(bad), String(bad)).toBe("/");
  }
});

it("signs an administrator in with the one-time link from the setup-link command", async () => {
  let posted: unknown = null;
  window.history.replaceState({}, "", "/sign-in#recovery=one-time-code");
  const routes: MockRoute[] = [
    ...setupAndProviders,
    ["GET", "/api/v1/auth/providers", () => ok({
      auth_method: "oidc",
      includes_local: false,
      includes_ldap: false,
      includes_oidc: true,
      includes_saml: false,
      requires_password_form: false,
      allows_passwordless_login: false,
      forgot_password_available: false,
      oidc_configured: true,
      ldap_enabled: false,
      saml_enabled: false,
    })],
    ["POST", "/api/v1/auth/recovery", ({ body }) => {
      posted = body;
      return ok({ user: { id: 1, username: "boss" } });
    }],
  ];
  const calls: string[] = [];
  const inner = mockFetch(routes);
  localStorage.setItem("twb.language", "en");
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    calls.push(String(path));
    if (String(path).includes("/api/v1/setup/state")) return ok({ needed: false });
    return inner(path, init);
  });
  const router = createMemoryRouter([{ path: "*", element: <SignIn /> }], { initialEntries: ["/sign-in"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await waitFor(() => expect(posted).toEqual({ code: "one-time-code" }));
  // The code is taken out of the address bar.
  expect(window.location.hash).not.toContain("recovery");
  expect(calls.some((c) => c.includes("/api/v1/auth/recovery"))).toBe(true);
});
