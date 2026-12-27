import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useToast,
  type Page,
  type Values,
} from "../../kit";
import type { SavedFilter, SavedFilterInput } from "./types/index.ts";

const BASE = "/api/v1/saved-filters";

const TARGET: Record<string, string> = {
  reports: "/reports",
  tasks: "/tasks",
  projects: "/projects",
  time_entries: "/time-entries/new",
};

function payloadValue(value: unknown): string {
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean") return String(value);
  if (value === null || value === undefined) return "";
  return JSON.stringify(value);
}

function applyLink(filter: SavedFilter): string {
  const base = TARGET[filter.scope] ?? "/";
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(filter.payload ?? {})) {
    const text = payloadValue(value);
    if (text) params.set(key, text);
  }
  const query = params.toString();
  return query ? `${base}?${query}` : base;
}

function payloadLines(payload: Record<string, unknown>): string {
  return Object.entries(payload ?? {})
    .map(([key, value]) => `${key} = ${payloadValue(value)}`)
    .join("\n");
}

const SKIP = new Set(["__proto__", "constructor", "prototype"]);

function parsePayload(text: string): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  for (const raw of text.split("\n")) {
    const line = raw.trim();
    if (!line) continue;
    const index = line.indexOf("=");
    const key = index > 0 ? line.slice(0, index).trim() : "";
    if (!key) {
      const message = t("Each line needs a name, =, and a value.");
      throw new ApiError(422, message, "", { values: message });
    }
    if (SKIP.has(key)) continue;
    const value = line.slice(index + 1).trim();
    out[key] = value === "true" ? true : value === "false" ? false : value;
  }
  return out;
}

function scopeLabel(scope: string): string {
  switch (scope) {
    case "global":
      return t("Global");
    case "reports":
      return t("Reports");
    case "tasks":
      return t("Tasks");
    case "projects":
      return t("Projects");
    case "time_entries":
      return t("Time entries");
    default:
      return scope;
  }
}

export default function FiltersPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [formOpen, setFormOpen] = useState(false);
  const [editing, setEditing] = useState<SavedFilter | null>(null);
  const [deleting, setDeleting] = useState<SavedFilter | null>(null);
  const list = useQuery({
    queryKey: ["filters"],
    queryFn: async () => {
      // Newest first, as the old screen listed them; every page of them.
      const first = await api.get<Page<SavedFilter>>(BASE, { per_page: 100, sort: "-created_at" });
      const items = [...first.items];
      const pages = Math.ceil(first.total / 100);
      for (let page = 2; page <= pages; page += 1) {
        const next = await api.get<Page<SavedFilter>>(BASE, { per_page: 100, sort: "-created_at", page });
        items.push(...next.items);
      }
      return { ...first, items };
    },
  });
  useLive("saved_filter.", () => {
    void client.invalidateQueries({ queryKey: ["filters"] });
  });

  const openNew = () => {
    setEditing(null);
    setFormOpen(true);
  };
  const openEdit = (filter: SavedFilter) => {
    setEditing(filter);
    setFormOpen(true);
  };

  const save = async (values: Values) => {
    const input: SavedFilterInput = {
      name: String(values.name ?? ""),
      scope: String(values.scope ?? ""),
      is_shared: Boolean(values.is_shared),
      payload: parsePayload(String(values.values ?? "")),
    };
    if (editing) {
      await api.put(`${BASE}/${editing.id}`, input);
      toast(t("Filter updated successfully"));
    } else {
      await api.post(BASE, input);
      toast(t("Filter saved successfully!"));
    }
    await client.invalidateQueries({ queryKey: ["filters"] });
    setFormOpen(false);
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${BASE}/${deleting.id}`);
    await client.invalidateQueries({ queryKey: ["filters"] });
    toast(t("Filter deleted successfully"));
  };

  const filters = list.data?.items ?? [];
  const grouped = new Map<string, SavedFilter[]>();
  for (const filter of filters) {
    const row = grouped.get(filter.scope) ?? [];
    row.push(filter);
    grouped.set(filter.scope, row);
  }

  return (
    <Stack gap="large">
      <PageHead
        title={t("Saved Filters")}
        sub={t("Quick access to your commonly used filters")}
        actions={<Button variant="primary" onClick={openNew}>{t("New Filter")}</Button>}
      />
      <ErrorBox error={list.error} retry={() => void list.refetch()} />
      {list.isPending && <Loading />}
      {list.data && !filters.length && (
        <Card>
          <EmptyState
            title={t("No saved filters yet")}
            text={t("Save filters from Reports or Tasks pages for quick access.")}
          >
            <LinkButton to="/reports" variant="primary">{t("Go to Reports")}</LinkButton>
          </EmptyState>
        </Card>
      )}
      {[...grouped.entries()].map(([scope, rows]) => (
        <Card key={scope} title={t("{scope} Filters", { scope: scopeLabel(scope) })}>
          <Grid min={18}>
            {rows.map((filter) => {
              const entries = Object.entries(filter.payload ?? {});
              return (
                <Card key={filter.id}>
                  <Stack>
                    <Row between>
                      <div>
                        <Data>
                          <strong>{filter.name}</strong>
                        </Data>
                        <div className="muted">
                          <DateText value={filter.created_at} />
                        </div>
                      </div>
                      <Row>
                        <LinkButton to={applyLink(filter)} small>{t("Apply filter")}</LinkButton>
                        <Button
                          small
                          onClick={() => openEdit(filter)}
                          aria-label={t("Edit {name}", { name: filter.name })}
                        >
                          {t("Edit")}
                        </Button>
                        <Button
                          small
                          variant="danger"
                          onClick={() => setDeleting(filter)}
                          aria-label={t("Delete {name}", { name: filter.name })}
                        >
                          {t("Delete")}
                        </Button>
                      </Row>
                    </Row>
                    <Stack gap="small">
                      {entries.length > 0 ? (
                        entries.map(([key, value]) => (
                          <Row key={key}>
                            <span className="muted">
                              <Data>{key.replace(/_/g, " ")}</Data>:
                            </span>
                            <Data>{payloadValue(value)}</Data>
                          </Row>
                        ))
                      ) : (
                        <span className="muted">{t("No parameters")}</span>
                      )}
                    </Stack>
                    {filter.is_shared && (
                      <div>
                        <Badge tone="good">{t("Shared")}</Badge>
                      </div>
                    )}
                  </Stack>
                </Card>
              );
            })}
          </Grid>
        </Card>
      ))}
      <Dialog
        open={formOpen}
        title={editing ? t("Edit Filter") : t("New Filter")}
        onClose={() => setFormOpen(false)}
      >
        <Form
          key={editing ? editing.id : "new"}
          fields={[
            { name: "name", label: t("Filter Name"), type: "text", required: true, placeholder: t("e.g., Last 30 days - Billable") },
            {
              name: "scope",
              label: t("Scope"),
              type: "text",
              required: true,
              placeholder: t("reports"),
              help: t("Where the filter applies: reports, tasks, projects or time_entries."),
            },
            {
              name: "is_shared",
              label: t("Share with team"),
              type: "switch",
              help: t("Other people with the right to see all rows may use this filter."),
            },
            {
              name: "values",
              label: t("Filter values"),
              type: "textarea",
              placeholder: t("project_id = 5"),
              help: t("One per line, as name = value. For example: project_id = 5"),
            },
          ]}
          values={
            editing
              ? {
                  name: editing.name,
                  scope: editing.scope,
                  is_shared: editing.is_shared,
                  values: payloadLines(editing.payload ?? {}),
                }
              : { name: "", scope: "global", is_shared: false, values: "" }
          }
          submitLabel={t("Save")}
          cancelLabel={t("Cancel")}
          onCancel={() => setFormOpen(false)}
          onSubmit={save}
        />
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Filter")}
        lost={t("Are you sure you want to delete this filter?")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
