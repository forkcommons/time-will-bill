import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch } from "../../../mock/handle.ts";
import OAuthApps from "./OAuthApps.tsx";
import OAuthConsent from "./OAuthConsent.tsx";
import OidcUser from "./OidcUser.tsx";
import OidcWizard from "./OidcWizard.tsx";
import Overview from "./Overview.tsx";
import { mock } from "./mock.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path: string, url = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path, element }], { initialEntries: [url] })} />
    </QueryClientProvider>,
  );
};

it("shows the sign-in method and the state of every service", async () => {
  show(<Overview />, "*");
  expect(await screen.findByText("Single sign-on")).toBeTruthy();
  expect(await screen.findByText("OpenID Connect")).toBeTruthy();
  expect(await screen.findByText("LDAP")).toBeTruthy();
  expect(await screen.findByText("SAML")).toBeTruthy();
  expect(await screen.findByText("SCIM user provisioning")).toBeTruthy();
  expect(await screen.findByText("OpenID Connect only")).toBeTruthy();
});

it("lets an admin create an OAuth application and shows the secret once", async () => {
  show(<OAuthApps />, "*");
  expect(await screen.findByText("Example reporting tool")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Name", { exact: false }), { target: { value: "New tool" } });
  fireEvent.click(screen.getByRole("button", { name: "Create" }));
  expect(await screen.findByText("Client secret (shown once)")).toBeTruthy();
  expect(await screen.findByText("mock-secret-shown-once")).toBeTruthy();
  expect(screen.getAllByText("New tool").length).toBeGreaterThan(0);
});

it("explains an incomplete consent link and shows a complete one", async () => {
  show(<OAuthConsent />, "*", "/oauth/consent");
  expect(await screen.findByText("This sign-in link is not complete. Start again from the application that sent you here.")).toBeTruthy();
  cleanup();
  show(
    <OAuthConsent />,
    "*",
    "/oauth/consent?client_id=tt_app_example&redirect_uri=https%3A%2F%2Fexample.test%2Fcb&response_type=code&scope=read%3Aprojects&state=s1&code_challenge=abc&code_challenge_method=S256",
  );
  expect(await screen.findByText("Example tool")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Approve" })).toBeTruthy();
});

it("shows an OIDC user and the wizard test connection", async () => {
  show(<OidcUser />, "/admin/sso/oidc/users/:id", "/admin/sso/oidc/users/1");
  expect(await screen.findByText("alice")).toBeTruthy();
  expect(await screen.findByText("OIDC user details")).toBeTruthy();
  cleanup();
  show(<OidcWizard />, "*");
  expect(await screen.findByText("OpenID Connect setup wizard")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Client secret", { exact: false }), { target: { value: "typed-secret" } });
  fireEvent.click(screen.getByRole("button", { name: "Next" }));
  expect(await screen.findByText("Test connection")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Test Connection" }));
  expect(await screen.findByText("https://idp.example.com/authorize")).toBeTruthy();
});
