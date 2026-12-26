import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok, type MockRoute } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import Create from "./Create.tsx";
import List from "./List.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["manage_api_tokens"],
  modules: [],
  settings: { api_token_default_expiry_days: "90" },
};

const userChoices: MockRoute = ["GET", "/api/v1/users/choices", () => ok({
  items: [
    { id: 1, username: "sam", name: "Sam Example" },
    { id: 2, username: "max", name: "Max Manager" },
  ],
})];

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, initial = "/admin/api-tokens") => {
  vi.stubGlobal("fetch", mockFetch([...mock(), userChoices]));
  const router = createMemoryRouter([{ path: "*", element }], { initialEntries: [initial] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists the tokens with their user, scopes and status", async () => {
  show(<List />);
  expect(await screen.findByText("Mobile app")).toBeTruthy();
  expect(screen.getByText("For the phone app")).toBeTruthy();
  expect(screen.getByText("Reporting")).toBeTruthy();
  expect(screen.getByText("Old key")).toBeTruthy();
  expect(screen.getByText("Expired")).toBeTruthy();
  expect(screen.getByText("42 uses")).toBeTruthy();
  expect(screen.getByRole("link", { name: "Create Token" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Open API documentation" })).toBeTruthy();
});

it("asks before a token is deactivated", async () => {
  show(<List />);
  expect(await screen.findByText("Mobile app")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Deactivate" })[0]!);
  expect(await screen.findByText("Deactivate Token")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Deactivate" }).at(-1)!);
  expect(await screen.findByText("Token deactivated successfully")).toBeTruthy();
});

it("creates a token and shows its text once", async () => {
  show(<Create />, "/admin/api-tokens/new");
  const name = await screen.findByLabelText("Name", { exact: false });
  fireEvent.change(name, { target: { value: "Desktop app" } });
  fireEvent.click(screen.getByLabelText("View projects"));
  fireEvent.click(screen.getByRole("button", { name: "Create Token" }));
  expect(await screen.findByText("API Token Created")).toBeTruthy();
  const value = screen.getByLabelText("Your API Token", { exact: false }) as HTMLInputElement;
  expect(value.value.startsWith("tt_mock_")).toBe(true);
  expect(screen.getByText("Copy this token now. You will not see it again.")).toBeTruthy();
  expect(screen.getByRole("link", { name: "I've Saved My Token" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Copy" }));
  expect(await screen.findByText("Token copied to clipboard!")).toBeTruthy();
});

it("shows the required field texts when the form is sent empty", async () => {
  show(<Create />, "/admin/api-tokens/new");
  await screen.findByLabelText("Name", { exact: false });
  fireEvent.click(screen.getByRole("button", { name: "Create Token" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
});

it("says the true default end and sends 0 for never expires", async () => {
  const base = mockFetch([...mock(), userChoices]);
  const sent: Record<string, unknown>[] = [];
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    if (init?.method === "POST" && String(path) === "/api/v1/api-tokens") {
      sent.push(JSON.parse(String(init.body)) as Record<string, unknown>);
    }
    return base(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider
            router={createMemoryRouter([{ path: "*", element: <Create /> }], { initialEntries: ["/admin/api-tokens/new"] })}
          />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Leave empty to use the office default of 90 days.")).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/^Name/), { target: { value: "Never key" } });
  fireEvent.click(screen.getByLabelText("View projects"));
  fireEvent.click(screen.getByLabelText("Never expires"));
  fireEvent.click(screen.getByRole("button", { name: "Create Token" }));
  expect(await screen.findByText("API Token Created")).toBeTruthy();
  expect(sent.length).toBe(1);
  expect(sent[0]!.expires_days).toBe(0);
});
