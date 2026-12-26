import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import {
  api, Button, Card, Data, DataTable, DateText, Dialog, ErrorBox, LinkButton, PageHead, Stack, t, tn,
  useLive, useToast, type Page,
} from "../../kit";
import { apiTokensApi, ScopeBadges, TokenStatus } from "./parts.tsx";
import type { ApiTokenRow } from "./types/index.ts";

interface Confirm {
  kind: "toggle" | "delete";
  token: ApiTokenRow;
}

export default function ApiTokenList() {
  const client = useQueryClient();
  const toast = useToast();
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  useLive("api_token.", () => void client.invalidateQueries({ queryKey: ["api-tokens"] }));

  const runConfirm = async () => {
    if (!confirm) return;
    setBusy(true);
    setError(null);
    try {
      if (confirm.kind === "delete") {
        await api.del(`${apiTokensApi}/${confirm.token.id}`);
        toast(t("Token deleted successfully"));
      } else {
        await api.post(`${apiTokensApi}/${confirm.token.id}/toggle`, {});
        toast(confirm.token.is_active ? t("Token deactivated successfully") : t("Token activated successfully"));
      }
      await client.invalidateQueries({ queryKey: ["api-tokens"] });
      setConfirm(null);
    } catch (problem) {
      setError(problem);
    } finally {
      setBusy(false);
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("API Tokens")}
        sub={t("Manage REST API authentication tokens")}
        actions={<LinkButton to="/admin/api-tokens/new" variant="primary">{t("Create Token")}</LinkButton>}
      />
      <Card title={t("API Documentation")}>
        <Stack gap="small">
          <p className="muted">{t("Read the complete REST API documentation. It works without internet.")}</p>
          <div>
            <a className="btn" href="/api/docs/" target="_blank" rel="noreferrer">{t("Open API documentation")}</a>
          </div>
        </Stack>
      </Card>
      <Card>
        <DataTable<ApiTokenRow>
          id="api-tokens"
          load={(params) => api.get<Page<ApiTokenRow>>(apiTokensApi, params)}
          search={false}
          columns={[
            {
              id: "name",
              label: t("Name"),
              sort: true,
              render: (token) => (
                <span className="stack small">
                  <strong data-raw="">{token.name}</strong>
                  {token.description && <span className="muted" data-raw="">{token.description}</span>}
                </span>
              ),
            },
            { id: "username", label: t("User"), sort: true, render: (token) => <Data>{token.username}</Data> },
            { id: "token_prefix", label: t("Token Prefix"), render: (token) => <Data>{token.token_prefix}…</Data> },
            { id: "scopes", label: t("Scopes"), render: (token) => <ScopeBadges token={token} /> },
            { id: "status", label: t("Status"), render: (token) => <TokenStatus status={token.status} /> },
            {
              id: "last_used_at",
              label: t("Last Used"),
              sort: true,
              render: (token) => token.last_used_at
                ? (
                  <span className="stack small">
                    <span style={{ whiteSpace: "nowrap" }}><DateText value={token.last_used_at} /></span>
                    <span className="muted" style={{ whiteSpace: "nowrap" }}>{tn("{count} use", "{count} uses", token.usage_count)}</span>
                  </span>
                )
                : <span className="muted">{t("Never")}</span>,
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (token) => (
                <span className="row" style={{ flexWrap: "nowrap" }}>
                  <Button small onClick={() => { setError(null); setConfirm({ kind: "toggle", token }); }}>
                    {token.is_active ? t("Deactivate") : t("Activate")}
                  </Button>
                  <Button small variant="danger" onClick={() => { setError(null); setConfirm({ kind: "delete", token }); }}>
                    {t("Delete")}
                  </Button>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No API tokens created yet"),
            text: t("Create your first token to start using the REST API"),
            action: <LinkButton to="/admin/api-tokens/new" variant="primary">{t("Create Token")}</LinkButton>,
          }}
        />
      </Card>
      <Dialog
        open={confirm !== null}
        title={confirm?.kind === "delete"
          ? t("Delete Token")
          : confirm?.token.is_active ? t("Deactivate Token") : t("Activate Token")}
        onClose={() => setConfirm(null)}
        actions={
          <>
            <Button onClick={() => setConfirm(null)}>{t("Cancel")}</Button>
            <Button
              variant={confirm?.kind === "delete" ? "danger" : "primary"}
              disabled={busy}
              onClick={() => void runConfirm()}
            >
              {confirm?.kind === "delete"
                ? t("Delete")
                : confirm?.token.is_active ? t("Deactivate") : t("Activate")}
            </Button>
          </>
        }
      >
        <p>
          {confirm?.kind === "delete"
            ? t("Delete the token {name}? Any program that uses it stops working. This cannot be undone.", { name: confirm?.token.name ?? "" })
            : confirm?.token.is_active
              ? t("Deactivate the token {name}? Programs that use it stop working until it is activated again.", { name: confirm?.token.name ?? "" })
              : t("Activate the token {name} again?", { name: confirm?.token.name ?? "" })}
        </p>
        <ErrorBox error={error} />
      </Dialog>
    </Stack>
  );
}
