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
import {
  applyPayrollMapping,
  authKindLabel,
  configBody,
  connectProvider,
  integrationConfig,
  integrationsApi,
  prepareConfig,
  providerLabel,
  toField,
  type MappingUser,
} from "./parts.tsx";
import type { ConfigSchema, Integration, SyncResult, TestResult } from "./types/index.ts";

export interface ManageReply {
  provider: string;
  display_name: string;
  description: string;
  icon: string;
  auth_kind: string;
  is_global: boolean;
  has_setup_wizard: boolean;
  integration: Integration | null;
  config_schema: ConfigSchema;
  credentials: Record<string, unknown>;
  linear_api_key_set: boolean;
  redirect_uri: string;
  can_edit_credentials: boolean;
  users?: MappingUser[];
}

function credentialFields(info: ManageReply): Field[] {
  const provider = info.provider;
  if (provider === "trello") {
    return [
      { name: "trello_api_key", label: t("Trello API key"), type: "text", required: true },
      { name: "trello_api_secret", label: t("Trello API secret"), type: "password", help: t("Leave empty to keep the stored secret.") },
      { name: "trello_token", label: t("Trello token"), type: "password", help: t("The token Trello gives after you allow access. Leave empty to keep the stored token.") },
    ];
  }
  if (provider === "linear") {
    return [
      {
        name: "linear_api_key",
        label: t("Personal API key"),
        type: "password",
        required: !info.linear_api_key_set,
        help: t("From Linear: Settings, API, Personal API keys. Leave empty to keep the stored key."),
      },
    ];
  }
  const fields: Field[] = [
    { name: `${provider}_client_id`, label: t("OAuth client ID"), type: "text", required: true },
    {
      name: `${provider}_client_secret`,
      label: t("OAuth client secret"),
      type: "password",
      help: t("Leave empty to keep the stored secret."),
    },
  ];
  if (provider === "microsoft_teams" || provider === "outlook_calendar") {
    fields.push({
      name: `${provider}_tenant_id`,
      label: t("Tenant ID"),
      type: "text",
      placeholder: t("common"),
      help: t("Leave empty for common, which accepts work, school and personal accounts."),
    });
  }
  if (provider === "gitlab") {
    fields.push({
      name: "gitlab_instance_url",
      label: t("GitLab instance address"),
      type: "text",
      placeholder: "https://gitlab.com",
      help: t("Use https://gitlab.com or the address of your own GitLab."),
    });
  }
  return fields;
}

export default function IntegrationManage() {
  const { provider } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ["links", "manage", provider],
    queryFn: () => api.get<ManageReply>(`${integrationsApi}/${encodeURIComponent(provider ?? "")}/manage`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const info = query.data!;
  const refresh = () => client.invalidateQueries({ queryKey: ["links"] });
  const schema = info.config_schema;
  const config = integrationConfig(info.integration);
  const users = info.users ?? [];
  const prepared = prepareConfig(schema, info.provider, users, config);
  const showCredentials =
    info.can_edit_credentials && (info.auth_kind === "oauth" || info.auth_kind === "trello" || info.provider === "linear");
  const creds = info.credentials;
  const credValues: Values = (() => {
    if (info.provider === "trello") {
      return { trello_api_key: creds.api_key ?? creds.client_id ?? "", trello_api_secret: "", trello_token: "" };
    }
    if (info.provider === "linear") return { linear_api_key: "" };
    const values: Values = {
      [`${info.provider}_client_id`]: creds.client_id ?? "",
      [`${info.provider}_client_secret`]: "",
    };
    if (info.provider === "microsoft_teams" || info.provider === "outlook_calendar") {
      values[`${info.provider}_tenant_id`] = creds.tenant_id ?? "";
    }
    if (info.provider === "gitlab") values.gitlab_instance_url = creds.instance_url ?? "";
    return values;
  })();
  const testConnection = async () => {
    setBusy("test");
    try {
      const reply = await api.post<TestResult>(`${integrationsApi}/${info.provider}/wizard/test-connection`, {});
      toast(reply.message, { tone: reply.success ? "good" : "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={providerLabel(info.provider)}
        sub={<Data>{info.description}</Data>}
        back={{ to: "/integrations", label: t("Integrations") }}
        actions={
          <Row>
            {info.has_setup_wizard && (
              <LinkButton to={`/integrations/${info.provider}/wizard`} small>{t("Setup wizard")}</LinkButton>
            )}
            {info.integration && (
              <LinkButton to={`/integrations/${info.integration.id}`} small>{t("View")}</LinkButton>
            )}
          </Row>
        }
      />
      <Card>
        <Facts
          items={[
            [t("Sign-in"), <Data>{authKindLabel(info.auth_kind)}</Data>],
            [
              t("Scope"),
              <span><Data>{info.is_global ? t("Shared by the office") : t("For one person")}</Data></span>,
            ],
            [
              t("Status"),
              info.integration ? (
                <Badge tone={info.integration.is_active ? "good" : "neutral"}>
                  {info.integration.is_active ? t("Active") : t("Inactive")}
                </Badge>
              ) : (
                <Badge tone="neutral">{t("Not set up")}</Badge>
              ),
            ],
          ]}
        />
        <Row>
          <Button small disabled={busy !== null} onClick={() => void testConnection()}>
            {t("Test connection")}
          </Button>
          {info.integration && (
            <Button
              small
              disabled={busy !== null}
              onClick={async () => {
                setBusy("sync");
                try {
                  const reply = await api.post<SyncResult>(`${integrationsApi}/${info.integration!.id}/sync`, {});
                  await refresh();
                  toast(reply.message);
                } catch (error) {
                  toast((error as Error).message, { tone: "bad" });
                } finally {
                  setBusy(null);
                }
              }}
            >
              {t("Sync now")}
            </Button>
          )}
          {info.auth_kind === "oauth" && (
            <Button
              small
              disabled={busy !== null}
              onClick={async () => {
                try {
                  const result = await connectProvider(info.provider);
                  if (result.navigateTo) await navigate(result.navigateTo);
                  else if (result.message) toast(result.message);
                } catch (error) {
                  toast((error as Error).message, { tone: "bad" });
                }
              }}
            >
              {t("Connect")}
            </Button>
          )}
        </Row>
      </Card>
      {showCredentials && (
        <Card title={t("OAuth credentials")}>
          <Stack>
            {info.provider !== "linear" && info.provider !== "trello" && (
              <Facts
                items={[
                  [
                    t("Redirect address"),
                    <span className="row" style={{ flexWrap: "wrap", minWidth: 0 }}>
                      <span style={{ overflowWrap: "anywhere", minWidth: 0 }}><Data>{info.redirect_uri}</Data></span>
                      <Button
                        small
                        onClick={() => {
                          void navigator.clipboard?.writeText(info.redirect_uri).then(() => toast(t("Copied")));
                        }}
                      >
                        {t("Copy")}
                      </Button>
                    </span>,
                  ],
                ]}
              />
            )}
            <Form
              key={`${info.provider}-${String(creds.secret_set)}`}
              submitLabel={t("Save credentials")}
              fields={credentialFields(info)}
              values={credValues}
              onSubmit={async (values: Values) => {
                await api.post(`${integrationsApi}/${info.provider}/manage`, {
                  ...values,
                  action: info.provider === "linear" ? "update_linear_api_key" : "update_credentials",
                });
                await refresh();
                toast(t("Credentials saved"));
              }}
            />
          </Stack>
        </Card>
      )}
      <Card title={t("Configuration")}>
        {prepared.schema.fields.length === 0 ? (
          <p className="muted">{t("This service has no extra settings.")}</p>
        ) : (
          <Form
            fields={prepared.schema.fields.map(toField)}
            values={prepared.values}
            submitLabel={t("Save configuration")}
            onSubmit={async (values: Values) => {
              const body = applyPayrollMapping(
                { ...configBody(prepared.schema, values), action: "update_config" },
                info.provider,
                users,
                config,
              );
              await api.post(`${integrationsApi}/${info.provider}/manage`, body);
              await refresh();
              toast(t("Configuration saved"));
            }}
          />
        )}
      </Card>
    </Stack>
  );
}
