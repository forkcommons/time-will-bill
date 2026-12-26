import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, ErrorBox, Grid, Loading, msg, Num, PageHead, Row, Stack, Tabs, t, useToast } from "../../kit";
import type { ModulesInput, ModulesView } from "./types/index.ts";

const CATEGORY_LABELS: Record<string, string> = {
  core: msg("Core"),
  time_tracking: msg("Time Tracking"),
  project_management: msg("Project Management"),
  crm: msg("CRM"),
  finance: msg("Finance & Expenses"),
  inventory: msg("Inventory"),
  analytics: msg("Analytics"),
  tools: msg("Tools & Data"),
  admin: msg("Admin"),
  advanced: msg("Advanced"),
};

const categoryLabel = (id: string) => (CATEGORY_LABELS[id] ? t(CATEGORY_LABELS[id]) : id);

function ModulesEditor({ view }: { view: ModulesView }) {
  const client = useQueryClient();
  const toast = useToast();
  const [disabled, setDisabled] = useState<string[]>(view.disabled_module_ids);
  const [locked, setLocked] = useState<string>(view.locked_client_id === null ? "" : String(view.locked_client_id));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const modules = view.modules.filter((m) => m.category !== "core");
  const categories = view.categories.filter((c) => modules.some((m) => m.category === c));
  const toggle = (id: string, on: boolean) => setDisabled((old) => (on ? old.filter((x) => x !== id) : [...old, id]));
  const setCategory = (category: string, on: boolean) => {
    const ids = modules.filter((m) => m.category === category).map((m) => m.id);
    setDisabled((old) => (on ? old.filter((x) => !ids.includes(x)) : Array.from(new Set([...old, ...ids]))));
  };
  const refresh = () => Promise.all([client.invalidateQueries({ queryKey: ["modules"] }), client.invalidateQueries({ queryKey: ["me"] })]);
  const save = async () => {
    setError(null);
    setBusy(true);
    try {
      const body: ModulesInput = { disabled_module_ids: disabled };
      if (locked !== "") body.locked_client_id = Number(locked);
      await api.put("/api/v1/admin/modules", body);
      await refresh();
      toast(t("Module visibility updated successfully"));
    } catch (problem) {
      setError(problem);
    } finally {
      setBusy(false);
    }
  };
  const applyPreset = async (preset: string) => {
    setError(null);
    try {
      await api.post("/api/v1/admin/modules/preset", { preset });
      await refresh();
      toast(t("Module preset applied successfully"));
    } catch (problem) {
      setError(problem);
    }
  };
  return (
    <Stack gap="large">
      <ErrorBox error={error} />
      <Card title={t("Quick presets")}>
        <Stack gap="small">
          <p className="muted">{t("Apply a module preset to switch off whole areas that this office does not use. You can change them later.")}</p>
          <Grid min={12}>
            {view.presets.map((p) => (
              <Stack key={p.value} gap="small">
                <div><Button small onClick={() => void applyPreset(p.value)} title={p.description}><Data>{p.label}</Data></Button></div>
                <p className="muted"><Num value={p.enabled_count} /> / <Num value={p.total_count} /></p>
              </Stack>
            ))}
          </Grid>
        </Stack>
      </Card>
      <Card title={t("Module Management")}>
        <Stack>
          <p className="muted">{t("Disabled modules do not appear in the menu for ordinary people. Core modules always stay on.")}</p>
          <Tabs
            label={t("Module categories")}
            tabs={categories.map((category) => ({
              id: category,
              label: categoryLabel(category),
              content: (
                <Stack>
                  <Row>
                    <Button small onClick={() => setCategory(category, true)}>{t("Enable All")}</Button>
                    <Button small onClick={() => setCategory(category, false)}>{t("Disable All")}</Button>
                  </Row>
                  <Stack>
                    {modules.filter((m) => m.category === category).map((m) => {
                      const on = !disabled.includes(m.id);
                      return (
                        <div key={m.id}>
                          <Row>
                            <label className="check">
                              <input type="checkbox" checked={on} onChange={(e) => toggle(m.id, e.target.checked)} />
                              <span><Data>{m.name}</Data></span>
                            </label>
                            <Badge tone={on ? "good" : "bad"}>{on ? t("Enabled") : t("Disabled")}</Badge>
                          </Row>
                          {m.description && <p className="muted"><Data>{m.description}</Data></p>}
                          {m.depends_on.length > 0 && (
                            <p className="muted">
                              {t("Depends on:")} <Data>{m.depends_on.map((id) => view.modules.find((x) => x.id === id)?.name ?? id).join(", ")}</Data>
                            </p>
                          )}
                        </div>
                      );
                    })}
                  </Stack>
                </Stack>
              ),
            }))}
          />
        </Stack>
      </Card>
      <Card title={t("Client Lock (optional)")}>
        <Stack>
          <p className="muted">{t("If set, client selectors choose this client and do not let people change it.")}</p>
          <label className="field">
            <span>{t("Locked Client")}</span>
            <select value={locked} onChange={(e) => setLocked(e.target.value)}>
              <option value="">{t("None (no lock)")}</option>
              {view.clients.map((c) => <option key={c.id} value={String(c.id)}>{c.name}</option>)}
            </select>
          </label>
          <Row>
            <Button variant="primary" disabled={busy} onClick={() => void save()}>{t("Save Changes")}</Button>
          </Row>
        </Stack>
      </Card>
    </Stack>
  );
}

export default function Modules() {
  const q = useQuery({ queryKey: ["modules"], queryFn: () => api.get<ModulesView>("/api/v1/admin/modules") });
  return (
    <Stack gap="large">
      <PageHead title={t("Module Management")} sub={t("Enable or disable modules for the whole office.")} />
      <ErrorBox error={q.error} retry={() => void q.refetch()} />
      {q.isPending && <Loading />}
      {q.data && (
        <ModulesEditor
          key={`${q.data.disabled_module_ids.join(",")}|${q.data.locked_client_id ?? ""}`}
          view={q.data}
        />
      )}
    </Stack>
  );
}
