import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import { api, Card, Data, ErrorBox, Facts, Form, LinkButton, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { PortalNav, portalApi } from "./parts.tsx";
import type { SetPasswordInfo } from "./types/index.ts";

export default function PortalSetPassword() {
  const [params] = useSearchParams();
  const token = params.get("token") ?? "";
  const toast = useToast();
  const [done, setDone] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ["portal", "set-password", token],
    queryFn: () => api.get<SetPasswordInfo>(`${portalApi}/set-password/${encodeURIComponent(token)}`),
    enabled: Boolean(token),
  });
  const submit = async (values: Values) => {
    const reply = await api.post<{ message: string }>(`${portalApi}/set-password`, {
      token,
      password: values.password,
      password_confirm: values.password_confirm,
    });
    setDone(reply.message);
    toast(reply.message);
  };
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Set Your Password")} sub={t("Set a password for your client portal account")} />
      {!token && (
        <Card>
          <p>{t("Invalid or missing password setup token.")}</p>
          <LinkButton to="/client-portal/login">{t("Sign in")}</LinkButton>
        </Card>
      )}
      {token && query.isError && (
        <>
          <ErrorBox error={query.error} retry={() => void query.refetch()} />
          <div><LinkButton to="/client-portal/login">{t("Sign in")}</LinkButton></div>
        </>
      )}
      {token && query.isPending && <Loading />}
      {query.data && (
        <Card title={t("Set Password")}>
          <Stack gap="small">
            <Facts
              items={[
                [t("Client"), <Data key="c">{query.data.client_name}</Data>],
                [t("Username"), <Data key="u">{query.data.portal_username ?? "—"}</Data>],
              ]}
            />
            {done ? (
              <>
                <p role="status">{done}</p>
                <div><LinkButton to="/client-portal/login" variant="primary">{t("Sign in")}</LinkButton></div>
              </>
            ) : (
              <Form
                fields={[
                  { name: "password", label: t("Password"), type: "password", required: true, help: t("Password must be at least 8 characters long"), autoComplete: "new-password" },
                  { name: "password_confirm", label: t("Confirm Password"), type: "password", required: true, autoComplete: "new-password" },
                ]}
                submitLabel={t("Set Password")}
                onSubmit={submit}
              />
            )}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
