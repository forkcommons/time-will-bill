// The custom report builder: data source, components, filters, preview, save and share.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  Dialog,
  ErrorBox,
  Form,
  Grid,
  HelpBox,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import {
  asRow,
  asRows,
  asSummary,
  builderApi,
  ReportSummary,
  ReportTable,
  ShareDialog,
  type ReportConfig,
} from "./parts.tsx";
import type { BuilderView, ComponentChoice, ReportData } from "./types/index.ts";

interface OptionsReply {
  data_sources: { id: string; name: string; icon: string }[];
  components: ComponentChoice[];
  custom_field_keys: string[];
  scopes: string[];
  expiries: string[];
}

interface TimerPageLite {
  projects: { id: number; name: string; client_name: string | null }[];
}

function todayIso(offsetDays = 0): string {
  return new Date(Date.now() + offsetDays * 86400000).toISOString().slice(0, 10);
}

export default function Builder() {
  const params = useParams();
  const [search] = useSearchParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editId = Number(params.id) || Number(search.get("view_id")) || null;
  const options = useQuery({
    queryKey: ["ownreports", "options"],
    queryFn: () => api.get<OptionsReply>(`${builderApi}/options`),
  });
  const projects = useQuery({
    queryKey: ["ownreports", "projects"],
    queryFn: () => api.get<TimerPageLite>("/api/v1/timer/page"),
  });
  const existing = useQuery({
    queryKey: ["ownreports", "view", editId],
    queryFn: () => api.get<BuilderView>(`${builderApi}/${editId}`),
    enabled: Boolean(editId),
  });
  const [initialized, setInitialized] = useState(false);
  const [savedId, setSavedId] = useState<number | null>(editId);
  const [savedName, setSavedName] = useState("");
  const [name, setName] = useState("");
  const [scope, setScope] = useState("private");
  const [dataSource, setDataSource] = useState("");
  const [components, setComponents] = useState<string[]>([]);
  const [columns, setColumns] = useState<string[]>([]);
  const [grouping, setGrouping] = useState<Record<string, unknown>>({});
  const [startDate, setStartDate] = useState("");
  const [endDate, setEndDate] = useState("");
  const [projectId, setProjectId] = useState("");
  const [unpaidOnly, setUnpaidOnly] = useState(false);
  const [customFieldName, setCustomFieldName] = useState("");
  const [customFieldValue, setCustomFieldValue] = useState("");
  const [iterative, setIterative] = useState(false);
  const [iterativeField, setIterativeField] = useState("");
  const [previewOpen, setPreviewOpen] = useState(false);
  const [preview, setPreview] = useState<ReportData | null>(null);
  const [saveOpen, setSaveOpen] = useState(false);
  const [shareOpen, setShareOpen] = useState(false);

  useEffect(() => {
    if (!existing.data || initialized) return;
    const view = existing.data.saved_view;
    const config = existing.data.config as unknown as ReportConfig;
    const filters = asRow(config.filters ?? {});
    const custom = asRow(filters.custom_field_filter);
    const customEntries = Object.entries(custom);
    setName(view.name);
    setSavedName(view.name);
    setScope(view.scope || "private");
    setDataSource(typeof config.data_source === "string" ? config.data_source : "");
    setComponents(Array.isArray(config.components) ? config.components : []);
    setColumns(Array.isArray(config.columns) ? config.columns : []);
    setGrouping(typeof config.grouping === "object" && config.grouping !== null ? (config.grouping as Record<string, unknown>) : {});
    setStartDate(typeof filters.start_date === "string" ? filters.start_date : "");
    setEndDate(typeof filters.end_date === "string" ? filters.end_date : "");
    setProjectId(filters.project_id !== null && filters.project_id !== undefined ? String(filters.project_id) : "");
    setUnpaidOnly(Boolean(filters.unpaid_only));
    setCustomFieldName(customEntries[0]?.[0] ?? "");
    setCustomFieldValue(customEntries[0]?.[1] !== undefined ? String(customEntries[0][1]) : "");
    setIterative(view.iterative_report_generation);
    setIterativeField(view.iterative_custom_field_name ?? "");
    setSavedId(view.id);
    setInitialized(true);
  }, [existing.data, initialized]);

  const sources = options.data?.data_sources ?? [];
  const componentChoices = options.data?.components ?? [];
  const fieldKeys = options.data?.custom_field_keys ?? [];
  const projectOptions = projects.data?.projects ?? [];
  const sourceName = sources.find((s) => s.id === dataSource)?.name ?? "";
  const componentName = (id: string) => componentChoices.find((c) => c.id === id)?.name ?? id;

  const config = (withColumns: boolean): ReportConfig => ({
    data_source: dataSource || null,
    components,
    filters: {
      start_date: startDate || null,
      end_date: endDate || null,
      project_id: projectId || null,
      unpaid_only: unpaidOnly,
      ...(customFieldName && customFieldValue ? { custom_field_filter: { [customFieldName]: customFieldValue } } : {}),
    },
    ...(withColumns ? { columns, grouping } : {}),
  });

  const previewReport = async () => {
    if (!dataSource) {
      toast(t("Please select a data source first"), { tone: "bad" });
      return;
    }
    try {
      const reply = await api.post<{ success: boolean; data: ReportData }>(`${builderApi}/preview`, { config: config(false) });
      setPreview(reply.data);
      setPreviewOpen(true);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const applyUnpaidPreset = () => {
    setDataSource("time_entries");
    setUnpaidOnly(true);
    setStartDate(todayIso(-30));
    setEndDate(todayIso(0));
  };

  const saveFields = [
    { name: "name", label: t("Report Name"), type: "text" as const, required: true, placeholder: t("My Custom Report") },
    {
      name: "scope",
      label: t("Scope"),
      type: "choice" as const,
      options: [
        { value: "private", label: t("Private") },
        { value: "team", label: t("Team") },
        { value: "public", label: t("Public") },
      ],
    },
    {
      name: "iterative_report_generation",
      label: t("Iterative Report Generation"),
      type: "switch" as const,
      help: t("Generate one report per custom field value (e.g., one report per salesman)"),
    },
    {
      name: "iterative_custom_field_name",
      label: t("Custom Field Name"),
      type: "choice" as const,
      options: [{ value: "", label: t("Select Field") }, ...fieldKeys.map((key) => ({ value: key, label: key }))],
      help: t("Select the custom field to iterate over (e.g., \"salesman\")"),
      showIf: (values: Values) => Boolean(values.iterative_report_generation),
    },
  ];

  const save = async (values: Values) => {
    if (!dataSource) {
      toast(t("Please select a data source first"), { tone: "bad" });
      return;
    }
    const body = {
      name: String(values.name ?? "").trim(),
      scope: String(values.scope ?? "private"),
      config: config(true),
      view_id: savedId ?? null,
      iterative_report_generation: Boolean(values.iterative_report_generation),
      iterative_custom_field_name: values.iterative_custom_field_name ? String(values.iterative_custom_field_name) : null,
    };
    const reply = await api.post<{ action: string; view_id: number; saved_view: { name: string } }>(`${builderApi}/save`, body);
    await client.invalidateQueries({ queryKey: ["ownreports"] });
    toast(reply.action === "created" ? t("Report created successfully!") : t("Report updated successfully!"));
    setSavedId(reply.view_id);
    setSavedName(reply.saved_view.name);
    setSaveOpen(false);
    if (!editId) {
      await navigate("/reports/builder/saved");
    }
  };

  if (editId && existing.isPending) return <Loading />;
  if (editId && existing.error) return <ErrorBox error={existing.error} retry={() => void existing.refetch()} />;
  const editing = Boolean(existing.data);
  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Report") : t("Custom Report Builder")}
        sub={editing ? <Data>{existing.data?.saved_view.name ?? ""}</Data> : t("Create custom reports")}
        back={{ to: "/reports", label: t("Reports") }}
        actions={
          <Row>
            <HelpBox
              title={t("Reports Help")}
              points={[
                t("Pick a date range to narrow the report."),
                t("Download a report as a PDF or CSV file to share it."),
                t("Use the filters to show only the rows you need."),
                t("Charts show your time at a glance."),
              ]}
            />
            <LinkButton to="/reports/builder/saved">{t("Saved Views")}</LinkButton>
          </Row>
        }
      />
      <ErrorBox error={options.error} retry={() => void options.refetch()} />
      <Grid min={20}>
        <Stack gap="small">
          <Card title={t("Quick start")}>
            <Stack gap="small">
              <Button onClick={applyUnpaidPreset}>{t("Unpaid time entries")}</Button>
              <p className="muted">{t("Time entries, unpaid only, last 30 days")}</p>
            </Stack>
          </Card>
          <Card title={t("Data Sources")}>
            <Stack gap="small">
              {sources.map((source) => (
                <Button
                  key={source.id}
                  variant={dataSource === source.id ? "primary" : "plain"}
                  aria-pressed={dataSource === source.id}
                  onClick={() => setDataSource(source.id)}
                >
                  <Data>{source.name}</Data>
                </Button>
              ))}
            </Stack>
          </Card>
          <Card title={t("Components")}>
            <Stack gap="small">
              {componentChoices.map((choice) => {
                const on = components.includes(choice.id);
                return (
                  <Button
                    key={choice.id}
                    variant={on ? "primary" : "plain"}
                    aria-pressed={on}
                    onClick={() =>
                      setComponents((old) => (old.includes(choice.id) ? old.filter((id) => id !== choice.id) : [...old, choice.id]))
                    }
                  >
                    <Data>{choice.name}</Data>
                  </Button>
                );
              })}
            </Stack>
          </Card>
        </Stack>
        <Stack gap="small">
          <Card
            title={t("Report Canvas")}
            actions={
              <Row>
                <Button onClick={() => void previewReport()}>{t("Preview")}</Button>
                {savedId && <Button onClick={() => setShareOpen(true)}>{t("Share")}</Button>}
                <Button variant="primary" onClick={() => setSaveOpen(true)}>{t("Save")}</Button>
              </Row>
            }
          >
            <Stack gap="small">
              {!dataSource && components.length === 0 && (
                <p className="muted">{t("Choose a data source and components to build your report")}</p>
              )}
              {dataSource && (
                <Card title={t("Data source")} actions={<Button small onClick={() => setDataSource("")}>{t("Remove")}</Button>}>
                  <Badge tone="info"><Data>{sourceName}</Data></Badge>
                </Card>
              )}
              {components.length > 0 && (
                <Stack gap="small">
                  {components.map((id) => (
                    <Badge key={id} tone="good">
                      <Data>{componentName(id)}</Data>{" "}
                      <button
                        type="button"
                        className="link-btn"
                        aria-label={t("Remove {name}", { name: componentName(id) })}
                        onClick={() => setComponents((old) => old.filter((c) => c !== id))}
                      >
                        ×
                      </button>
                    </Badge>
                  ))}
                </Stack>
              )}
            </Stack>
          </Card>
          <Card title={t("Filters")}>
            <Stack gap="small">
              <Grid min={12}>
                <label className="field">
                  <span>{t("Start Date")}</span>
                  <input type="date" value={startDate} onChange={(e) => setStartDate(e.target.value)} />
                </label>
                <label className="field">
                  <span>{t("End Date")}</span>
                  <input type="date" value={endDate} onChange={(e) => setEndDate(e.target.value)} />
                </label>
                <label className="field">
                  <span>{t("Project")}</span>
                  <select value={projectId} onChange={(e) => setProjectId(e.target.value)}>
                    <option value="">{t("All Projects")}</option>
                    {projectOptions.map((project) => (
                      <option key={project.id} value={String(project.id)}>
                        {project.client_name ? `${project.name} (${project.client_name})` : project.name}
                      </option>
                    ))}
                  </select>
                </label>
              </Grid>
              {dataSource === "time_entries" && (
                <Stack gap="small">
                  <h4>{t("Advanced Filters")}</h4>
                  <label className="check">
                    <input type="checkbox" checked={unpaidOnly} onChange={(e) => setUnpaidOnly(e.target.checked)} />
                    <span>{t("Unpaid Hours Only")}</span>
                  </label>
                  <p className="muted">{t("Unpaid = billable, not yet on any invoice.")}</p>
                  {fieldKeys.length > 0 && (
                    <Grid min={12}>
                      <label className="field">
                        <span>{t("Custom Field")}</span>
                        <select value={customFieldName} onChange={(e) => setCustomFieldName(e.target.value)}>
                          <option value="">{t("No Filter")}</option>
                          {fieldKeys.map((key) => (
                            <option key={key} value={key}>{key}</option>
                          ))}
                        </select>
                      </label>
                      {customFieldName && (
                        <label className="field">
                          <span>{t("Field Value")}</span>
                          <input type="text" value={customFieldValue} placeholder={t("e.g., MM, PB")} onChange={(e) => setCustomFieldValue(e.target.value)} />
                          <small className="muted">{t("Enter the value to filter by (e.g., salesman initial)")}</small>
                        </label>
                      )}
                    </Grid>
                  )}
                </Stack>
              )}
            </Stack>
          </Card>
        </Stack>
      </Grid>

      <Dialog open={previewOpen} title={t("Report Preview")} onClose={() => setPreviewOpen(false)} wide>
        {preview ? (
          <Stack gap="large">
            <ReportSummary summary={asSummary(preview)} />
            <ReportTable rows={asRows(preview)} />
          </Stack>
        ) : (
          <Loading />
        )}
      </Dialog>

      <Dialog open={saveOpen} title={t("Save Report")} onClose={() => setSaveOpen(false)} wide>
        <Form
          fields={saveFields}
          values={{
            name: name || (editing ? existing.data?.saved_view.name ?? "" : ""),
            scope: editing ? existing.data?.saved_view.scope ?? scope : scope,
            iterative_report_generation: editing ? existing.data?.saved_view.iterative_report_generation ?? iterative : iterative,
            iterative_custom_field_name: editing
              ? existing.data?.saved_view.iterative_custom_field_name ?? iterativeField
              : iterativeField,
          }}
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => setSaveOpen(false)}
          onChange={(next) => {
            setName(String(next.name ?? ""));
            setScope(String(next.scope ?? "private"));
            setIterative(Boolean(next.iterative_report_generation));
            setIterativeField(String(next.iterative_custom_field_name ?? ""));
          }}
          onSubmit={save}
        />
      </Dialog>

      {savedId && <ShareDialog open={shareOpen} onClose={() => setShareOpen(false)} viewId={savedId} viewName={savedName || name} />}
    </Stack>
  );
}
