import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Card, Data, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import type { TwoFactorStatus } from "./types/index.ts";

export default function TwoFactor() {
  const client = useQueryClient();
  const toast = useToast();
  const [codes, setCodes] = useState<string[]>([]);
  const status = useQuery({ queryKey: ["profile", "2fa"], queryFn: () => api.get<TwoFactorStatus>("/api/v1/profile/2fa") });
  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["profile"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    await status.refetch();
  };
  const enable = async (values: Values) => {
    const reply = await api.post<{ recovery_codes?: string[] }>("/api/v1/profile/2fa", { action: "enable", code: values.code });
    setCodes(reply.recovery_codes ?? []);
    await refresh();
    toast(t("Two-factor authentication enabled."));
  };
  const disable = async (values: Values) => {
    await api.post("/api/v1/profile/2fa", { action: "disable", code: values.code });
    setCodes([]);
    await refresh();
    toast(t("Two-factor authentication disabled."));
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Two-factor authentication")}
        sub={t("Add an extra layer of security using an authenticator app")}
        back={{ to: "/profile", label: t("My Profile") }}
      />
      <ErrorBox error={status.error} retry={() => void status.refetch()} />
      {status.isPending && <Loading />}
      {codes.length > 0 && (
        <Card title={t("Recovery codes")}>
          <p>{t("Keep these codes in a safe place. Each code works once, if you lose your authenticator app. They are shown only now.")}</p>
          <ul>
            {codes.map((code) => <li key={code}><Data>{code}</Data></li>)}
          </ul>
        </Card>
      )}
      {status.data && (
        <Card title={status.data.enabled ? t("Two-factor authentication is on") : t("Set up two-factor authentication")}>
          <Stack>
            <div className="row">
              <Badge tone={status.data.enabled ? "good" : "warn"}>
                {status.data.enabled ? t("On") : t("Off")}
              </Badge>
              {status.data.enabled && (
                <span className="muted">{t("{count} recovery codes left", { count: status.data.recovery_codes_remaining })}</span>
              )}
            </div>
            {!status.data.enabled && (
              <>
                <p>{t("Add this secret to your authenticator app, then enter the 6-digit code it shows.")}</p>
                {status.data.secret && (
                  <p className="richtext"><Data>{status.data.secret}</Data></p>
                )}
                {status.data.provisioning_uri && (
                  <p className="muted richtext"><Data>{status.data.provisioning_uri}</Data></p>
                )}
                <Form
                  fields={[{ name: "code", label: t("Enter the 6-digit code"), type: "text", required: true, autoComplete: "one-time-code", placeholder: "123 456" }]}
                  submitLabel={t("Enable 2FA")}
                  onSubmit={enable}
                />
              </>
            )}
            {status.data.enabled && (
              <Form
                fields={[{ name: "code", label: t("Enter a current code to disable"), type: "text", required: true, autoComplete: "one-time-code", placeholder: "123 456" }]}
                submitLabel={t("Disable 2FA")}
                onSubmit={disable}
              />
            )}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
