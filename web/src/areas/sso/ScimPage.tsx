import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Card,
  Data,
  ErrorBox,
  Facts,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { ScimSummary } from "./types/index.ts";
import { scimFields, ssoApi , Wrap } from "./parts.tsx";

export default function ScimPage() {
  const client = useQueryClient();
  const toast = useToast();
  const summary = useQuery({ queryKey: ["sso", "scim"], queryFn: () => api.get<ScimSummary>(`${ssoApi}/scim`) });
  const values = useQuery({ queryKey: ["sso", "settings", "sso_scim"], queryFn: () => api.get<Values>("/api/v1/settings/sso_scim") });
  if (summary.isPending || values.isPending) return <Loading />;
  if (summary.error || values.error) return <ErrorBox error={summary.error ?? values.error} retry={() => void summary.refetch()} />;
  const data = summary.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("SCIM user provisioning")}
        sub={t("Let your identity provider create, change and disable accounts through SCIM 2.0.")}
        back={{ to: "/admin/sso", label: t("Single sign-on") }}
      />
      <Card title={t("Connection values")}>
        <Facts
          items={[
            [t("Turned on"), <Badge tone={data.enabled ? "good" : "neutral"}>{data.enabled ? t("Yes") : t("No")}</Badge>],
            [t("Bearer token"), <Badge tone={data.token_set ? "good" : "bad"}>{data.token_set ? t("Set") : t("Not set")}</Badge>],
            [t("SCIM base address"), <Wrap><Data>{data.base_url}</Data></Wrap>],
            [t("Users address"), <Wrap><Data>{data.users_url}</Data></Wrap>],
          ]}
        />
        <p className="muted">
          {t("In your identity provider choose SCIM 2.0, paste the users address, and enter the bearer token you set below.")}
        </p>
      </Card>
      <Card title={t("Settings")}>
        <Form
          fields={scimFields()}
          values={values.data}
          submitLabel={t("Save")}
          onSubmit={async (input) => {
            await api.put("/api/v1/settings/sso_scim", input);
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
