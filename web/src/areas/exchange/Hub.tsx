import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  Dialog,
  ErrorBox,
  Facts,
  FileDrop,
  Form,
  Grid,
  LinkButton,
  Num,
  PageHead,
  Stack,
  StatTile,
  t,
  toFormData,
  useMe,
  useToast,
  type Page,
  type Values,
} from "../../kit";
import { StatusBadge } from "./parts.tsx";
import type {
  ExportCreated,
  ExportRecord,
  ImportRecord,
  ImportSummary,
  InspectReply,
  LoadReply,
  PreviewReply,
  PreviewRow,
} from "./types/index.ts";

const exportsApi = "/api/v1/exports";
const importsApi = "/api/v1/imports";

function mappingStrings(reply: InspectReply | null): Values {
  if (!reply) return {};
  const out: Values = {};
  for (const [key, value] of Object.entries(reply.mapping)) out[key.replace(/_column$/, "")] = value === null ? "" : String(value);
  return out;
}

function mappingPayload(reply: InspectReply, values: Values): Record<string, number | null> {
  const out: Record<string, number | null> = {};
  for (const field of reply.fields) {
    const raw = values[field.key];
    out[field.key] = raw === "" || raw === null || raw === undefined ? null : Number(raw);
  }
  return out;
}

export default function ExchangeHub() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [inspect, setInspect] = useState<InspectReply | null>(null);
  const [importType, setImportType] = useState<string>("hours");
  const [preview, setPreview] = useState<PreviewReply | null>(null);
  const [loadResult, setLoadResult] = useState<{ summary: ImportSummary; import_id: number } | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [togglOpen, setTogglOpen] = useState(false);
  const [erasing, setErasing] = useState(false);
  const [undoing, setUndoing] = useState<number | null>(null);
  const [lastExport, setLastExport] = useState<{ download_url: string; filename: string } | null>(null);

  const refreshHistory = async () => {
    await client.invalidateQueries({ queryKey: ["exports"] });
    await client.invalidateQueries({ queryKey: ["imports"] });
  };

  const chooseFile = async (files: File[]) => {
    const file = files[0];
    if (!file) return;
    setError(null);
    setPreview(null);
    setLoadResult(null);
    setBusy(t("Reading the file..."));
    try {
      const form = toFormData({ file, import_type: importType });
      const reply = await api.post<InspectReply>(`${importsApi}/wizard/inspect`, form);
      setInspect(reply);
      setImportType(reply.import_type ?? (importType || "hours"));
    } catch (e) {
      setError(e);
      setInspect(null);
    } finally {
      setBusy(null);
    }
  };

  const selectedFields = inspect?.types.find((item) => item.key === importType)?.fields ?? [];
  const mappingFieldList = selectedFields.map((field) => ({
    name: field.key,
    label: `${field.label}${field.required ? " *" : ""}`,
    type: "choice" as const,
    required: field.required,
    placeholder: t("Not imported"),
    options: (inspect?.columns ?? []).map((column, index) => ({
      value: String(index),
      label: column.trim() || t("Column {number}", { number: index + 1 }),
    })),
  }));

  const runPreview = async (values: Values) => {
    if (!inspect) return;
    setError(null);
    setLoadResult(null);
    setBusy(t("Checking the rows..."));
    try {
      const reply = await api.post<PreviewReply>(`${importsApi}/wizard/preview`, {
        upload_id: inspect.upload_id,
        import_type: importType,
        mapping: mappingPayload(inspect, values),
        skip_duplicates: values.skip_duplicates !== false,
        duplicate_fields: typeof values.duplicate_fields === "string" ? values.duplicate_fields : "",
      });
      setPreview(reply);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(null);
    }
  };

  const runLoad = async (values: Values) => {
    if (!inspect) return;
    setError(null);
    setBusy(t("Loading the rows..."));
    try {
      const reply = await api.post<LoadReply>(`${importsApi}/wizard/load`, {
        upload_id: inspect.upload_id,
        import_type: importType,
        mapping: mappingPayload(inspect, values),
        skip_duplicates: values.skip_duplicates !== false,
        duplicate_fields: typeof values.duplicate_fields === "string" ? values.duplicate_fields : "",
      });
      setLoadResult({ summary: reply.summary, import_id: reply.import_id });
      toast(t("Import finished: {successful} loaded, {failed} failed", {
        successful: reply.summary.successful,
        failed: reply.summary.failed,
      }));
      await refreshHistory();
    } catch (e) {
      setError(e);
    } finally {
      setBusy(null);
    }
  };

  const undoImport = async (id: number) => {
    try {
      await api.post<ImportRecord>(`${importsApi}/${id}/undo`, {});
      await refreshHistory();
      toast(t("The import was taken back"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const createGdpr = async (format: "json" | "zip") => {
    setError(null);
    try {
      const reply = await api.post<ExportCreated>(`${exportsApi}/gdpr`, { format });
      setLastExport({ download_url: reply.download_url, filename: reply.filename });
      await refreshHistory();
      toast(t("The export is ready"));
    } catch (e) {
      setError(e);
    }
  };

  const submitFiltered = async (values: Values) => {
    setError(null);
    const filters: Record<string, unknown> = {
      include_time_entries: values.include_time_entries !== false,
      include_projects: values.include_projects === true,
      include_expenses: values.include_expenses === true,
      billable_only: values.billable_only === true,
    };
    if (typeof values.start_date === "string" && values.start_date) filters.start_date = values.start_date;
    if (typeof values.end_date === "string" && values.end_date) filters.end_date = values.end_date;
    if (typeof values.project_id === "string" && values.project_id.trim()) filters.project_id = Number(values.project_id);
    try {
      const reply = await api.post<ExportCreated>(`${exportsApi}/filtered`, {
        format: values.format ?? "json",
        filters,
      });
      setLastExport({ download_url: reply.download_url, filename: reply.filename });
      await refreshHistory();
      toast(t("The export is ready"));
    } catch (e) {
      setError(e);
    }
  };

  const submitToggl = async (values: Values) => {
    try {
      const reply = await api.post<LoadReply>(`${importsApi}/toggl`, {
        api_token: values.api_token,
        workspace_id: values.workspace_id,
        start_date: values.start_date,
        end_date: values.end_date,
      });
      setTogglOpen(false);
      toast(t("Import finished: {successful} loaded, {failed} failed", {
        successful: reply.summary.successful,
        failed: reply.summary.failed,
      }));
      await refreshHistory();
    } catch (e) {
      throw e;
    }
  };

  const createBackup = async () => {
    setError(null);
    try {
      const reply = await api.post<{ download_url: string; filename: string }>("/api/v1/backups/json");
      // The backup holds every price and cost: only a person who sees both may fetch it.
      if (sees.prices && sees.costs) setLastExport({ download_url: reply.download_url, filename: reply.filename });
      toast(t("The backup is ready"));
    } catch (e) {
      setError(e);
    }
  };

  const eraseAccount = async () => {
    await api.post("/api/v1/users/me/erase", { confirm: true, reason: "self_service_import_export" });
    location.assign("/sign-in");
  };

  const canImportClients = me.user.is_admin || me.permissions.includes("create_clients");
  const canImportPeople = me.user.is_admin || me.permissions.includes("create_users");
  const canImport = me.user.is_admin || me.permissions.some((p) => ["create_clients", "create_projects", "create_tasks", "create_time_entries", "create_users"].includes(p));

  return (
    <Stack gap="large">
      <PageHead
        title={t("Import/Export Data")}
        sub={t("Import data from other time trackers or export your data for GDPR compliance and backups")}
      />
      <ErrorBox error={error} />
      {busy && <p role="status">{busy}</p>}
      <Grid min={22}>
        <Stack>
          {canImport && (
            <Card title={t("Import Data")}>
              <Stack>
                <p>{t("Choose a CSV or Excel file, match the columns, check the preview, then load it. You can take the whole load back.")}</p>
                <Form
                  key={`type-${importType}`}
                  fields={[
                    {
                      name: "import_type",
                      label: t("What do you import?"),
                      type: "choice",
                      required: true,
                      options: [
                        ...(canImportClients ? [{ value: "clients", label: t("Clients") }, { value: "projects", label: t("Projects") }] : me.user.is_admin || me.permissions.includes("create_projects") ? [{ value: "projects", label: t("Projects") }] : []),
                        ...(me.user.is_admin || me.permissions.includes("create_tasks") ? [{ value: "tasks", label: t("Tasks") }] : []),
                        ...(canImportPeople ? [{ value: "people", label: t("People") }] : []),
                        { value: "hours", label: t("Time entries") },
                        { value: "expenses", label: t("Expenses") },
                      ],
                    },
                  ]}
                  values={{ import_type: importType }}
                  submitLabel={t("Apply type")}
                  noGuard
                  onSubmit={(values) => {
                    setImportType(String(values.import_type ?? "hours"));
                    setInspect(null);
                    setPreview(null);
                    setLoadResult(null);
                  }}
                />
                <FileDrop onFiles={(files) => void chooseFile(files)} accept=".csv,.xlsx,.xlsm" multiple={false} label={t("Choose a CSV or Excel file")} />
                <p className="muted">{t("Templates:")}</p>
                <div className="row">
                  <a className="btn quiet small" href={`${importsApi}/templates/time-entries`} download>{t("Time entries template (CSV)")}</a>
                  <a className="btn quiet small" href={`${importsApi}/templates/clients`} download>{t("Clients template (CSV)")}</a>
                </div>
              </Stack>
            </Card>
          )}
          <Card title={t("Import from Toggl Track")}>
            <Stack>
              <p>{t("Import time entries from Toggl Track")}</p>
              <div>
                <Button onClick={() => setTogglOpen(true)}>{t("Import from Toggl")}</Button>
              </div>
            </Stack>
          </Card>

        </Stack>
        <Stack>
          <Card title={t("Export Data")}>
            <Stack>
              {lastExport && (
                <p>
                  <a className="btn primary small" href={lastExport.download_url} download>{t("Download {file}", { file: lastExport.filename })}</a>
                </p>
              )}
              <h3>{t("Full Data Export (GDPR)")}</h3>
              <p>{t("Export all your personal data")}</p>
              <div className="row">
                <Button variant="primary" onClick={() => void createGdpr("json")}>{t("Export as JSON")}</Button>
                <Button variant="primary" onClick={() => void createGdpr("zip")}>{t("Export as ZIP")}</Button>
              </div>
              <hr />
              <h3>{t("Detailed Time Export")}</h3>
              <p>{t("Choose filters and download time entries as CSV or Excel, with e-mail and price columns.")}</p>
              <div>
                <LinkButton to="/exchange/export" variant="primary">{t("Export Time Entries")}</LinkButton>
              </div>
              <hr />
              <h3>{t("Filtered Export")}</h3>
              <Form
                fields={[
                  { name: "format", label: t("Format"), type: "choice", required: true, options: [{ value: "json", label: t("JSON") }, { value: "csv", label: t("CSV") }] },
                  { name: "include_time_entries", label: t("Include time entries"), type: "switch" },
                  { name: "include_projects", label: t("Include projects"), type: "switch" },
                  { name: "include_expenses", label: t("Include expenses"), type: "switch" },
                  { name: "start_date", label: t("Start Date"), type: "date" },
                  { name: "end_date", label: t("End Date"), type: "date" },
                  { name: "project_id", label: t("Project number"), type: "number" },
                  { name: "billable_only", label: t("Billable only"), type: "switch" },
                ]}
                values={{ format: "json", include_time_entries: true, include_projects: false, include_expenses: false, start_date: "", end_date: "", project_id: "", billable_only: false }}
                submitLabel={t("Export with Filters")}
                noGuard
                onSubmit={submitFiltered}
              />
              <hr />
              <h3>{t("Export Clients")}</h3>
              <p>{t("Export all clients with custom fields and contacts to CSV")}</p>
              <div>
                <a className="btn primary" href="/api/v1/clients/export.csv" download>{t("Export Clients to CSV")}</a>
              </div>
              {me.user.is_admin && (
                <>
                  <hr />
                  <h3>{t("Create Backup")}</h3>
                  <p>{t("Create a full database backup")}</p>
                  <div>
                    <Button variant="primary" onClick={() => void createBackup()}>{t("Create Backup")}</Button>
                  </div>
                </>
              )}
            </Stack>
          </Card>

          <Card title={t("Erase Account (GDPR)")}>
            <Stack>
              <p>{t("Anonymize your personal data. Historical time entries are retained under an anonymized identity. You will be signed out. This cannot be undone.")}</p>
              <div>
                <Button variant="danger" onClick={() => setErasing(true)}>{t("Erase my account")}</Button>
              </div>
            </Stack>
          </Card>
        </Stack>
      </Grid>
          {inspect && (
            <Card title={t("Match the columns")} actions={<Badge tone="info"><Data>{inspect.file_name}</Data></Badge>}>
              <Stack>
                <p>{t("The file has {rows} rows. Check the guessed columns and change any that are wrong.", { rows: inspect.row_count })}</p>
                {importType === "clients" && (
                  <p className="muted">{t("Columns named custom_field_... and contact_N_... are taken over as they are.")}</p>
                )}
                <Form
                  key={`${inspect.upload_id}-${importType}`}
                  fields={[
                    ...mappingFieldList,
                    ...(importType === "clients"
                      ? [
                          { name: "skip_duplicates", label: t("Skip duplicate clients"), type: "switch" as const },
                          {
                            name: "duplicate_fields",
                            label: t("Duplicate detection fields (comma-separated)"),
                            type: "text" as const,
                            help: t("Leave blank to use the name and all custom_field columns"),
                            showIf: (values: Values) => values.skip_duplicates !== false,
                          },
                        ]
                      : []),
                  ]}
                  values={{ ...mappingStrings(inspect), skip_duplicates: true, duplicate_fields: "" }}
                  submitLabel={t("Preview")}
                  cancelLabel={t("Load without preview")}
                  onCancel={() => {
                    const values = { ...mappingStrings(inspect), skip_duplicates: true, duplicate_fields: "" };
                    void runLoad(values);
                  }}
                  onSubmit={(values) => runPreview(values)}
                />
              </Stack>
            </Card>
          )}

          {preview && inspect && (
            <Card title={t("Preview")}>
              <Stack>
                <Grid min={8}>
                  <StatTile label={t("Rows")} value={<Num value={preview.total} />} />
                  <StatTile tone="good" label={t("Ready")} value={<Num value={preview.valid} />} />
                  <StatTile tone="bad" label={t("With faults")} value={<Num value={preview.invalid} />} />
                  <StatTile tone="warn" label={t("Skipped")} value={<Num value={preview.skipped} />} />
                </Grid>
                <DataTable<PreviewRow>
                  id="exchange-preview"
                  load={() => Promise.resolve({ items: preview.rows, total: preview.rows.length, page: 1, per_page: preview.rows.length || 1 })}
                  search={false}
                  rowKey={(row) => row.row_number}
                  columns={[
                    { id: "row", label: t("Row"), end: true, render: (row) => <Num value={row.row_number} /> },
                    {
                      id: "state",
                      label: t("State"),
                      render: (row) =>
                        row.skipped ? (
                          <Badge tone="warn">{t("Skipped")}</Badge>
                        ) : row.ok ? (
                          <Badge tone="good">{t("Ready")}</Badge>
                        ) : (
                          <Badge tone="bad">{t("Fault")}</Badge>
                        ),
                    },
                    { id: "errors", label: t("Faults"), render: (row) => <Data>{row.errors.join("; ")}</Data> },
                    { id: "data", label: t("Values"), render: (row) => <Data>{row.data && typeof row.data === "object" ? JSON.stringify(row.data) : ""}</Data> },
                  ]}
                  empty={{ title: t("No rows"), text: t("The file has no data rows.") }}
                />
                {preview.truncated && <p className="muted">{t("Only the first 500 rows are shown.")}</p>}
                <div className="row">
                  <Button
                    variant="primary"
                    disabled={busy !== null}
                    onClick={() => {
                      const values = { ...mappingStrings(inspect), skip_duplicates: true, duplicate_fields: "" };
                      void runLoad(values);
                    }}
                  >
                    {t("Load {count} rows", { count: preview.valid })}
                  </Button>
                </div>
              </Stack>
            </Card>
          )}

          {loadResult && (
            <Card title={t("Import result")}>
              <Stack>
                <Facts
                  items={[
                    [t("Loaded"), <Num key="ok" value={loadResult.summary.successful} />],
                    [t("Failed"), <Num key="bad" value={loadResult.summary.failed} />],
                    [t("Skipped"), <Num key="skip" value={loadResult.summary.skipped} />],
                  ]}
                />
                {loadResult.summary.errors.length > 0 && (
                  <ul>
                    {loadResult.summary.errors.map((message, index) => (
                      <li key={index}><Data>{message}</Data></li>
                    ))}
                  </ul>
                )}
                <div className="row">
                  <Button variant="danger" onClick={() => setUndoing(loadResult.import_id)}>{t("Undo the whole load")}</Button>
                </div>
              </Stack>
            </Card>
          )}

          <Card title={t("Import History")}>
            <DataTable<ImportRecord>
              id="imports"
              load={(params) => api.get<Page<ImportRecord>>(`${importsApi}/history`, params)}
              rowKey={(row) => row.id}
              columns={[
                { id: "type", label: t("Type"), render: (row) => <Data>{row.import_type}</Data> },
                { id: "file", label: t("File"), render: (row) => <Data>{row.source_file ?? ""}</Data> },
                { id: "status", label: t("Status"), render: (row) => <StatusBadge status={row.status} /> },
                {
                  id: "records",
                  label: t("Records"),
                  end: true,
                  render: (row) => (
                    <span className="row">
                      <Num value={row.successful_records} /> / <Num value={row.total_records} />
                    </span>
                  ),
                },
                { id: "started", label: t("Started"), render: (row) => <DateText value={row.started_at} /> },
                {
                  id: "actions",
                  label: t("Actions"),
                  render: (row) =>
                    row.undone_at ? (
                      <Badge tone="warn">{t("Undone")}</Badge>
                    ) : row.can_undo ? (
                      <Button small variant="danger" onClick={() => setUndoing(row.id)}>{t("Undo")}</Button>
                    ) : null,
                },
              ]}
              empty={{ title: t("No imports yet"), text: t("Choose a file above or use the CSV import.") }}
            />
          </Card>
          <Card title={t("Export History")}>
            <DataTable<ExportRecord>
              id="exports"
              load={(params) => api.get<Page<ExportRecord>>(`${exportsApi}/history`, params)}
              rowKey={(row) => row.id}
              columns={[
                { id: "type", label: t("Type"), render: (row) => <Data>{row.export_type}</Data> },
                { id: "format", label: t("Format"), render: (row) => <Data>{row.export_format}</Data> },
                { id: "status", label: t("Status"), render: (row) => <StatusBadge status={row.status} /> },
                { id: "records", label: t("Records"), end: true, render: (row) => <Num value={row.record_count} /> },
                { id: "created", label: t("Created"), render: (row) => <DateText value={row.created_at} /> },
                {
                  id: "expires",
                  label: t("Expires"),
                  render: (row) => (row.is_expired ? <Badge tone="bad">{t("Expired")}</Badge> : <DateText value={row.expires_at} />),
                },
                {
                  id: "actions",
                  label: t("Actions"),
                  render: (row) =>
                    row.download_url && (row.user_id === me.user.id || (sees.prices && sees.costs)) ? (
                      <a className="btn quiet small" href={row.download_url} download>{t("Download")}</a>
                    ) : row.error_message ? (
                      <Data>{row.error_message}</Data>
                    ) : null,
                },
              ]}
              empty={{ title: t("No exports yet"), text: t("Use one of the export buttons above to make a file.") }}
            />
          </Card>

      <Dialog title={t("Import from Toggl Track")} open={togglOpen} onClose={() => setTogglOpen(false)}>
        <Form
          fields={[
            { name: "api_token", label: t("API Token"), type: "text", required: true },
            { name: "workspace_id", label: t("Workspace ID"), type: "text", required: true },
            { name: "start_date", label: t("Start Date"), type: "date", required: true },
            { name: "end_date", label: t("End Date"), type: "date", required: true },
          ]}
          submitLabel={t("Import")}
          cancelLabel={t("Cancel")}
          onCancel={() => setTogglOpen(false)}
          noGuard
          onSubmit={submitToggl}
        />
      </Dialog>

      <ConfirmDelete
        open={undoing !== null}
        title={t("Undo the import")}
        label={t("Undo the import")}
        lost={t("Every client, project, task, time entry, expense and contact that this import created is deleted. Clients that the import changed get their old values back. This cannot be undone.")}
        onClose={() => setUndoing(null)}
        onDelete={() => undoing !== null ? undoImport(undoing) : undefined}
      />
      <ConfirmDelete
        open={erasing}
        title={t("Erase Account (GDPR)")}
        label={t("Erase my account")}
        lost={t("Your name, e-mail and personal details are anonymized and you are signed out. This cannot be undone.")}
        onClose={() => setErasing(false)}
        onDelete={eraseAccount}
      />
    </Stack>
  );
}

