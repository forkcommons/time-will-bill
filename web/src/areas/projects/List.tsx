import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api, Button, Card, DataTable, ErrorBox, Grid, Hours, LinkButton, Loading, Money, PageHead, Stack, t, useToast, type Page,
} from "../../kit";
import { billingTypes, StatusBadge, statusFilters, TypeBadge, useClients, useCustomFields } from "./parts.tsx";
import type { Project, ProjectStatus } from "./types/index.ts";

export default function ProjectList() {
  const client = useQueryClient();
  const toast = useToast();
  const [address, setAddress] = useSearchParams();
  const [view, setView] = useState<"list" | "grid">("list");
  const clients = useClients();
  const defs = useCustomFields();
  const status = address.get("status");
  useEffect(() => {
    if (status) return;
    const next = new URLSearchParams(address);
    next.set("status", "all");
    setAddress(next, { replace: true });
  }, [address, setAddress, status]);

  const toggleFavorite = async (project: Project) => {
    try {
      await api.post(`/api/v1/projects/${project.id}/${project.is_favorite ? "unfavorite" : "favorite"}`, {});
      await client.invalidateQueries({ queryKey: ["projects"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const filters = [
    { name: "status", label: t("Status"), options: statusFilters() },
    { name: "client_id", label: t("Client"), options: (clients.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })) },
    { name: "billing_type", label: t("Project Type"), options: billingTypes() },
    { name: "favorites", label: t("Favorites"), options: [{ value: "true", label: t("Only favorites") }] },
    ...(defs.data?.custom_fields ?? []).map((def) => ({ name: `custom_field_${def.field_key}`, label: def.label })),
  ];

  const columns = [
    { id: "name", label: t("Project"), sort: true, render: (p: Project) => <span data-raw="">{p.name}</span> },
    { id: "client", label: t("Client"), sort: true, render: (p: Project) => <span data-raw="">{p.client}</span> },
    { id: "code", label: t("Code"), render: (p: Project) => <span data-raw="">{p.code_display}</span> },
    { id: "billing_type", label: t("Type"), render: (p: Project) => <TypeBadge type={p.billing_type} /> },
    { id: "status", label: t("Status"), sort: true, render: (p: Project) => <StatusBadge status={p.status} /> },
    { id: "hourly_rate", label: t("Hourly Rate"), sort: true, end: true, render: (p: Project) => <Money value={p.hourly_rate} /> },
    { id: "budget_amount", label: t("Budget"), sort: true, end: true, render: (p: Project) => <Money value={p.budget_amount} /> },
    { id: "total_hours", label: t("Hours"), end: true, render: (p: Project) => <Hours hours={p.total_hours} /> },
    {
      id: "favorite",
      label: t("Favorite"),
      render: (p: Project) => (
        <Button small variant="quiet" aria-label={p.is_favorite ? t("Remove from favorites") : t("Add to favorites")} onClick={() => void toggleFavorite(p)}>
          {p.is_favorite ? "★" : "☆"}
        </Button>
      ),
    },
  ];

  const gridParams: Record<string, string | number> = {
    status: status ?? "all",
    page: Number(address.get("page")) || 1,
    per_page: 25,
  };
  for (const key of ["q", "sort", "client_id", "billing_type", "favorites"]) {
    const value = address.get(key);
    if (value) gridParams[key] = value;
  }
  for (const def of defs.data?.custom_fields ?? []) {
    const value = address.get(`custom_field_${def.field_key}`);
    if (value) gridParams[`custom_field_${def.field_key}`] = value;
  }
  const grid = useQuery({
    queryKey: ["projects", "grid", gridParams],
    queryFn: () => api.get<Page<Project>>("/api/v1/projects", gridParams),
    enabled: view === "grid",
  });

  const bulk = async (ids: (string | number)[], newStatus: ProjectStatus) => {
    await api.post("/api/v1/projects/bulk-status-change", {
      project_ids: ids.map(Number),
      new_status: newStatus,
    });
    await client.invalidateQueries({ queryKey: ["projects"] });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Projects")}
        sub={t("All the projects of your clients")}
        actions={
          <>
            <Button small onClick={() => setView(view === "list" ? "grid" : "list")}>{view === "list" ? t("Grid View") : t("List View")}</Button>
            <LinkButton to="/projects/new" variant="primary">{t("Create Project")}</LinkButton>
          </>
        }
      />
      {view === "list" ? (
        <Card>
          <DataTable<Project>
            id="projects"
            load={(params) => api.get<Page<Project>>("/api/v1/projects", { ...params, status: params.status || "all" })}
            filters={filters}
            columns={columns}
            rowLink={(p) => `/projects/${p.id}`}
            actions={[
              { label: t("Mark as Active"), run: (ids) => bulk(ids, "active") },
              { label: t("Mark as Inactive"), run: (ids) => bulk(ids, "inactive") },
              { label: t("Archive"), run: (ids) => bulk(ids, "archived"), confirm: t("Archived projects leave the active list. Nothing is deleted.") },
            ]}
            exports={[{ label: t("Export CSV"), path: "/api/v1/projects/export" }]}
            empty={{
              title: t("No projects yet"),
              text: t("Create your first project to start tracking time."),
              action: <LinkButton to="/projects/new" variant="primary">{t("Create your first project")}</LinkButton>,
            }}
          />
        </Card>
      ) : (
        <Stack>
          <ErrorBox error={grid.error} retry={() => void grid.refetch()} />
          {grid.isPending && <Loading />}
          {grid.data && !grid.data.items.length && (
            <Card>
              <p>{t("No projects yet")}</p>
              <LinkButton to="/projects/new" variant="primary">{t("Create your first project")}</LinkButton>
            </Card>
          )}
          {grid.data && grid.data.items.length > 0 && (
            <Grid min={16}>
              {grid.data.items.map((p) => (
                <Card key={p.id}>
                  <Stack gap="small">
                    <h3><LinkButton to={`/projects/${p.id}`} variant="quiet"><span data-raw="">{p.name}</span></LinkButton></h3>
                    <p className="muted" data-raw="">{p.client} · {p.code_display}</p>
                    <div className="row">
                      <TypeBadge type={p.billing_type} />
                      <StatusBadge status={p.status} />
                    </div>
                    <p><Hours hours={p.total_hours} /> · <Money value={p.hourly_rate} /></p>
                  </Stack>
                </Card>
              ))}
            </Grid>
          )}
        </Stack>
      )}
    </Stack>
  );
}
