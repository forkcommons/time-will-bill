import { useState, type ReactNode } from "react";
import { Badge, Button, Card, Data, Dialog, Facts, Stack, t, useToast, type Field } from "../../kit";
import type { EnvConfigOutput, OidcMetadataView, OidcTestMessage, WizardError } from "./types/index.ts";

export const ssoApi = "/api/v1/sso";

/** Long addresses and names wrap on a narrow screen. */
export function Wrap({ children }: { children: ReactNode }) {
  return <span style={{ overflowWrap: "anywhere", wordBreak: "break-word", minWidth: 0 }}>{children}</span>;
}

export const authMethodOptions = () => [
  { value: "local", label: t("Password only") },
  { value: "oidc", label: t("OpenID Connect only") },
  { value: "ldap", label: t("LDAP only") },
  { value: "saml", label: t("SAML only") },
  { value: "both", label: t("OpenID Connect and password") },
  { value: "all", label: t("Every sign-in method") },
  { value: "none", label: t("No password (trusted network)") },
];

export const authMethodField = (): Field => ({
  name: "auth_method",
  label: t("Sign-in method"),
  type: "choice",
  required: true,
  options: authMethodOptions(),
  help: t("Choose which ways people may sign in. With OpenID Connect, SAML or LDAP only, a local password does not sign in. No password lets anyone on this network in with only a user name; an administrator never signs in without a password. If the sign-in service fails, an administrator can get a one-time sign-in link on the computer that runs Time Will Bill with the setup-link command."),
});

/** Asks before "No password (trusted network)" is switched on, and before any save that sets it. */
export function useNoneConfirm() {
  const [pending, setPending] = useState<((ok: boolean) => void) | null>(null);
  const ask = (current: unknown, next: unknown) => {
    if (String(next ?? "") !== "none" || String(current ?? "") === "none") return Promise.resolve(true);
    return new Promise<boolean>((resolve) => setPending(() => resolve));
  };
  const close = (ok: boolean) => {
    const resolve = pending;
    setPending(null);
    resolve?.(ok);
  };
  const dialog = (
    <Dialog
      open={pending !== null}
      title={t("Sign in without a password?")}
      onClose={() => close(false)}
      actions={
        <>
          <Button onClick={() => close(false)}>{t("Cancel")}</Button>
          <Button variant="danger" onClick={() => close(true)}>{t("Turn it on")}</Button>
        </>
      }
    >
      <p>{t("On a trusted network, anyone who types the user name of an active person signs in without a password. An administrator never signs in without a password. Turn this on only when you trust everyone on the network.")}</p>
    </Dialog>
  );
  return { ask, dialog };
}

export const oidcFields = (): Field[] => [
  authMethodField(),
  {
    name: "oidc_issuer",
    label: t("Issuer address"),
    type: "text",
    placeholder: t("https://auth.example.com"),
    help: t("The base address of your sign-in provider, for example https://auth.example.com."),
  },
  { name: "oidc_client_id", label: t("Client ID"), type: "text", help: t("The client ID from your sign-in provider.") },
  {
    name: "oidc_client_secret",
    label: t("Client secret"),
    type: "password",
    help: t("The secret from your sign-in provider. Leave empty to keep the one that is stored."),
  },
  {
    name: "oidc_scopes",
    label: t("Scopes"),
    type: "text",
    placeholder: t("openid profile email"),
    help: t("The space-separated permissions the program asks the provider for."),
  },
  {
    name: "oidc_username_claim",
    label: t("User name claim"),
    type: "text",
    placeholder: t("preferred_username"),
    help: t("The claim that holds the user name."),
  },
  {
    name: "oidc_email_claim",
    label: t("E-mail claim"),
    type: "text",
    placeholder: t("email"),
    help: t("The claim that holds the e-mail address."),
  },
  {
    name: "oidc_full_name_claim",
    label: t("Full name claim"),
    type: "text",
    placeholder: t("name"),
    help: t("The claim that holds the full name."),
  },
  {
    name: "oidc_groups_claim",
    label: t("Groups claim"),
    type: "text",
    placeholder: t("groups"),
    help: t("The claim that holds the groups of the person."),
  },
  {
    name: "oidc_admin_group",
    label: t("Administrator group"),
    type: "text",
    help: t("A group that makes the person an administrator. Leave empty if you do not use one."),
  },
  {
    name: "oidc_admin_emails",
    label: t("Administrator e-mail addresses"),
    type: "text",
    help: t("Comma-separated e-mail addresses that make the person an administrator."),
  },
  {
    name: "oidc_redirect_uri",
    label: t("Callback address"),
    type: "text",
    placeholder: t("https://time.example.com/auth/oidc/callback"),
    help: t("The callback address of the program at your provider. Leave empty to use the program web address."),
  },
  {
    name: "oidc_post_logout_redirect_uri",
    label: t("Address after sign-out at the provider"),
    type: "text",
    help: t("Optional. Where the provider sends the person after sign-out."),
  },
  {
    name: "oidc_role_group_map",
    label: t("Group to role map"),
    type: "text",
    help: t('A JSON object that maps group names to roles, for example {"staff":"manager"}.'),
  },
  {
    name: "oidc_role_sync_mode",
    label: t("Role sync"),
    type: "choice",
    required: true,
    options: [
      { value: "additive", label: t("Only add roles") },
      { value: "sync", label: t("Add and remove mapped roles") },
    ],
    help: t("In sync mode a mapped role is removed when the person leaves its group."),
  },
  {
    name: "oidc_never_revoke_user_ids",
    label: t("User IDs that keep their roles"),
    type: "text",
    help: t("Comma-separated user IDs. Their roles are never removed by role sync."),
  },
  {
    name: "oidc_metadata_fetch_timeout",
    label: t("Seconds to wait for the provider"),
    type: "number",
    required: true,
  },
  {
    name: "oidc_metadata_retry_attempts",
    label: t("Tries to fetch the provider description"),
    type: "number",
    required: true,
  },
  {
    name: "oidc_metadata_retry_delay",
    label: t("Seconds between tries"),
    type: "number",
    required: true,
  },
  { name: "oidc_dns_resolution_strategy", label: t("Name lookup strategy"), type: "text" },
  { name: "oidc_ip_cache_ttl", label: t("Seconds to keep resolved addresses"), type: "number", required: true },
  {
    name: "oidc_metadata_refresh_interval",
    label: t("Seconds between provider description refreshes"),
    type: "number",
    required: true,
    help: t("Zero switches the timed refresh off."),
  },
  { name: "oidc_use_ip_directly", label: t("Use a resolved address for plain http providers"), type: "switch" },
  { name: "oidc_use_docker_internal", label: t("Try Docker service names"), type: "switch" },
];

export const ldapFields = (): Field[] => [
  authMethodField(),
  {
    name: "ldap_host",
    label: t("LDAP host"),
    type: "text",
    placeholder: t("ldap.example.com"),
    help: t("The name or address of the LDAP server."),
  },
  { name: "ldap_port", label: t("Port"), type: "number", help: t("Usually 389, or 636 for LDAPS.") },
  { name: "ldap_use_ssl", label: t("Use SSL (LDAPS)"), type: "switch" },
  { name: "ldap_use_tls", label: t("Use StartTLS"), type: "switch" },
  {
    name: "ldap_bind_dn",
    label: t("Bind DN"),
    type: "text",
    placeholder: t("cn=readonly,dc=example,dc=com"),
    help: t("The account the program uses to look up people."),
  },
  {
    name: "ldap_bind_password",
    label: t("Bind password"),
    type: "password",
    help: t("The password of the lookup account. Leave empty to keep the stored one."),
  },
  { name: "ldap_base_dn", label: t("Base DN"), type: "text", placeholder: t("dc=example,dc=com") },
  {
    name: "ldap_user_dn",
    label: t("User subtree"),
    type: "text",
    placeholder: t("ou=users"),
    help: t("Where the people are, below the base DN."),
  },
  { name: "ldap_user_object_class", label: t("User object class"), type: "text", placeholder: t("inetOrgPerson") },
  { name: "ldap_user_login_attr", label: t("Login attribute"), type: "text", placeholder: t("uid") },
  { name: "ldap_user_email_attr", label: t("E-mail attribute"), type: "text", placeholder: t("mail") },
  { name: "ldap_user_fname_attr", label: t("First name attribute"), type: "text", placeholder: t("givenName") },
  { name: "ldap_user_lname_attr", label: t("Last name attribute"), type: "text", placeholder: t("sn") },
  { name: "ldap_group_dn", label: t("Group subtree"), type: "text", placeholder: t("ou=groups") },
  { name: "ldap_group_object_class", label: t("Group object class"), type: "text", placeholder: t("groupOfNames") },
  { name: "ldap_admin_group", label: t("Administrator group (CN)"), type: "text" },
  { name: "ldap_required_group", label: t("Required group (CN)"), type: "text" },
  { name: "ldap_tls_ca_cert_file", label: t("CA certificate file"), type: "text", help: t("Optional path to the certificate authority of your server.") },
  { name: "ldap_timeout", label: t("Timeout in seconds"), type: "number", required: true },
];

export const samlFields = (): Field[] => [
  { name: "saml_enabled", label: t("SAML sign-in is on"), type: "switch" },
  { name: "saml_sp_entity_id", label: t("Program entity ID"), type: "text", help: t("Leave empty to use the program web address.") },
  { name: "saml_sp_acs_url", label: t("Program callback address"), type: "text", help: t("Leave empty to use the program web address.") },
  { name: "saml_sp_x509_cert", label: t("Program certificate"), type: "text", help: t("Optional certificate for signing requests.") },
  {
    name: "saml_sp_private_key",
    label: t("Program private key"),
    type: "password",
    help: t("The private key that belongs to the program certificate. Leave empty to keep the stored one."),
  },
  { name: "saml_idp_entity_id", label: t("Provider entity ID"), type: "text", placeholder: t("https://idp.example.com/metadata") },
  { name: "saml_idp_sso_url", label: t("Provider sign-in address"), type: "text", placeholder: t("https://idp.example.com/sso") },
  { name: "saml_idp_x509_cert", label: t("Provider certificate"), type: "text", help: t("Paste the provider signing certificate.") },
  { name: "saml_idp_metadata_url", label: t("Provider metadata address"), type: "text" },
  { name: "saml_want_assertions_signed", label: t("Require a signed assertion"), type: "switch" },
  { name: "saml_clock_skew_seconds", label: t("Allowed clock difference in seconds"), type: "number", required: true },
  { name: "saml_admin_group", label: t("Administrator group"), type: "text" },
  { name: "saml_admin_emails", label: t("Administrator e-mail addresses"), type: "text", help: t("Comma-separated e-mail addresses.") },
];

export const scimFields = (): Field[] => [
  { name: "scim_enabled", label: t("SCIM user provisioning is on"), type: "switch" },
  {
    name: "scim_bearer_token",
    label: t("Bearer token for your identity provider"),
    type: "password",
    help: t("The secret token that your identity provider sends. Leave empty to keep the stored one."),
  },
];

export function TestMessages({ messages, success }: { messages: OidcTestMessage[]; success: boolean }) {
  return (
    <Stack gap="small">
      {messages.map((m, index) => (
        <p key={index}>
          <Badge tone={m.level === "success" ? "good" : m.level === "error" ? "bad" : m.level === "warning" ? "warn" : "info"}>
            {m.level === "success" ? t("OK") : m.level === "error" ? t("Failed") : m.level === "warning" ? t("Check") : t("Info")}
          </Badge>{" "}
          <Wrap><Data>{m.message}</Data></Wrap>
        </p>
      ))}
      {!success && messages.length === 0 && <p>{t("The test did not pass. Check the values and try again.")}</p>}
    </Stack>
  );
}

export function FieldErrors({ errors }: { errors: WizardError[] }) {
  if (!errors.length) return <p>{t("All values are right.")}</p>;
  return (
    <Stack gap="small">
      {errors.map((e) => (
        <p key={`${e.field}-${e.message}`}>
          <Badge tone="bad">{t("Check")}</Badge> <Wrap><Data>{e.field}</Data></Wrap>: <Wrap><Data>{e.message}</Data></Wrap>
        </p>
      ))}
    </Stack>
  );
}

export function MetadataBlock({ metadata }: { metadata: OidcMetadataView }) {
  return (
    <Facts
      items={[
        [t("Issuer"), metadata.issuer ? <Wrap><Data>{metadata.issuer}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
        [t("Authorization endpoint"), metadata.authorization_endpoint ? <Wrap><Data>{metadata.authorization_endpoint}</Data></Wrap> : <span className="muted">—</span>],
        [t("Token endpoint"), metadata.token_endpoint ? <Wrap><Data>{metadata.token_endpoint}</Data></Wrap> : <span className="muted">—</span>],
        [t("UserInfo endpoint"), metadata.userinfo_endpoint ? <Wrap><Data>{metadata.userinfo_endpoint}</Data></Wrap> : <span className="muted">—</span>],
        [t("Sign-out endpoint"), metadata.end_session_endpoint ? <Wrap><Data>{metadata.end_session_endpoint}</Data></Wrap> : <span className="muted">—</span>],
        [t("Signing keys address"), metadata.jwks_uri ? <Wrap><Data>{metadata.jwks_uri}</Data></Wrap> : <span className="muted">—</span>],
        [t("Supported scopes"), metadata.scopes_supported.length ? <Wrap><Data>{metadata.scopes_supported.join(", ")}</Data></Wrap> : <span className="muted">—</span>],
        [t("Supported claims"), metadata.claims_supported.length ? <Wrap><Data>{metadata.claims_supported.join(", ")}</Data></Wrap> : <span className="muted">—</span>],
      ]}
    />
  );
}

export function ConfigOutput({ output }: { output: EnvConfigOutput }) {
  const toast = useToast();
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast(t("Copied"));
    } catch {
      toast(t("Copy did not work. Select the text and copy it."), { tone: "bad" });
    }
  };
  return (
    <Stack gap="small">
      <Card title={t("Environment variables")} actions={<Button small onClick={() => void copy(output.env_content)}>{t("Copy")}</Button>}>
        <pre data-raw style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxWidth: "100%", minWidth: 0 }}>{output.env_content}</pre>
      </Card>
      <Card title={t("Docker Compose")} actions={<Button small onClick={() => void copy(output.docker_compose_content)}>{t("Copy")}</Button>}>
        <pre data-raw style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere", maxWidth: "100%", minWidth: 0 }}>{output.docker_compose_content}</pre>
      </Card>
      <p className="muted">
        {t("Copy these values into your environment or Docker Compose file. The same values are saved on the settings page of this screen.")}
      </p>
    </Stack>
  );
}
