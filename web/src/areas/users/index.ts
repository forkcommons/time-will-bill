import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/admin/users", permission: "view_users", load: () => import("./List.tsx") },
  { path: "/admin/users/new", permission: "create_users", load: () => import("./CreateUser.tsx") },
  { path: "/admin/users/:id", permission: "edit_users", sample: "/admin/users/1", load: () => import("./UserEdit.tsx") },
  { path: "/admin/users/:id/roles", permission: ["manage_user_roles", "manage_roles"], sample: "/admin/users/1/roles", load: () => import("./UserRoles.tsx") },
  { path: "/admin/users/:id/see-as", permission: "view_users", sample: "/admin/users/1/see-as", load: () => import("./SeeAs.tsx") },
  { path: "/admin/roles", permission: ["manage_roles", "view_permissions"], load: () => import("./Roles.tsx") },
  { path: "/admin/roles/new", permission: "manage_roles", load: () => import("./RoleForm.tsx") },
  { path: "/admin/roles/:id", permission: ["manage_roles", "view_permissions"], sample: "/admin/roles/1", load: () => import("./RoleDetail.tsx") },
  { path: "/admin/roles/:id/edit", permission: "manage_roles", sample: "/admin/roles/1/edit", load: () => import("./RoleForm.tsx") },
  { path: "/admin/permissions", permission: ["view_permissions", "manage_roles"], load: () => import("./Permissions.tsx") },
  { path: "/profile", load: () => import("./Profile.tsx") },
  { path: "/profile/edit", load: () => import("./ProfileEdit.tsx") },
  { path: "/profile/2fa", load: () => import("./TwoFactor.tsx") },
  { path: "/change-password", load: () => import("./ChangePassword.tsx") },
  { path: "/settings/profile", load: () => import("./ProfileSettings.tsx") },
];

export const menu: Area["menu"] = [
  { id: "users", group: "office", label: msg("Users"), to: "/admin/users", permission: "view_users" },
  { id: "roles", group: "office", label: msg("Roles & Permissions"), to: "/admin/roles", permission: ["manage_roles", "view_permissions"] },
];

export const commands: Area["commands"] = [
  { id: "users.new", label: msg("New User"), keys: "c u", to: "/admin/users/new", permission: "create_users" },
];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "profile",
    title: msg("Profile and preferences"),
    scope: "you",
    path: "/api/v1/settings/profile",
    fields: () => [],
  },
];
