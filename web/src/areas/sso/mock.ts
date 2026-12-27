// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  LdapSummary,
  LdapTestResult,
  LdapWizardConfig,
  OAuthApplication,
  OAuthApplicationList,
  OAuthApplicationWithSecret,
  OAuthConsentInfo,
  OAuthRotateResult,
  OidcDebugView,
  OidcMetadataView,
  OidcTestResult,
  OidcUserDetail,
  OidcWizardConfig,
  OidcWizardTestResult,
  SamlSummary,
  ScimSummary,
  SsoOverview,
  WizardError,
} from "./types/index.ts";

const metadata: OidcMetadataView = {
  issuer: "https://idp.example.com",
  authorization_endpoint: "https://idp.example.com/authorize",
  token_endpoint: "https://idp.example.com/token",
  userinfo_endpoint: "https://idp.example.com/userinfo",
  end_session_endpoint: "https://idp.example.com/logout",
  jwks_uri: "https://idp.example.com/jwks",
  scopes_supported: ["openid", "profile", "email", "groups"],
  response_types_supported: ["code"],
  grant_types_supported: ["authorization_code", "refresh_token"],
  token_endpoint_auth_methods_supported: ["client_secret_basic", "client_secret_post"],
  claims_supported: ["sub", "email", "preferred_username", "name", "groups"],
};

export function mock(): MockRoute[] {
  const settings: Record<string, Record<string, unknown>> = {
    sso: { auth_method: "oidc" },
    sso_oidc: {
      auth_method: "oidc",
      oidc_issuer: "https://idp.example.com",
      oidc_client_id: "example-client",
      oidc_client_secret: "",
      oidc_redirect_uri: "",
      oidc_scopes: "openid profile email",
      oidc_username_claim: "preferred_username",
      oidc_email_claim: "email",
      oidc_full_name_claim: "name",
      oidc_groups_claim: "groups",
      oidc_admin_group: "admins",
      oidc_admin_emails: "boss@example.test",
      oidc_post_logout_redirect_uri: "",
      oidc_role_group_map: "",
      oidc_role_sync_mode: "additive",
      oidc_never_revoke_user_ids: "",
      oidc_metadata_fetch_timeout: 10,
      oidc_metadata_retry_attempts: 3,
      oidc_metadata_retry_delay: 2,
      oidc_dns_resolution_strategy: "auto",
      oidc_ip_cache_ttl: 300,
      oidc_metadata_refresh_interval: 3600,
      oidc_use_ip_directly: true,
      oidc_use_docker_internal: true,
    },
    sso_ldap: {
      auth_method: "oidc",
      ldap_host: "ldap.example.com",
      ldap_port: 389,
      ldap_use_ssl: false,
      ldap_use_tls: true,
      ldap_bind_dn: "cn=readonly,dc=example,dc=com",
      ldap_bind_password: "",
      ldap_base_dn: "dc=example,dc=com",
      ldap_user_dn: "ou=users",
      ldap_user_object_class: "inetOrgPerson",
      ldap_user_login_attr: "uid",
      ldap_user_email_attr: "mail",
      ldap_user_fname_attr: "givenName",
      ldap_user_lname_attr: "sn",
      ldap_group_dn: "ou=groups",
      ldap_group_object_class: "groupOfNames",
      ldap_admin_group: "admins",
      ldap_required_group: "",
      ldap_tls_ca_cert_file: "",
      ldap_timeout: 10,
    },
    sso_saml: {
      saml_enabled: true,
      saml_sp_entity_id: "",
      saml_sp_acs_url: "",
      saml_sp_x509_cert: "",
      saml_sp_private_key: "",
      saml_idp_entity_id: "https://idp.example.com/metadata",
      saml_idp_sso_url: "https://idp.example.com/sso",
      saml_idp_x509_cert: "MIIBexamplecertificate",
      saml_idp_metadata_url: "",
      saml_want_assertions_signed: true,
      saml_clock_skew_seconds: 120,
      saml_admin_group: "admins",
      saml_admin_emails: "",
    },
    sso_scim: { scim_enabled: true, scim_bearer_token: "" },
  };
  const secretKeys = new Set(["oidc_client_secret", "ldap_bind_password", "saml_sp_private_key", "scim_bearer_token"]);
  const publicSettings = (page: string) => {
    const out: Record<string, unknown> = {};
    for (const [key, value] of Object.entries(settings[page] ?? {})) out[key] = secretKeys.has(key) ? "" : value;
    return out;
  };

  const wizard: OidcWizardConfig = {
    auth_method: "oidc",
    issuer: "https://idp.example.com",
    client_id: "example-client",
    client_secret_set: true,
    redirect_uri: "https://time.example.com/auth/oidc/callback",
    scopes: "openid profile email",
    username_claim: "preferred_username",
    email_claim: "email",
    full_name_claim: "name",
    groups_claim: "groups",
    admin_group: "admins",
    admin_emails: "boss@example.test",
    post_logout_redirect: "",
  };

  const ldapWizard: LdapWizardConfig = {
    auth_method: "oidc",
    ldap_host: "ldap.example.com",
    ldap_port: 389,
    ldap_use_ssl: false,
    ldap_use_tls: true,
    ldap_bind_dn: "cn=readonly,dc=example,dc=com",
    bind_password_set: true,
    ldap_base_dn: "dc=example,dc=com",
    ldap_user_dn: "ou=users",
    ldap_user_object_class: "inetOrgPerson",
    ldap_user_login_attr: "uid",
    ldap_user_email_attr: "mail",
    ldap_user_fname_attr: "givenName",
    ldap_user_lname_attr: "sn",
    ldap_group_dn: "ou=groups",
    ldap_group_object_class: "groupOfNames",
    ldap_admin_group: "admins",
    ldap_required_group: "",
    ldap_tls_ca_cert_file: "",
    ldap_timeout: 10,
  };

  const overview: SsoOverview = {
    app_base_url_set: true,
    auth_method: "oidc",
    includes_local: false,
    includes_oidc: true,
    includes_ldap: false,
    includes_saml: false,
    oidc: {
      configured: true,
      issuer: "https://idp.example.com",
      client_secret_set: true,
      redirect_uri: "https://time.example.com/auth/oidc/callback",
    },
    ldap: { configured: true, host: "ldap.example.com", port: 389, bind_password_set: true },
    saml: {
      enabled: true,
      idp_configured: true,
      metadata_url: "https://time.example.com/auth/saml/metadata",
      acs_url: "https://time.example.com/auth/saml/acs",
    },
    scim: { enabled: true, token_set: true, users_url: "https://time.example.com/scim/v2/Users" },
    oauth_application_count: 2,
  };

  const debug: OidcDebugView = {
    app_base_url_set: true,
    oidc_config: {
      enabled: true,
      auth_method: "oidc",
      issuer: "https://idp.example.com",
      client_id: "example-client",
      client_secret_set: true,
      redirect_uri: "https://time.example.com/auth/oidc/callback",
      scopes: "openid profile email",
      username_claim: "preferred_username",
      email_claim: "email",
      full_name_claim: "name",
      groups_claim: "groups",
      admin_group: "admins",
      admin_emails: ["boss@example.test"],
      post_logout_redirect: "",
    },
    metadata,
    metadata_error: null,
    well_known_url: "https://idp.example.com/.well-known/openid-configuration",
    oidc_users: [
      {
        id: 1,
        username: "alice",
        email: "alice@example.test",
        full_name: "Alice Example",
        role: "admin",
        is_admin: true,
        is_active: true,
        last_login: "2026-03-04T09:00:00Z",
        oidc_sub: "sub-1234567890abcdef",
      },
    ],
  };

  const userDetail: OidcUserDetail = {
    user: {
      id: 1,
      username: "alice",
      email: "alice@example.test",
      full_name: "Alice Example",
      role: "admin",
      is_admin: true,
      is_active: true,
      preferred_language: "en",
      theme_preference: "system",
      created_at: "2026-01-10T08:00:00Z",
      last_login: "2026-03-04T09:00:00Z",
      oidc_issuer: "https://idp.example.com",
      oidc_sub: "sub-1234567890abcdef",
      auth_provider: "oidc",
    },
    project_count: 3,
    time_entry_count: 42,
    task_count: 5,
    has_active_timer: false,
  };

  const ldapSummary: LdapSummary = {
    ldap_settings: {
      enabled: false,
      host: "ldap.example.com",
      port: 389,
      use_ssl: false,
      use_tls: true,
      base_dn: "dc=example,dc=com",
      user_dn: "ou=users",
      login_attr: "uid",
      admin_group: "admins",
      required_group: "—",
    },
  };

  const saml: SamlSummary = {
    app_base_url_set: true,
    enabled: true,
    sp_entity_id: "https://time.example.com/auth/saml/metadata",
    sp_acs_url: "https://time.example.com/auth/saml/acs",
    metadata_url: "https://time.example.com/auth/saml/metadata",
    idp_entity_id: "https://idp.example.com/metadata",
    idp_sso_url: "https://idp.example.com/sso",
    idp_metadata_url: "",
    idp_cert_set: true,
    sp_cert_set: false,
    sp_key_set: false,
    want_assertions_signed: true,
    clock_skew_seconds: 120,
  };

  const scim: ScimSummary = {
    enabled: true,
    token_set: true,
    base_url: "https://time.example.com/scim/v2",
    users_url: "https://time.example.com/scim/v2/Users",
  };

  let apps: OAuthApplication[] = [
    {
      id: 1,
      client_id: "tt_app_example00000000000001",
      name: "Example reporting tool",
      description: "Reads projects and writes hours.",
      redirect_uris: ["https://reports.example.com/callback"],
      allowed_scopes: ["read:projects", "read:time_entries", "write:time_entries"],
      grant_types: ["authorization_code"],
      is_confidential: true,
      is_active: true,
      owner_user_id: 1,
      created_at: "2026-01-12T10:00:00Z",
      updated_at: "2026-01-12T10:00:00Z",
    },
    {
      id: 2,
      client_id: "tt_app_example00000000000002",
      name: "Assistant on this computer",
      description: "Registered by the assistant.",
      redirect_uris: ["http://127.0.0.1:9000/callback"],
      allowed_scopes: ["read:projects", "read:time_entries"],
      grant_types: ["authorization_code", "refresh_token"],
      is_confidential: false,
      is_active: true,
      owner_user_id: 1,
      created_at: "2026-02-01T12:00:00Z",
      updated_at: "2026-02-01T12:00:00Z",
    },
  ];

  const validation = (body: unknown, kind: "oidc" | "ldap") => {
    const data = (body ?? {}) as Record<string, unknown>;
    const errors: WizardError[] = [];
    const text = (key: string) => String(data[key] ?? "").trim();
    if (kind === "oidc") {
      if (!text("issuer")) errors.push({ field: "issuer", message: "Issuer URL is required" });
      if (!text("client_id")) errors.push({ field: "client_id", message: "Client ID is required" });
      if (!text("client_secret")) errors.push({ field: "client_secret", message: "Client Secret is required" });
      if (!["oidc", "both", "all"].includes(String(data.auth_method ?? ""))) {
        errors.push({ field: "auth_method", message: "Auth method must be 'oidc', 'both', or 'all'" });
      }
    } else {
      if (!text("LDAP_HOST")) errors.push({ field: "LDAP_HOST", message: "LDAP host is required" });
      if (!text("LDAP_BIND_DN")) errors.push({ field: "LDAP_BIND_DN", message: "Bind DN is required" });
      if (!text("LDAP_BIND_PASSWORD")) errors.push({ field: "LDAP_BIND_PASSWORD", message: "Bind password is required" });
      if (!text("LDAP_BASE_DN")) errors.push({ field: "LDAP_BASE_DN", message: "Base DN is required" });
      if (!text("LDAP_USER_LOGIN_ATTR")) {
        errors.push({ field: "LDAP_USER_LOGIN_ATTR", message: "Login attribute is required" });
      }
      if (!["ldap", "all"].includes(String(data.AUTH_METHOD ?? data.auth_method ?? ""))) {
        errors.push({ field: "AUTH_METHOD", message: "Authentication method must be 'ldap' or 'all'" });
      }
    }
    return errors;
  };

  return [
    ["GET", "/api/v1/sso/overview", () => ok(overview)],
    ["GET", "/api/v1/sso/oidc/debug", () => ok(debug)],
    ["POST", "/api/v1/sso/oidc/test", () =>
      ok({
        success: true,
        error: null,
        messages: [
          { level: "success", message: "Discovery document fetched successfully from https://idp.example.com/.well-known/openid-configuration" },
          { level: "info", message: "authorization_endpoint: https://idp.example.com/authorize" },
          { level: "info", message: "token_endpoint: https://idp.example.com/token" },
          { level: "info", message: 'Scope "openid" is supported by provider' },
          { level: "info", message: "OIDC configuration test completed" },
        ],
      } satisfies OidcTestResult),
    ],
    ["GET", "/api/v1/sso/oidc/users/:id", ({ params }) =>
      params.id === "1" ? ok(userDetail) : problem(404, "User not found.", { code: "not_found" }),
    ],
    ["GET", "/api/v1/sso/oidc/wizard", () => ok(wizard)],
    ["POST", "/api/v1/sso/oidc/wizard/validate-config", ({ body }) => ok({ valid: validation(body, "oidc").length === 0, errors: validation(body, "oidc") })],
    ["POST", "/api/v1/sso/oidc/wizard/test-connection", ({ body }) => {
      const data = (body ?? {}) as { issuer?: string };
      if (!data.issuer?.trim()) return problem(400, "Issuer URL is required");
      if (data.issuer.includes("bad")) {
        return ok({ success: false, dns_resolved: false, dns_strategy: "none", dns_ip: null, metadata: null, error: "DNS resolution failed", hostname: "bad" } satisfies OidcWizardTestResult);
      }
      return ok({
        success: true,
        dns_resolved: true,
        dns_strategy: "socket",
        dns_ip: "203.0.113.10",
        metadata,
        error: null,
        hostname: "idp.example.com",
      } satisfies OidcWizardTestResult);
    }],
    ["POST", "/api/v1/sso/oidc/wizard/generate-config", ({ body }) => {
      const data = (body ?? {}) as Record<string, string>;
      const redirect = data.redirect_uri || "https://time.example.com/auth/oidc/callback";
      const lines = [
        `AUTH_METHOD=${data.auth_method || "oidc"}`,
        `OIDC_ISSUER=${data.issuer ?? ""}`,
        `OIDC_CLIENT_ID=${data.client_id ?? ""}`,
        `OIDC_CLIENT_SECRET=${data.client_secret ?? ""}`,
        `OIDC_REDIRECT_URI=${redirect}`,
      ];
      if (data.scopes) lines.push(`OIDC_SCOPES=${data.scopes}`);
      if (data.admin_group) lines.push(`OIDC_ADMIN_GROUP=${data.admin_group}`);
      return ok({
        success: true,
        env_content: lines.join("\n"),
        docker_compose_content: ["      # OIDC Configuration", ...lines.map((line) => `      - ${line}`)].join("\n"),
        redirect_uri: redirect,
      });
    }],
    ["GET", "/api/v1/sso/ldap", () => ok(ldapSummary)],
    ["GET", "/api/v1/sso/ldap/wizard", () => ok(ldapWizard)],
    ["POST", "/api/v1/sso/ldap/test", () => ok({ success: true, message: "Connected successfully", user_count: 2 } satisfies LdapTestResult)],
    ["POST", "/api/v1/sso/ldap/wizard/test-connection", ({ body }) => {
      const data = (body ?? {}) as { LDAP_HOST?: string };
      if (data.LDAP_HOST === "bad") {
        return ok({ success: false, message: "LDAP connection failed", user_count: null } satisfies LdapTestResult);
      }
      return ok({ success: true, message: "Connected successfully", user_count: 2 } satisfies LdapTestResult);
    }],
    ["POST", "/api/v1/sso/ldap/wizard/validate-config", ({ body }) => ok({ valid: validation(body, "ldap").length === 0, errors: validation(body, "ldap") })],
    ["POST", "/api/v1/sso/ldap/wizard/generate-config", ({ body }) => {
      const data = (body ?? {}) as Record<string, string>;
      if (data.LDAP_HOST === "") return problem(400, "LDAP_HOST is required", { success: false, error: "LDAP_HOST is required" });
      const lines = [
        `AUTH_METHOD=${data.AUTH_METHOD || "ldap"}`,
        `LDAP_HOST=${data.LDAP_HOST ?? "ldap.example.com"}`,
        `LDAP_PORT=${data.LDAP_PORT || "389"}`,
        `LDAP_BIND_DN=${data.LDAP_BIND_DN ?? ""}`,
        `LDAP_BIND_PASSWORD=${data.LDAP_BIND_PASSWORD ?? ""}`,
        `LDAP_BASE_DN=${data.LDAP_BASE_DN ?? ""}`,
      ];
      return ok({
        success: true,
        env_content: lines.join("\n"),
        docker_compose_content: ["      # LDAP configuration", ...lines.map((line) => `      - ${line}`)].join("\n"),
      });
    }],
    ["GET", "/api/v1/sso/saml", () => ok(saml)],
    ["GET", "/api/v1/sso/scim", () => ok(scim)],
    ["GET", "/api/v1/oauth/applications", () => ok({ applications: apps } satisfies OAuthApplicationList)],
    ["POST", "/api/v1/oauth/applications", ({ body }) => {
      const input = (body ?? {}) as { name?: string; description?: string; redirect_uris?: string[]; allowed_scopes?: string; is_confidential?: boolean };
      if (!input.name?.trim()) return problem(400, "name is required");
      const app: OAuthApplication = {
        id: Math.max(0, ...apps.map((a) => a.id)) + 1,
        client_id: `tt_app_mock${String(apps.length + 1).padStart(17, "0")}`,
        name: input.name.trim(),
        description: input.description || null,
        redirect_uris: input.redirect_uris ?? [],
        allowed_scopes: String(input.allowed_scopes ?? "read:projects,read:time_entries,write:time_entries")
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        grant_types: ["authorization_code"],
        is_confidential: input.is_confidential ?? true,
        is_active: true,
        owner_user_id: 1,
        created_at: "2026-03-04T10:00:00Z",
        updated_at: "2026-03-04T10:00:00Z",
      };
      apps = [app, ...apps];
      const withSecret: OAuthApplicationWithSecret = {
        ...app,
        client_secret: app.is_confidential ? "mock-secret-shown-once" : null,
      };
      return ok(withSecret, 201);
    }],
    ["POST", "/api/v1/oauth/applications/:id/rotate", ({ params }) => {
      const app = apps.find((a) => a.id === Number(params.id));
      if (!app) return problem(404, "OAuth application not found.", { code: "not_found" });
      app.is_confidential = true;
      app.updated_at = "2026-03-04T10:00:00Z";
      return ok({ application: app, client_secret: "mock-secret-shown-once" } satisfies OAuthRotateResult);
    }],
    ["DELETE", "/api/v1/oauth/applications/:id", ({ params }) => {
      if (!apps.some((a) => a.id === Number(params.id))) {
        return problem(404, "OAuth application not found.", { code: "not_found" });
      }
      apps = apps.filter((a) => a.id !== Number(params.id));
      return { status: 204, body: null };
    }],
    ["GET", "/oauth/authorize", ({ query }) => {
      const clientId = query.get("client_id") ?? "";
      if (!clientId) return problem(400, "Unknown or inactive client.");
      const scope = query.get("scope") ?? "read:projects read:time_entries";
      return ok({
        application: {
          id: 1,
          name: "Example tool",
          description: "Reads projects and writes hours.",
          client_id: clientId,
        },
        client_id: clientId,
        redirect_uri: query.get("redirect_uri") ?? "",
        scope: scope.replace(/\s+/g, ","),
        scope_list: scope.split(/\s+/).filter(Boolean),
        state: query.get("state") ?? "",
        code_challenge: query.get("code_challenge") ?? "",
        code_challenge_method: query.get("code_challenge_method") ?? "S256",
        error: null,
      } satisfies OAuthConsentInfo);
    }],
    ["POST", "/oauth/authorize", ({ body }) => {
      const data = (body ?? {}) as Record<string, string>;
      const redirect = data.redirect_uri ?? "";
      if (data.decision !== "approve") {
        return ok({
          redirect_to: `${redirect}?error=access_denied${data.state ? `&state=${encodeURIComponent(data.state)}` : ""}`,
        });
      }
      return ok({
        redirect_to: `${redirect}?code=mock-code&state=${encodeURIComponent(data.state ?? "")}`,
      });
    }],
    ...(["sso", "sso_oidc", "sso_ldap", "sso_saml", "sso_scim"] as const).flatMap((page): MockRoute[] => [
      ["GET", `/api/v1/settings/${page}`, () => ok(publicSettings(page))],
      ["PUT", `/api/v1/settings/${page}`, ({ body }) => {
        const input = (body ?? {}) as Record<string, unknown>;
        for (const [key, value] of Object.entries(input)) {
          if (secretKeys.has(key) && (value === "" || value === null)) continue;
          settings[page]![key] = value;
        }
        return ok(publicSettings(page));
      }],
    ]),
  ];
}
