import { afterEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { createMemoryRouter, RouterProvider } from "react-router";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { mockFetch, ok } from "../../../mock/handle.ts";
import { MeContext, ToastProvider, type Me } from "../../kit";
import List from "./List.tsx";
import ProfileSettings from "./ProfileSettings.tsx";
import ChangePassword from "./ChangePassword.tsx";
import RoleForm from "./RoleForm.tsx";
import TwoFactor from "./TwoFactor.tsx";
import UserEdit from "./UserEdit.tsx";
import { mock } from "./mock.ts";

const me: Me = {
  user: { id: 1, username: "sam", name: "Sam Example", is_admin: true },
  permissions: ["view_users", "create_users", "edit_users", "delete_users", "manage_roles", "view_permissions", "manage_user_roles", "see_prices", "see_costs"],
  modules: [],
  settings: {},
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (element: React.ReactNode, path = "*", initial = "/") => {
  vi.stubGlobal("fetch", mockFetch(mock()));
  const router = createMemoryRouter([{ path, element }], { initialEntries: [initial] });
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

it("lists people with their roles and actions", async () => {
  show(<List />);
  expect(await screen.findByText("Total Users")).toBeTruthy();
  expect(await screen.findByText("ann")).toBeTruthy();
  expect(await screen.findByText("sam")).toBeTruthy();
  expect(screen.getAllByRole("button", { name: /Actions/ }).length).toBeGreaterThan(0);
  expect(screen.getByRole("link", { name: "Create User" })).toBeTruthy();
});

it("shows a problem of the server when a role has no name", async () => {
  show(<RoleForm />);
  expect(await screen.findByText("Role Name")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Create Role" }));
  expect((await screen.findAllByText("Role name is required")).length).toBeGreaterThan(0);
});

it("enables two-factor sign-in and shows the recovery codes", async () => {
  show(<TwoFactor />);
  expect(await screen.findByText("Set up two-factor authentication")).toBeTruthy();
  expect(await screen.findByText("JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Enter the 6-digit code", { exact: false }), { target: { value: "123456" } });
  fireEvent.click(screen.getByRole("button", { name: "Enable 2FA" }));
  expect(await screen.findByText("Recovery codes")).toBeTruthy();
  expect(await screen.findByText("ABCD-EFGH")).toBeTruthy();
});

it("shows the preference sections and saves one of them", async () => {
  show(<ProfileSettings />);
  expect(await screen.findByText("Profile Information")).toBeTruthy();
  expect(screen.getByText("Regional Settings")).toBeTruthy();
  fireEvent.change(screen.getByLabelText("Full Name", { exact: false }), { target: { value: "Sam B" } });
  fireEvent.click(screen.getAllByRole("button", { name: "Save Settings" })[0]!);
  expect(await screen.findByText("Settings saved successfully")).toBeTruthy();
});

it("opens the reset password page from a link", async () => {
  const { default: ResetPassword } = await import("../../app/pages/ResetPassword.tsx");
  show(<ResetPassword />, "/reset-password/:token", "/reset-password/abc");
  expect(await screen.findByLabelText("New password", { exact: false })).toBeTruthy();
  fireEvent.change(screen.getByLabelText("New password", { exact: false }), { target: { value: "new-password-1" } });
  fireEvent.change(screen.getByLabelText("Confirm password", { exact: false }), { target: { value: "new-password-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Update password" }));
  expect(await screen.findByText("Your password has been updated. You can now sign in.")).toBeTruthy();
});

it("changes a required password from /me, not from /profile", async () => {
  const forced: Me = {
    ...me,
    user: {
      id: 1,
      username: "sam",
      name: "Sam Example",
      is_admin: false,
      password_change_required: true,
      has_password: true,
      auth_provider: "local",
    },
  };
  vi.stubGlobal(
    "fetch",
    mockFetch([
      ["GET", "/api/v1/me", () => ok(forced)],
      ["POST", "/api/v1/auth/change-password", () => ok({ ok: true })],
    ]),
  );
  const router = createMemoryRouter([{ path: "/change-password", element: <ChangePassword /> }], { initialEntries: ["/change-password"] });
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MeContext.Provider value={forced}>
        <ToastProvider>
          <RouterProvider router={router} />
        </ToastProvider>
      </MeContext.Provider>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("You must change your password before continuing.")).toBeTruthy();
  expect(await screen.findByLabelText("Current Password", { exact: false })).toBeTruthy();
  fireEvent.change(screen.getByLabelText(/^Current Password/), { target: { value: "a-test-password" } });
  fireEvent.change(screen.getByLabelText(/^New Password/), { target: { value: "new-password-1" } });
  fireEvent.change(screen.getByLabelText(/^Confirm New Password/), { target: { value: "new-password-1" } });
  fireEvent.click(screen.getByRole("button", { name: "Change Password" }));
  expect(await screen.findByText("Password changed successfully. You can now continue.")).toBeTruthy();
});

it("shows the reminder time and the cost rate controls on the person page", async () => {
  show(<UserEdit />, "/admin/users/:id", "/admin/users/1");
  expect(await screen.findByDisplayValue("sam")).toBeTruthy();
  expect(await screen.findByLabelText("Remind me to log time")).toBeTruthy();
  expect(await screen.findByText("What this person costs")).toBeTruthy();
  expect(await screen.findByText("Cost per hour")).toBeTruthy();
  expect(screen.getByRole("button", { name: "Remove" })).toBeTruthy();
});
