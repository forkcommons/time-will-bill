import { useQuery } from "@tanstack/react-query";
import { api, Badge, Card, Data, ErrorBox, Facts, Grid, LinkButton, Loading, PageHead, Stack, t } from "../../kit";
import { ssoApi , Wrap } from "./parts.tsx";
import type { SsoOverview } from "./types/index.ts";

const methodLabel = (method: string) => {
  switch (method) {
    case "local":
      return t("Password only");
    case "oidc":
      return t("OpenID Connect only");
    case "ldap":
      return t("LDAP only");
    case "saml":
      return t("SAML only");
    case "both":
      return t("OpenID Connect and password");
    case "all":
      return t("Every sign-in method");
    case "none":
      return t("No password (trusted device)");
    default:
      return method;
  }
};

const state = (on: boolean, onText: string, offText: string) => (
  <Badge tone={on ? "good" : "neutral"}>{on ? onText : offText}</Badge>
);

export default function SsoOverviewPage() {
  const query = useQuery({ queryKey: ["sso", "overview"], queryFn: () => api.get<SsoOverview>(`${ssoApi}/overview`) });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Single sign-on")}
        sub={t("Choose how people sign in and set up each sign-in service.")}
        actions={<LinkButton to="/admin/oauth-apps">{t("OAuth applications")}</LinkButton>}
      />
      {!data.app_base_url_set && (data.includes_oidc || data.includes_saml) && (
        <Card title={t("Office web address")}>
          <p>{t("Set the office web address in Office settings before people can sign in with OpenID Connect or SAML.")}</p>
          <LinkButton to="/settings/office">{t("Open office settings")}</LinkButton>
        </Card>
      )}
      <Card title={t("Sign-in method")}>
        <Facts
          items={[
            [t("People sign in with"), <Badge tone="info">{methodLabel(data.auth_method)}</Badge>],
            [t("Password sign-in"), state(data.includes_local, t("On"), t("Off"))],
          ]}
        />
        {!data.includes_local && (
          <p className="muted">
            {t("With a company sign-in service only, a local password does not sign in. If the sign-in service cannot be reached, an administrator can make a one-time sign-in link on the computer that runs Time Will Bill with the setup-link command. The link works once and signs in one active administrator.")}
          </p>
        )}
      </Card>
      <Grid min={18}>
        <Card
          title={t("OpenID Connect")}
          actions={<><LinkButton small to="/admin/sso/oidc/wizard">{t("Setup wizard")}</LinkButton><LinkButton small to="/admin/sso/oidc">{t("Open")}</LinkButton></>}
        >
          <Facts
            items={[
              [t("Ready"), state(data.oidc.configured, t("Yes"), t("No"))],
              [t("Issuer"), data.oidc.issuer ? <Wrap><Data>{data.oidc.issuer}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
              [t("Client secret"), state(data.oidc.client_secret_set, t("Set"), t("Not set"))],
            ]}
          />
        </Card>
        <Card
          title={t("LDAP")}
          actions={<><LinkButton small to="/admin/sso/ldap/wizard">{t("Setup wizard")}</LinkButton><LinkButton small to="/admin/sso/ldap">{t("Open")}</LinkButton></>}
        >
          <Facts
            items={[
              [t("Ready"), state(data.ldap.configured, t("Yes"), t("No"))],
              [t("Server"), <Wrap><Data>{`${data.ldap.host}:${String(data.ldap.port)}`}</Data></Wrap>],
              [t("Bind password"), state(data.ldap.bind_password_set, t("Set"), t("Not set"))],
            ]}
          />
        </Card>
        <Card
          title={t("SAML")}
          actions={<LinkButton small to="/admin/sso/saml">{t("Open")}</LinkButton>}
        >
          <Facts
            items={[
              [t("Turned on"), state(data.saml.enabled, t("Yes"), t("No"))],
              [t("Provider ready"), state(data.saml.idp_configured, t("Yes"), t("No"))],
              [t("Callback address"), <Wrap><Data>{data.saml.acs_url}</Data></Wrap>],
            ]}
          />
        </Card>
        <Card
          title={t("SCIM user provisioning")}
          actions={<LinkButton small to="/admin/sso/scim">{t("Open")}</LinkButton>}
        >
          <Facts
            items={[
              [t("Turned on"), state(data.scim.enabled, t("Yes"), t("No"))],
              [t("Bearer token"), state(data.scim.token_set, t("Set"), t("Not set"))],
              [t("Users address"), <Wrap><Data>{data.scim.users_url}</Data></Wrap>],
            ]}
          />
        </Card>
        <Card
          title={t("OAuth applications")}
          actions={<LinkButton small to="/admin/oauth-apps">{t("Open")}</LinkButton>}
        >
          <Facts items={[[t("Registered applications"), <Wrap><Wrap><Data>{String(data.oauth_application_count)}</Data></Wrap></Wrap>]]} />
        </Card>
      </Grid>
    </Stack>
  );
}
