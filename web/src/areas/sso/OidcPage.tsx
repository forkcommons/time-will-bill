import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { OidcDebugUser, OidcDebugView, OidcTestResult } from "./types/index.ts";
import { MetadataBlock, oidcFields, ssoApi, TestMessages , useNoneConfirm, Wrap } from "./parts.tsx";

function UserCard({ user }: { user: OidcDebugUser }) {
  return (
    <Card
      title={user.username}
      actions={<LinkButton small to={`/admin/sso/oidc/users/${user.id}`}>{t("Details")}</LinkButton>}
    >
      <Facts
        items={[
          [t("E-mail"), user.email ? <Wrap><Data>{user.email}</Data></Wrap> : <span className="muted">—</span>],
          [t("Full name"), user.full_name ? <Wrap><Data>{user.full_name}</Data></Wrap> : <span className="muted">—</span>],
          [t("Administrator"), <Badge tone={user.is_admin ? "bad" : "info"}>{user.is_admin ? t("Admin") : t("User")}</Badge>],
          [t("Active"), <Badge tone={user.is_active ? "good" : "neutral"}>{user.is_active ? t("Active") : t("Inactive")}</Badge>],
          [t("Last sign-in"), user.last_login ? <DateText value={user.last_login} /> : <span className="muted">{t("Never")}</span>],
          [t("Subject"), user.oidc_sub ? <Wrap><Data>{user.oidc_sub.length > 24 ? `${user.oidc_sub.slice(0, 24)}…` : user.oidc_sub}</Data></Wrap> : <span className="muted">—</span>],
        ]}
      />
    </Card>
  );
}

export default function OidcPage() {
  const client = useQueryClient();
  const toast = useToast();
  const none = useNoneConfirm();
  const [tested, setTested] = useState<OidcTestResult | null>(null);
  const [testing, setTesting] = useState(false);
  const debug = useQuery({ queryKey: ["sso", "oidc", "debug"], queryFn: () => api.get<OidcDebugView>(`${ssoApi}/oidc/debug`) });
  const values = useQuery({ queryKey: ["sso", "settings", "sso_oidc"], queryFn: () => api.get<Values>("/api/v1/settings/sso_oidc") });
  if (debug.isPending || values.isPending) return <Loading />;
  if (debug.error || values.error) return <ErrorBox error={debug.error ?? values.error} retry={() => void debug.refetch()} />;
  const data = debug.data;
  const runTest = async () => {
    setTesting(true);
    try {
      setTested(await api.post<OidcTestResult>(`${ssoApi}/oidc/test`, {}));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setTesting(false);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("OpenID Connect")}
        sub={t("Sign-in through your identity provider using OpenID Connect.")}
        back={{ to: "/admin/sso", label: t("Single sign-on") }}
        actions={
          <>
            <LinkButton to="/admin/sso/oidc/wizard">{t("Setup wizard")}</LinkButton>
            <Button variant="primary" disabled={testing} onClick={() => void runTest()}>
              {testing ? t("Testing…") : t("Test Configuration")}
            </Button>
          </>
        }
      />
      {!data.app_base_url_set && (
        <Card title={t("Office web address")}>
          <p>{t("Set the office web address in Office settings before people can sign in with OpenID Connect.")}</p>
          <LinkButton to="/settings/office">{t("Open office settings")}</LinkButton>
        </Card>
      )}
      {tested && (
        <Card title={t("Test result")}>
          <TestMessages messages={tested.messages} success={tested.success} />
        </Card>
      )}
      <Card title={t("Status")}>
        <Facts
          items={[
            [t("Status"), <Badge tone={data.oidc_config.enabled ? "good" : "warn"}>{data.oidc_config.enabled ? t("On") : t("Off")}</Badge>],
            [t("Sign-in method"), <Wrap><Data>{data.oidc_config.auth_method}</Data></Wrap>],
            [t("Issuer"), data.oidc_config.issuer ? <Wrap><Data>{data.oidc_config.issuer}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
            [t("Client ID"), data.oidc_config.client_id ? <Wrap><Data>{data.oidc_config.client_id}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
            [t("Client secret"), <Badge tone={data.oidc_config.client_secret_set ? "good" : "bad"}>{data.oidc_config.client_secret_set ? t("Set") : t("Not set")}</Badge>],
            [t("Callback address"), <Wrap><Data>{data.oidc_config.redirect_uri}</Data></Wrap>],
            [t("Provider address"), data.well_known_url ? <Wrap><Data>{data.well_known_url}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
          ]}
        />
      </Card>
      <Card title={t("Settings")}>
        <Form
          fields={oidcFields()}
          values={values.data}
          submitLabel={t("Save")}
          onSubmit={async (input) => {
            if (!(await none.ask(values.data?.auth_method, input.auth_method))) return;
            await api.put("/api/v1/settings/sso_oidc", input);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["sso"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Saved"));
          }}
        />
      </Card>
      {none.dialog}
      <Card title={t("Provider metadata")}>
        {data.metadata ? (
          <Stack>
            <MetadataBlock metadata={data.metadata} />
          </Stack>
        ) : data.metadata_error ? (
          <p>
            <Badge tone="bad">{t("Error loading metadata")}</Badge> <Wrap><Data>{data.metadata_error}</Data></Wrap>
          </p>
        ) : (
          <p className="muted">{t("Save the issuer address and test the connection to see the provider description.")}</p>
        )}
      </Card>
      <Card title={t("OpenID Connect users")}>
        {data.oidc_users.length === 0 ? (
          <p className="muted">{t("No person has signed in with OpenID Connect yet.")}</p>
        ) : (
          <Stack>
            {data.oidc_users.map((user) => (
              <UserCard key={user.id} user={user} />
            ))}
          </Stack>
        )}
      </Card>
    </Stack>
  );
}
