import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Data, Form, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { LoginInfo } from "./types/index.ts";

export default function PortalLogin() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const info = useQuery({ queryKey: ["portal", "login-info"], queryFn: () => api.get<LoginInfo>(`${portalApi}/login-info`) });
  const signIn = async (values: Values) => {
    const reply = await api.postOpen<{ ok: boolean; message?: string }>(`${portalApi}/login`, {
      username: values.username,
      password: values.password,
      remember: Boolean(values.remember),
    });
    toast(reply.message ?? t("Signed in."));
    client.clear();
    await navigate("/client-portal");
  };
  const branded = info.data?.portal_client;
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead
        title={branded ? branded.name : t("Client Portal")}
        raw={Boolean(branded)}
        sub={branded ? t("Sign in to your dedicated portal") : t("View your projects and invoices")}
      />
      <Card title={t("Sign in to Client Portal")}>
        <Stack gap="small">
          <p className="muted">{t("Enter your portal credentials to access your projects and invoices")}</p>
          <Form
            noGuard
            fields={[
              { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "username" },
              { name: "password", label: t("Password"), type: "password", required: true, autoComplete: "current-password" },
              { name: "remember", label: t("Remember me"), type: "switch" },
            ]}
            submitLabel={t("Sign in")}
            onSubmit={signIn}
          />
          {branded?.portal_username && (
            <p className="muted">{t("Portal username")}: <Data>{branded.portal_username}</Data></p>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
