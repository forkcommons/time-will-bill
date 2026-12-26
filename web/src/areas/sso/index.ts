import { msg } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

const admin = "manage_settings";

export const routes: Area["routes"] = [
  { path: "/admin/sso", permission: admin, load: () => import("./Overview.tsx") },
  { path: "/admin/sso/oidc", permission: admin, load: () => import("./OidcPage.tsx") },
  { path: "/admin/sso/oidc/wizard", permission: admin, load: () => import("./OidcWizard.tsx") },
  {
    path: "/admin/sso/oidc/users/:id",
    sample: "/admin/sso/oidc/users/1",
    permission: ["view_users", admin],
    load: () => import("./OidcUser.tsx"),
  },
  { path: "/admin/sso/ldap", permission: admin, load: () => import("./LdapPage.tsx") },
  { path: "/admin/sso/ldap/wizard", permission: admin, load: () => import("./LdapWizard.tsx") },
  { path: "/admin/sso/saml", permission: admin, load: () => import("./SamlPage.tsx") },
  { path: "/admin/sso/scim", permission: admin, load: () => import("./ScimPage.tsx") },
  { path: "/admin/oauth-apps", permission: admin, load: () => import("./OAuthApps.tsx") },
  { path: "/oauth/consent", load: () => import("./OAuthConsent.tsx") },
];

export const menu: Area["menu"] = [
  { id: "sso", group: "office", label: msg("Single sign-on"), to: "/admin/sso", permission: admin },
  {
    id: "oauth_apps",
    group: "office",
    label: msg("OAuth applications"),
    to: "/admin/oauth-apps",
    permission: admin,
  },
];

export const commands: Area["commands"] = [
  { id: "sso.goto", label: msg("Go to Single sign-on"), keys: "g s", to: "/admin/sso", permission: admin },
  {
    id: "oauth_apps.goto",
    label: msg("Go to OAuth applications"),
    to: "/admin/oauth-apps",
    permission: admin,
  },
];
