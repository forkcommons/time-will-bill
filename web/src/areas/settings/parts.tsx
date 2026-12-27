// Small parts shared by the settings screens.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, ConfirmDelete, Data, ErrorBox, Form, Loading, Row, Stack, t, useToast, type Field, type Values } from "../../kit";
import type { LogoState } from "./types/index.ts";

/** One page of the settings registry: read GET /api/v1/settings/<id>, save PUT. */
export function PageSettingsForm({ pageId, fields, onSaved }: { pageId: string; fields: Field[]; onSaved?: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings", pageId], queryFn: () => api.get<Values>(`/api/v1/settings/${pageId}`) });
  if (q.isPending) return <Loading />;
  if (q.error && !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  return (
    <Form
      key={pageId}
      fields={fields}
      values={q.data}
      onClearSecret={async (name) => {
        await api.put(`/api/v1/settings/${pageId}`, { [name]: null });
        await Promise.all([client.invalidateQueries({ queryKey: ["settings", pageId] }), client.invalidateQueries({ queryKey: ["me"] })]);
        onSaved?.();
        toast(t("Cleared"));
      }}
      onSubmit={async (next) => {
        await api.put(`/api/v1/settings/${pageId}`, next);
        await Promise.all([client.invalidateQueries({ queryKey: ["settings", pageId] }), client.invalidateQueries({ queryKey: ["me"] })]);
        onSaved?.();
        toast(t("Saved"));
      }}
    />
  );
}

/** The company logo: show it, upload a new one, remove it. */
export function LogoCard() {
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const q = useQuery({ queryKey: ["settings", "logo"], queryFn: () => api.get<LogoState>("/api/v1/settings/logo") });
  const done = async () => {
    await Promise.all([client.invalidateQueries({ queryKey: ["settings", "logo"] }), client.invalidateQueries({ queryKey: ["me"] })]);
  };
  const remove = async () => {
    await api.del("/api/v1/settings/logo");
    await done();
    toast(t("Company logo removed"));
  };
  return (
    <Card title={t("Company logo")}>
      <Stack>
        <ErrorBox error={q.error} retry={() => void q.refetch()} />
        {q.data?.logo_url && (
          <Row>
            <img src={q.data.logo_url} alt={t("Company logo")} style={{ maxHeight: "5rem", maxWidth: "100%" }} />
            <Button variant="danger" small onClick={() => setAsking(true)}>{t("Remove Logo")}</Button>
          </Row>
        )}
        {q.data && !q.data.logo_url && <p className="muted">{t("No logo yet. Upload a picture to see it on bills and the sign-in screen.")}</p>}
        <Form
          fields={[{ name: "logo", label: t("Upload New Logo"), type: "file", accept: "image/png,image/jpeg,image/gif,image/webp", required: true }]}
          submitLabel={t("Upload Logo")}
          onSubmit={async (values) => {
            const file = values.logo as File | undefined;
            if (!file) return;
            const data = new FormData();
            data.append("logo", file);
            await api.post("/api/v1/settings/logo", data);
            await done();
            toast(t("Company logo uploaded"));
          }}
        />
        {q.data?.logo_url && <p className="muted"><Data>{q.data.logo_url}</Data></p>}
      </Stack>
      <ConfirmDelete
        open={asking}
        title={t("Remove Logo")}
        lost={t("The logo is removed from bills and the sign-in screen.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Card>
  );
}
