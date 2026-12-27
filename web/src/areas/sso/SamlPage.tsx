import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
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
import type { SamlSummary } from "./types/index.ts";
import { samlFields, ssoApi , Wrap } from "./parts.tsx";

export default function SamlPage() {
  const client = useQueryClient();
  const toast = useToast();
  const summary = useQuery({ queryKey: ["sso", "saml"], queryFn: () => api.get<SamlSummary>(`${ssoApi}/saml`) });
  const values = useQuery({ queryKey: ["sso", "settings", "sso_saml"], queryFn: () => api.get<Values>("/api/v1/settings/sso_saml") });
  if (summary.isPending || values.isPending) return <Loading />;
  if (summary.error || values.error) return <ErrorBox error={summary.error ?? values.error} retry={() => void summary.refetch()} />;
  const data = summary.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("SAML")}
        sub={t("Let people sign in through a SAML 2.0 identity provider such as Okta, Entra or Google Workspace.")}
        back={{ to: "/admin/sso", label: t("Single sign-on") }}
      />
      {!data.app_base_url_set && (
        <Card title={t("Office web address")}>
          <p>{t("Set the office web address in Office settings before people can sign in with SAML.")}</p>
          <LinkButton to="/settings/office">{t("Open office settings")}</LinkButton>
        </Card>
      )}
      <Card title={t("Service provider values")}>
        <Facts
          items={[
            [t("Turned on"), <Badge tone={data.enabled ? "good" : "neutral"}>{data.enabled ? t("Yes") : t("No")}</Badge>],
            [t("Program entity ID"), <Wrap><Data>{data.sp_entity_id}</Data></Wrap>],
            [t("Program callback address"), <Wrap><Data>{data.sp_acs_url}</Data></Wrap>],
            [t("Program metadata address"), <Wrap><Data>{data.metadata_url}</Data></Wrap>],
            [t("Program certificate"), <Badge tone={data.sp_cert_set ? "good" : "neutral"}>{data.sp_cert_set ? t("Set") : t("Not set")}</Badge>],
            [t("Program private key"), <Badge tone={data.sp_key_set ? "good" : "neutral"}>{data.sp_key_set ? t("Set") : t("Not set")}</Badge>],
            [t("Provider entity ID"), data.idp_entity_id ? <Wrap><Data>{data.idp_entity_id}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
            [t("Provider sign-in address"), data.idp_sso_url ? <Wrap><Data>{data.idp_sso_url}</Data></Wrap> : <span className="muted">{t("Not set")}</span>],
            [t("Provider certificate"), <Badge tone={data.idp_cert_set ? "good" : "bad"}>{data.idp_cert_set ? t("Set") : t("Not set")}</Badge>],
            [t("Require a signed assertion"), <Badge tone={data.want_assertions_signed ? "good" : "warn"}>{data.want_assertions_signed ? t("Yes") : t("No")}</Badge>],
          ]}
        />
        <p className="muted">
          {t("Give the program metadata address to your identity provider, or paste the provider values in the settings below.")}
        </p>
      </Card>
      <Card title={t("Settings")}>
        <Form
          fields={samlFields()}
          values={values.data}
          submitLabel={t("Save")}
          onSubmit={async (input) => {
            await api.put("/api/v1/settings/sso_saml", input);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["sso"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Saved"));
          }}
        />
      </Card>
    </Stack>
  );
}
