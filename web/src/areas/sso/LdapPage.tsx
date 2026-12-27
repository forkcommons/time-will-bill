import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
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
import type { LdapSummary, LdapTestResult } from "./types/index.ts";
import { ldapFields, ssoApi , useNoneConfirm, Wrap } from "./parts.tsx";

export default function LdapPage() {
  const client = useQueryClient();
  const toast = useToast();
  const none = useNoneConfirm();
  const [result, setResult] = useState<LdapTestResult | null>(null);
  const summary = useQuery({ queryKey: ["sso", "ldap"], queryFn: () => api.get<LdapSummary>(`${ssoApi}/ldap`) });
  const values = useQuery({ queryKey: ["sso", "settings", "sso_ldap"], queryFn: () => api.get<Values>("/api/v1/settings/sso_ldap") });
  if (summary.isPending || values.isPending) return <Loading />;
  if (summary.error || values.error) return <ErrorBox error={summary.error ?? values.error} retry={() => void summary.refetch()} />;
  const settings = summary.data.ldap_settings;
  const runTest = async () => {
    try {
      setResult(await api.post<LdapTestResult>(`${ssoApi}/ldap/test`, {}));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("LDAP")}
        sub={t("Let people sign in with the accounts in your LDAP directory.")}
        back={{ to: "/admin/sso", label: t("Single sign-on") }}
        actions={
          <>
            <LinkButton to="/admin/sso/ldap/wizard">{t("Setup wizard")}</LinkButton>
            <Button variant="primary" onClick={() => void runTest()}>
              {t("Test LDAP Connection")}
            </Button>
          </>
        }
      />
      {result && (
        <Card title={t("Test result")}>
          <Stack gap="small">
            <p>
              <Badge tone={result.success ? "good" : "bad"}>{result.success ? t("Connected") : t("Failed")}</Badge>
            </p>
            <p>
              <Wrap><Data>{result.message}</Data></Wrap>
            </p>
            {result.user_count !== null && (
              <p>
                {t("People found: {count}", { count: result.user_count })}
              </p>
            )}
          </Stack>
        </Card>
      )}
      <Card title={t("Current values")}>
        <Facts
          items={[
            [t("Enabled for sign-in"), <Badge tone={settings.enabled ? "good" : "neutral"}>{settings.enabled ? t("Yes") : t("No")}</Badge>],
            [t("Server"), <Wrap><Data>{`${settings.host}:${String(settings.port)}`}</Data></Wrap>],
            [t("SSL"), <Badge tone={settings.use_ssl ? "good" : "neutral"}>{settings.use_ssl ? t("On") : t("Off")}</Badge>],
            [t("StartTLS"), <Badge tone={settings.use_tls ? "good" : "neutral"}>{settings.use_tls ? t("On") : t("Off")}</Badge>],
            [t("Base DN"), <Wrap><Data>{settings.base_dn}</Data></Wrap>],
            [t("User subtree"), <Wrap><Data>{settings.user_dn}</Data></Wrap>],
            [t("Login attribute"), <Wrap><Data>{settings.login_attr}</Data></Wrap>],
            [t("Administrator group"), <Wrap><Data>{settings.admin_group}</Data></Wrap>],
            [t("Required group"), <Wrap><Data>{settings.required_group}</Data></Wrap>],
          ]}
        />
      </Card>
      <Card title={t("Settings")}>
        <Form
          fields={ldapFields()}
          values={values.data}
          submitLabel={t("Save")}
          onSubmit={async (input) => {
            if (!(await none.ask(values.data?.auth_method, input.auth_method))) return;
            await api.put("/api/v1/settings/sso_ldap", input);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["sso"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Saved"));
          }}
        />
      </Card>
      {none.dialog}
    </Stack>
  );
}
