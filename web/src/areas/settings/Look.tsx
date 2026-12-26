import type { CSSProperties } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { lookFields } from "./pages.ts";
import type { LookReply } from "./types/index.ts";

export default function Look() {
  const client = useQueryClient();
  const toast = useToast();
  const q = useQuery({ queryKey: ["settings", "look"], queryFn: () => api.get<LookReply>("/api/v1/settings/look") });
  if (q.isPending) return <Loading />;
  if (q.error || !q.data) return <ErrorBox error={q.error} retry={() => void q.refetch()} />;
  const data = q.data;
  const preview = Object.fromEntries(data.theme_vars.map((v) => [v.name, v.value])) as CSSProperties;
  const values: Values = {
    theme_preference: data.theme_preference,
    theme_name: data.theme_name,
    theme_accent_color: data.theme_accent_color,
    theme_sidebar_style: data.theme_sidebar_style,
    theme_font_size: data.theme_font_size,
    theme_border_radius: data.theme_border_radius,
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Look")} sub={t("Choose the theme, the accent colour and the size of the letters.")} />
      <Card title={t("Preview")}>
        <div className="grid">
          <div data-theme="light" style={{ ...preview, padding: "1rem", border: "1px solid var(--line)", borderRadius: "var(--radius)", background: "var(--bg)", color: "var(--text)" }}>
            <span aria-hidden="true" style={{ background: "var(--accent)", display: "inline-block", width: "2rem", height: "2rem", borderRadius: "var(--radius)" }} />
            <p style={{ fontSize: "var(--twb-font-size)", marginTop: "0.5rem" }}>{t("This is how the letters look.")}</p>
            <p><a href="#preview-light" onClick={(e) => e.preventDefault()}>{t("A link")}</a></p>
          </div>
          <div data-theme="dark" style={{ ...preview, padding: "1rem", border: "1px solid var(--line)", borderRadius: "var(--radius)", background: "var(--bg)", color: "var(--text)" }}>
            <span aria-hidden="true" style={{ background: "var(--accent)", display: "inline-block", width: "2rem", height: "2rem", borderRadius: "var(--radius)" }} />
            <p style={{ fontSize: "var(--twb-font-size)", marginTop: "0.5rem" }}>{t("This is how the letters look.")}</p>
            <p><a href="#preview-dark" onClick={(e) => e.preventDefault()}>{t("A link")}</a></p>
          </div>
        </div>
      </Card>
      <Card>
        <Form
          fields={lookFields()}
          values={values}
          onSubmit={async (next) => {
            await api.put("/api/v1/settings/look", next);
            await Promise.all([
              client.invalidateQueries({ queryKey: ["settings", "look"] }),
              client.invalidateQueries({ queryKey: ["look"] }),
              client.invalidateQueries({ queryKey: ["me"] }),
            ]);
            toast(t("Saved"));
          }}
        />
      </Card>
    </Stack>
  );
}
