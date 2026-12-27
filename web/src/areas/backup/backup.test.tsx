import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, problem } from "../../../mock/handle.ts";
import Backups from "./Backups.tsx";
import Restore from "./Restore.tsx";
import { mock } from "./mock.ts";
import { ToastProvider } from "../../kit/overlay.tsx";
import { MeContext, type Me } from "../../kit/me.ts";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const localAdmin: Me = {
  user: { id: 1, username: "admin", name: "Admin", is_admin: true, has_password: true, auth_provider: "local" },
  permissions: ["manage_backups", "manage_settings", "see_prices", "see_costs"],
  modules: ["backup"],
  settings: {},
};

const show = (element: React.ReactNode, me: Me = localAdmin) => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={me}>
        <ToastProvider>
          <RouterProvider router={createMemoryRouter([{ path: "*", element }])} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
};

it("lists the backups and asks before a delete", async () => {
  show(<Backups />);
  expect(await screen.findByText("Backups")).toBeTruthy();
  expect(await screen.findByText("timewillbill_backup_20260304_020000.zip")).toBeTruthy();
  expect(screen.getByText("Important Information")).toBeTruthy();
  fireEvent.click(screen.getAllByRole("button", { name: "Delete" })[0]!);
  expect(await screen.findByText("Confirm Deletion")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Delete Backup" })).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
});

it("creates a backup and shows it in the list", async () => {
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  show(<Backups />);
  expect(await screen.findByText("timewillbill_backup_20260304_020000.zip")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create & Download Backup" }));
  expect(await screen.findByText("timewillbill_backup_20260304_100000.zip")).toBeTruthy();
  expect(click).toHaveBeenCalled();
  click.mockRestore();
});

it("asks for a file before restoring", async () => {
  show(<Restore />);
  expect(await screen.findByText("Restore Backup")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Restore Database" }));
  expect((await screen.findAllByText("Please fill in this field.")).length).toBeGreaterThan(0);
  expect(screen.getByText("Critical Warning")).toBeTruthy();
});

it("says the secret key must be kept too and downloads it after the password", async () => {
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  Object.defineProperty(URL, "createObjectURL", { value: () => "blob:mock", configurable: true });
  Object.defineProperty(URL, "revokeObjectURL", { value: () => {}, configurable: true });
  show(<Backups />);
  expect(await screen.findByText("Keep the secret key")).toBeTruthy();
  expect(screen.getByText(/A backup does not hold the secret.key file/)).toBeTruthy();
  const password = screen.getByLabelText(/Your password/);
  fireEvent.change(password, { target: { value: "a-test-password" } });
  fireEvent.click(screen.getByRole("button", { name: "Download secret.key" }));
  expect(await screen.findByText("secret.key downloaded. Keep it in another place.")).toBeTruthy();
  expect(click).toHaveBeenCalled();
  click.mockRestore();
});

it("offers the old key file or going on without it when the key is another one", async () => {
  const base = mockFetch(mock());
  const body = problem(409, "This backup was made with another secret key. The second step of sign-in and the stored keys of services will not work. Give the old secret.key file, or go on without it.", {
    code: "secret_key_mismatch",
    will_not_work: ["The second step of sign-in: authenticator app codes", "Stored keys of services: mail password, webhook secrets, calendar connections"],
  });
  vi.stubGlobal("fetch", async (path: string | URL, init?: RequestInit) => {
    if (String(path) === "/api/v1/backups/restore") {
      return new Response(JSON.stringify(body.body), { status: body.status, headers: { "content-type": "application/json" } });
    }
    return base(path, init);
  });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RouterProvider router={createMemoryRouter([{ path: "*", element: <Restore /> }])} />
    </QueryClientProvider>,
  );
  expect(await screen.findByText("Restore Backup")).toBeTruthy();
  expect(screen.getByLabelText(/Old secret.key file/)).toBeTruthy();
  expect(screen.getByLabelText(/Go on without the old secret.key file/)).toBeTruthy();
  const fileInput = screen.getAllByLabelText(/Choose a file/)[0]!;
  const archive = new File(["zip"], "backup.zip", { type: "application/zip" });
  fireEvent.change(fileInput, { target: { files: [archive] } });
  fireEvent.click(screen.getByLabelText(/I understand that this will permanently replace/));
  fireEvent.click(screen.getByRole("button", { name: "Restore Database" }));
  expect(await screen.findByText("This backup was made with another secret key")).toBeTruthy();
  expect(screen.getByText(/The second step of sign-in and the stored keys of services will not work/)).toBeTruthy();
  expect(screen.getByText(/The second step of sign-in: authenticator app codes/)).toBeTruthy();
});

it("downloads the secret key without a local password after a fresh company sign-in", async () => {
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  Object.defineProperty(URL, "createObjectURL", { value: () => "blob:mock", configurable: true });
  Object.defineProperty(URL, "revokeObjectURL", { value: () => {}, configurable: true });
  const companyAdmin: Me = {
    user: { id: 1, username: "admin", name: "Admin", is_admin: true, has_password: false, auth_provider: "oidc" },
    permissions: ["manage_backups", "manage_settings", "see_prices", "see_costs"],
    modules: ["backup"],
    settings: {},
  };
  show(<Backups />, companyAdmin);
  expect(await screen.findByText(/Your office signs in with company sign-in/)).toBeTruthy();
  expect(screen.queryByLabelText(/Your password/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Download secret.key" }));
  expect(await screen.findByText("secret.key downloaded. Keep it in another place.")).toBeTruthy();
  expect(click).toHaveBeenCalled();
  click.mockRestore();
});
