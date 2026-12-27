import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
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
  Row,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import type { ManageReply } from "./Manage.tsx";
import {
  applyPayrollMapping,
  configBody,
  integrationConfig,
  integrationsApi,
  prepareConfig,
  providerLabel,
  toField,
  type MappingUser,
} from "./parts.tsx";
import type { TestResult } from "./types/index.ts";

function credentialFields(info: ManageReply): Field[] {
  if (info.provider === "trello") {
    return [
      { name: "trello_api_key", label: t("Trello API key"), type: "text", required: true },
      { name: "trello_api_secret", label: t("Trello API secret"), type: "password" },
      { name: "trello_token", label: t("Trello token"), type: "password" },
    ];
  }
  if (info.provider === "linear") {
    return [
      { name: "linear_api_key", label: t("Personal API key"), type: "password", required: !info.linear_api_key_set },
    ];
  }
  const fields: Field[] = [
    { name: `${info.provider}_client_id`, label: t("OAuth client ID"), type: "text", required: true },
    { name: `${info.provider}_client_secret`, label: t("OAuth client secret"), type: "password" },
  ];
  if (info.provider === "microsoft_teams" || info.provider === "outlook_calendar") {
    fields.push({ name: `${info.provider}_tenant_id`, label: t("Tenant ID"), type: "text", placeholder: t("common") });
  }
  if (info.provider === "gitlab") {
    fields.push({
      name: "gitlab_instance_url",
      label: t("GitLab instance address"),
      type: "text",
      placeholder: "https://gitlab.com",
    });
  }
  return fields;
}

export default function IntegrationWizard() {
  const { provider } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [step, setStep] = useState(0);
  const [busy, setBusy] = useState(false);
  const [values, setValues] = useState<Values | null>(null);
  const query = useQuery({
    queryKey: ["links", "manage", provider],
    queryFn: () => api.get<ManageReply>(`${integrationsApi}/${encodeURIComponent(provider ?? "")}/manage`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const info = query.data!;
  const users: MappingUser[] = info.users ?? [];
  const baseConfig = integrationConfig(info.integration);
  const prepared = prepareConfig(info.config_schema, info.provider, users, baseConfig);
  const schema = prepared.schema;
  const showCredentials =
    info.can_edit_credentials && (info.auth_kind === "oauth" || info.auth_kind === "trello" || info.provider === "linear");
  const creds = info.credentials;
  const initial: Values = (() => {
    const base = prepared.values;
    if (!showCredentials) return base;
    if (info.provider === "trello") {
      return { ...base, trello_api_key: creds.api_key ?? creds.client_id ?? "", trello_api_secret: "", trello_token: "" };
    }
    if (info.provider === "linear") return { ...base, linear_api_key: "" };
    const withCreds: Values = {
      ...base,
      [`${info.provider}_client_id`]: creds.client_id ?? "",
      [`${info.provider}_client_secret`]: "",
    };
    if (info.provider === "microsoft_teams" || info.provider === "outlook_calendar") {
      withCreds[`${info.provider}_tenant_id`] = creds.tenant_id ?? "";
    }
    if (info.provider === "gitlab") withCreds.gitlab_instance_url = creds.instance_url ?? "";
    return withCreds;
  })();
  const allValues = values ?? initial;
  const steps: { id: string; title: string; fields: Field[] }[] = [];
  if (showCredentials) {
    steps.push({ id: "credentials", title: t("Credentials"), fields: credentialFields(info) });
  }
  for (const section of schema.sections) {
    const fields = schema.fields.filter((f) => section.fields.includes(f.name)).map(toField);
    if (fields.length) steps.push({ id: section.title, title: section.title, fields });
  }
  const reviewStep = steps.length;
  const total = steps.length + 1;
  const merge = (next: Values, only: Field[]) => {
    const merged = { ...allValues };
    for (const field of only) {
      if (next[field.name] !== undefined) merged[field.name] = next[field.name];
    }
    return merged;
  };
  const finish = async () => {
    setBusy(true);
    try {
      const body: Record<string, unknown> = {
        ...applyPayrollMapping(configBody(schema, allValues), info.provider, users, baseConfig),
        wizard_final_step: true,
        wizard_step: total,
      };
      if (showCredentials) {
        for (const field of steps[0]!.fields) {
          const value = allValues[field.name];
          if (field.type === "password" && (value === "" || value === null || value === undefined)) continue;
          if (value !== undefined) body[field.name] = value;
        }
      }
      const reply = await api.post<{ success: boolean; message: string; redirect_url: string | null }>(
        `${integrationsApi}/${info.provider}/wizard`,
        body,
      );
      await client.invalidateQueries({ queryKey: ["links"] });
      toast(reply.message);
      await navigate(reply.redirect_url ?? `/integrations/${info.provider}/manage`);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  const testConnection = async () => {
    setBusy(true);
    try {
      const reply = await api.post<TestResult>(`${integrationsApi}/${info.provider}/wizard/test-connection`, {});
      toast(reply.message, { tone: reply.success ? "good" : "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };
  const current = step < reviewStep ? steps[step] : null;
  return (
    <Stack gap="large">
      <PageHead
        title={t("{name} setup wizard", { name: providerLabel(info.provider) })}
        sub={t("Guided step-by-step configuration")}
        back={{ to: `/integrations/${info.provider}/manage`, label: t("Settings") }}
        actions={<LinkButton to="/integrations" small>{t("Cancel")}</LinkButton>}
      />
      <Card>
        <Stack>
          <Row between>
            <strong>{t("Step {step} of {total}", { step: step + 1, total })}</strong>
            <Badge tone="info">{current ? <Data>{current.title}</Data> : <span>{t("Review")}</span>}</Badge>
          </Row>
          {current ? (
            <Form
              key={current.id}
              fields={current.fields}
              values={Object.fromEntries(current.fields.map((f) => [f.name, allValues[f.name]]))}
              submitLabel={step + 1 === reviewStep ? t("Next") : t("Next")}
              onCancel={step > 0 ? () => setStep(step - 1) : undefined}
              cancelLabel={step > 0 ? t("Previous") : undefined}
              onSubmit={async (next: Values) => {
                setValues(merge(next, current.fields));
                setStep(step + 1);
              }}
            />
          ) : (
            <Stack>
              <p>{t("Review your configuration and click Finish to save.")}</p>
              <Facts
                items={Object.entries(allValues)
                  .filter(([, value]) => (value !== "" && value !== null && value !== undefined && !Array.isArray(value)) || (Array.isArray(value) && value.length > 0))
                  .map(([key, value]): [string, React.ReactNode] => {
                    const label =
                      steps.flatMap((s) => s.fields).find((f) => f.name === key)?.label ??
                      schema.fields.find((f) => f.name === key)?.label ??
                      key;
                    const secret = /secret|token|api_key/i.test(key);
                    return [
                      label,
                      secret ? (
                        <Badge tone="neutral">{t("Stored")}</Badge>
                      ) : (
                        <Data>{typeof value === "object" ? JSON.stringify(value) : String(value)}</Data>
                      ),
                    ];
                  })}
              />
              <Row>
                <Button small disabled={busy} onClick={() => void testConnection()}>
                  {t("Test connection")}
                </Button>
                <Button small disabled={busy || step === 0} onClick={() => setStep(step - 1)}>
                  {t("Previous")}
                </Button>
                <Button variant="primary" disabled={busy} onClick={() => void finish()}>
                  {t("Finish")}
                </Button>
              </Row>
            </Stack>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
