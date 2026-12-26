import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  EmptyState,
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
import { Wrap } from "./parts.tsx";
import type {
  OAuthApplication,
  OAuthApplicationList,
  OAuthApplicationWithSecret,
  OAuthRotateResult,
} from "./types/index.ts";

const appsApi = "/api/v1/oauth/applications";

function SecretCard({ name, clientId, secret }: { name: string; clientId: string; secret: string }) {
  return (
    <Card title={t("Client secret (shown once)")}>
      <Stack gap="small">
        <p>
          {t("Application")}: <strong data-raw="">{name}</strong> (<Wrap><Data>{clientId}</Data></Wrap>)
        </p>
        <pre data-raw style={{ whiteSpace: "pre-wrap", overflowWrap: "anywhere" }}>{secret}</pre>
        <p className="muted">{t("Copy this secret now. It will not be shown again.")}</p>
      </Stack>
    </Card>
  );
}

export default function OAuthAppsPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [secret, setSecret] = useState<{ name: string; clientId: string; secret: string } | null>(null);
  const [deleting, setDeleting] = useState<OAuthApplication | null>(null);
  const query = useQuery({ queryKey: ["sso", "oauth-apps"], queryFn: () => api.get<OAuthApplicationList>(appsApi) });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const apps = query.data.applications;
  const refresh = async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sso", "oauth-apps"] }),
      client.invalidateQueries({ queryKey: ["sso", "overview"] }),
    ]);
  };
  const rotate = async (app: OAuthApplication) => {
    try {
      const reply = await api.post<OAuthRotateResult>(`${appsApi}/${app.id}/rotate`, {});
      setSecret({ name: reply.application.name, clientId: reply.application.client_id, secret: reply.client_secret });
      await refresh();
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("OAuth applications")}
        sub={t("Register other programs that may use this account through OAuth 2.0.")}
        back={{ to: "/admin/sso", label: t("Single sign-on") }}
      />
      {secret && <SecretCard name={secret.name} clientId={secret.clientId} secret={secret.secret} />}
      <Card title={t("Create application")}>
        <Form
          fields={[
            { name: "name", label: t("Name"), type: "text", required: true },
            { name: "description", label: t("Description"), type: "textarea" },
            {
              name: "redirect_uris",
              label: t("Callback addresses (one per line)"),
              type: "textarea",
              placeholder: t("https://example.com/callback"),
              help: t("The program sends the person back to one of these addresses after sign-in."),
            },
            {
              name: "allowed_scopes",
              label: t("Allowed scopes (comma-separated)"),
              type: "text",
              placeholder: t("read:projects,read:time_entries,write:time_entries"),
            },
            {
              name: "is_confidential",
              label: t("Confidential client (gets a client secret)"),
              type: "switch",
            },
          ]}
          values={{
            name: "",
            description: "",
            redirect_uris: "",
            allowed_scopes: "read:projects,read:time_entries,write:time_entries",
            is_confidential: true,
          }}
          submitLabel={t("Create")}
          onSubmit={async (input: Values) => {
            const redirects = String(input.redirect_uris ?? "")
              .split(/[\n,]/)
              .map((line) => line.trim())
              .filter(Boolean);
            const created = await api.post<OAuthApplicationWithSecret>(appsApi, {
              name: input.name,
              description: input.description ?? "",
              redirect_uris: redirects,
              allowed_scopes: input.allowed_scopes ?? "",
              is_confidential: Boolean(input.is_confidential),
            });
            if (created.client_secret) {
              setSecret({ name: created.name, clientId: created.client_id, secret: created.client_secret });
            }
            await refresh();
            toast(t("Application created"));
          }}
        />
      </Card>
      <Card title={t("Registered applications")}>
        {apps.length === 0 ? (
          <EmptyState
            title={t("No OAuth applications yet")}
            text={t("Create an application above for each program that needs access to this office.")}
          />
        ) : (
          <Stack>
            {apps.map((app) => (
              <Card
                key={app.id}
                title={app.name}
                actions={
                  <>
                    <Button small onClick={() => void rotate(app)}>{t("Rotate secret")}</Button>
                    <Button small variant="danger" onClick={() => setDeleting(app)}>{t("Delete")}</Button>
                  </>
                }
              >
                <Facts
                  items={[
                    [t("Client ID"), <Wrap><Data>{app.client_id}</Data></Wrap>],
                    [t("Description"), app.description ? <Wrap><Data>{app.description}</Data></Wrap> : <span className="muted">—</span>],
                    [t("Callback addresses"), app.redirect_uris.length ? <Wrap><Data>{app.redirect_uris.join(", ")}</Data></Wrap> : <span className="muted">—</span>],
                    [t("Allowed scopes"), app.allowed_scopes.length ? <Wrap><Data>{app.allowed_scopes.join(", ")}</Data></Wrap> : <span className="muted">—</span>],
                    [t("Confidential client"), <Badge tone={app.is_confidential ? "info" : "neutral"}>{app.is_confidential ? t("Yes") : t("No")}</Badge>],
                    [t("Active"), <Badge tone={app.is_active ? "good" : "neutral"}>{app.is_active ? t("Yes") : t("No")}</Badge>],
                  ]}
                />
              </Card>
            ))}
          </Stack>
        )}
      </Card>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete this OAuth application?")}
        lost={t("The application cannot use this account again. Its tokens and sign-in codes are removed.")}
        onClose={() => setDeleting(null)}
        onDelete={async () => {
          if (!deleting) return;
          await api.del(`${appsApi}/${deleting.id}`);
          await refresh();
          toast(t("Application deleted"));
        }}
      />
    </Stack>
  );
}
