import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Button,
  Card,
  ErrorBox,
  Facts,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
  type Values,
} from "../../kit";
import { integrationsApi, syncFields } from "./parts.tsx";
import type { Choices, Integration, Page, TestResult } from "./types/index.ts";

type CertificateInfo = {
  address: string;
  fingerprint: string;
  trusted_fingerprint: string | null;
};

export default function CaldavSetup() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [certificate, setCertificate] = useState<CertificateInfo | null>(null);
  const query = useQuery({
    queryKey: ["calsync", "integrations", "caldav"],
    queryFn: () => api.get<Page<Integration>>(integrationsApi, { provider: "caldav", per_page: 1 }),
  });
  const choices = useQuery({
    queryKey: ["calsync", "choices"],
    queryFn: () => api.get<Choices>(`${integrationsApi}/choices`),
  });

  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;

  const existing = query.data?.items[0];
  const settings = existing?.sync_settings;
  const values: Values = {
    server_url: settings?.server_url ?? "",
    calendar_url: settings?.calendar_url ?? "",
    calendar_name: settings?.calendar_name ?? "",
    username: settings?.username ?? "",
    password: "",
    verify_ssl: settings?.verify_ssl ?? true,
    default_project_id: settings?.default_project_id != null ? String(settings.default_project_id) : "",
    lookback_days: settings?.lookback_days ?? 90,
    sync_direction: settings?.sync_direction ?? "calendar_to_time_tracker",
    sync_interval: settings?.sync_interval ?? 60,
    auto_sync: settings?.auto_sync ?? false,
  };
  const fields = syncFields("caldav", choices.data?.projects ?? [], false).filter(
    (field) => field.name !== "lookahead_days",
  );

  const save = async (input: Values) => {
    const reply = await api.post<{ integration: Integration }>(`${integrationsApi}/caldav`, input);
    await client.invalidateQueries({ queryKey: ["calsync"] });
    toast(t("CalDAV integration configured successfully."));
    await navigate(`/calendar/integrations/${reply.integration.id}`);
  };

  const testNow = async () => {
    if (!existing) return;
    try {
      const result = await api.post<TestResult>(`${integrationsApi}/${existing.id}/test`, {});
      toast(result.message, { tone: result.success ? "good" : "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };

  const canTrustCertificate = me.user.is_admin || me.permissions.includes("manage_settings");
  const showCertificate = async () => {
    if (!existing) return;
    try {
      const reply = await api.get<CertificateInfo>(`${integrationsApi}/${existing.id}/certificate`);
      setCertificate(reply);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const trustCertificate = async () => {
    if (!existing || !certificate) return;
    try {
      await api.post(`${integrationsApi}/${existing.id}/trust-certificate`, {
        fingerprint: certificate.fingerprint,
      });
      toast(t("The certificate is approved for this server."));
      setCertificate({ ...certificate, trusted_fingerprint: certificate.fingerprint });
      await client.invalidateQueries({ queryKey: ["calsync"] });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("CalDAV Calendar Setup")}
        sub={t("Connect to a CalDAV server (for example Zimbra) to import calendar events")}
        back={{ to: "/calendar/integrations", label: t("Calendar Integrations") }}
        actions={
          existing ? (
            <Button onClick={() => void testNow()}>{t("Test Connection")}</Button>
          ) : undefined
        }
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={t("Save Configuration")}
          onSubmit={save}
          onCancel={() => void navigate("/calendar/integrations")}
        />
      </Card>
      {existing && (
        <Card title={t("Test Connection")}>
          <Stack>
            <p className="muted">
              {t("After saving, you can test the connection and discover available calendars.")}
            </p>
            <div>
              <Button onClick={() => void testNow()}>{t("Test Connection")}</Button>
            </div>
          </Stack>
        </Card>
      )}
      {existing && canTrustCertificate && (
        <Card title={t("Server certificate")}>
          <Stack>
            <p>
              {t("A server with a self-made certificate is not trusted until an administrator approves its fingerprint.")}
            </p>
            <div>
              <Button onClick={() => void showCertificate()}>{t("Show certificate fingerprint")}</Button>
            </div>
            {certificate && (
              <Stack>
                <Facts
                  items={[
                    [t("Address"), certificate.address],
                    [t("SHA-256 fingerprint"), certificate.fingerprint],
                  ]}
                />
                {certificate.trusted_fingerprint === certificate.fingerprint ? (
                  <p>{t("This certificate is approved.")}</p>
                ) : (
                  <div>
                    <Button variant="primary" onClick={() => void trustCertificate()}>
                      {t("Trust this certificate")}
                    </Button>
                  </div>
                )}
              </Stack>
            )}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
