import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api, Button, Card, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useSettings, useToast, type Values,
} from "../../kit";
import { apiTokensApi } from "./parts.tsx";
import type { ApiTokenCreated, ScopesReply } from "./types/index.ts";

interface UserChoice {
  id: number;
  username: string;
  name: string;
}

export default function ApiTokenCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const defaultDays = Number(settings.api_token_default_expiry_days ?? "90");
  const defaultHelp = defaultDays > 0
    ? t("Leave empty to use the office default of {days} days.", { days: defaultDays })
    : t("Leave empty: the office default lets the key never expire.");
  const tokenInput = useRef<HTMLInputElement>(null);
  const [created, setCreated] = useState<ApiTokenCreated | null>(null);
  const scopes = useQuery({
    queryKey: ["api-token-scopes"],
    queryFn: () => api.get<ScopesReply>(`${apiTokensApi}/scopes`),
  });
  const users = useQuery({
    queryKey: ["users", "choices"],
    queryFn: () => api.get<{ items: UserChoice[] }>("/api/v1/users/choices"),
  });

  const create = async (values: Values) => {
    const never = Boolean(values.never_expires);
    const typed = values.expires_days === null || values.expires_days === "" || values.expires_days === undefined
      ? null
      : Number(values.expires_days);
    const expires = never ? 0 : typed !== null && Number.isFinite(typed) ? typed : null;
    const reply = await api.post<ApiTokenCreated>(apiTokensApi, {
      name: String(values.name ?? "").trim(),
      description: values.description ? String(values.description).trim() : null,
      user_id: Number(values.user_id),
      scopes: (values.scopes as string[] | undefined) ?? [],
      expires_days: expires,
    });
    setCreated(reply);
    await client.invalidateQueries({ queryKey: ["api-tokens"] });
    toast(t("API token created successfully"));
  };

  const copy = async () => {
    if (!created) return;
    try {
      if (navigator.clipboard?.writeText) await navigator.clipboard.writeText(created.token);
      else {
        tokenInput.current?.select();
        document.execCommand?.("copy");
      }
      toast(t("Token copied to clipboard!"));
    } catch {
      toast(t("Could not copy. Select the token and copy it yourself."), { tone: "bad" });
    }
  };

  if (created) {
    return (
      <Stack gap="large">
        <PageHead
          title={t("API Token Created")}
          sub={t("Copy this token now. You will not see it again.")}
          back={{ to: "/admin/api-tokens", label: t("API Tokens") }}
        />
        <Card title={t("Your API Token")}>
          <Stack>
            <p><strong>{t("This is the only time you will see this token. Copy it now and store it securely.")}</strong></p>
            <div className="field">
              <label htmlFor="new-token-value">{t("Your API Token")}</label>
              <div className="row">
                <input
                  id="new-token-value"
                  ref={tokenInput}
                  readOnly
                  value={created.token}
                  aria-label={t("Your API Token")}
                  onFocus={(e) => e.target.select()}
                />
                <Button onClick={() => void copy()}>{t("Copy")}</Button>
              </div>
            </div>
            <p className="muted">{t("Use this token in the Authorization header with Bearer, or in the X-API-Key header.")}</p>
            <div>
              <LinkButton to="/admin/api-tokens" variant="primary">{t("I've Saved My Token")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </Stack>
    );
  }

  const ready = scopes.data && users.data;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Create API Token")}
        sub={t("Create a key for the REST API")}
        back={{ to: "/admin/api-tokens", label: t("API Tokens") }}
      />
      <Card>
        <ErrorBox error={scopes.error ?? users.error} retry={() => { void scopes.refetch(); void users.refetch(); }} />
        {!ready && !scopes.error && !users.error && <Loading />}
        {ready && (
          <Form
            values={{ user_id: String(users.data.items[0]?.id ?? ""), scopes: [], never_expires: false }}
            fields={[
              {
                name: "name",
                label: t("Name"),
                type: "text",
                required: true,
                autoComplete: "off",
                help: t("A descriptive name for this token"),
              },
              {
                name: "description",
                label: t("Description"),
                type: "textarea",
                placeholder: t("Optional description"),
              },
              {
                name: "user_id",
                label: t("User"),
                type: "choice",
                required: true,
                options: users.data.items.map((u) => ({ value: String(u.id), label: u.username })),
              },
              {
                name: "scopes",
                label: t("Scopes"),
                type: "multi",
                required: true,
                options: scopes.data.scopes.map((s) => ({ value: s.value, label: t(s.label) })),
                help: t("Choose what programs with this token may read or change."),
              },
              {
                name: "expires_days",
                label: t("Expires In (days)"),
                type: "number",
                help: defaultHelp,
              },
              {
                name: "never_expires",
                label: t("Never expires"),
                type: "switch",
                help: t("The key does not end."),
              },
            ]}
            submitLabel={t("Create Token")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/admin/api-tokens")}
            onSubmit={create}
          />
        )}
      </Card>
    </Stack>
  );
}
