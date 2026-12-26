import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  Dialog,
  EmptyState,
  ErrorBox,
  Form,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { geofencesApi, policyLabel } from "./parts.ts";
import type { Geofence } from "./types/index.ts";

const policies = () => [
  { value: "log", label: t("Log only") },
  { value: "warn", label: t("Warn") },
  { value: "block", label: t("Block") },
];

async function loadProjects(query: string) {
  const page = await api.get<{ items: { id: number; name: string }[] }>("/api/v1/projects", {
    per_page: 100,
    q: query,
  });
  return page.items.map((p) => ({ value: p.id, label: p.name }));
}

const geofenceFields = (): Field[] => [
  { name: "name", label: t("Name"), type: "text", required: true },
  { name: "address", label: t("Address (display only)"), type: "text" },
  { name: "lat", label: t("Latitude"), type: "number", required: true },
  { name: "lng", label: t("Longitude"), type: "number", required: true },
  { name: "radius_m", label: t("Radius (m)"), type: "number", required: true, presets: [
    { label: t("50 m"), value: "50" },
    { label: t("100 m"), value: "100" },
    { label: t("250 m"), value: "250" },
  ] },
  {
    name: "project_id",
    label: t("Project (optional)"),
    type: "search",
    help: t("Leave empty for all workdays."),
    load: loadProjects,
  },
  { name: "policy", label: t("Policy"), type: "choice", required: true, options: policies() },
  { name: "is_active", label: t("Active"), type: "switch" },
];

function editValues(geofence: Geofence): Values {
  return {
    name: geofence.name,
    address: geofence.address ?? "",
    lat: geofence.lat,
    lng: geofence.lng,
    radius_m: geofence.radius_m,
    project_id:
      geofence.project_id === null
        ? null
        : { value: geofence.project_id, label: geofence.project_name ?? `${t("Project")} #${geofence.project_id}` },
    policy: geofence.policy,
    is_active: geofence.is_active,
  };
}

function output(body: Values) {
  const project = body.project_id as { value?: number | string } | null | undefined;
  return {
    name: body.name,
    address: body.address,
    lat: body.lat,
    lng: body.lng,
    radius_m: body.radius_m,
    project_id: project?.value ?? null,
    policy: body.policy,
    is_active: body.is_active,
  };
}

export default function Geofences() {
  const client = useQueryClient();
  const toast = useToast();
  const [editing, setEditing] = useState<Geofence | null>(null);
  const [deleting, setDeleting] = useState<Geofence | null>(null);
  const [formKey, setFormKey] = useState(0);
  const query = useQuery({
    queryKey: ["belgium", "geofences"],
    queryFn: () => api.get<{ geofences: Geofence[] }>(`${geofencesApi}/all`),
  });
  const geofences = query.data?.geofences ?? [];
  const refresh = () => client.invalidateQueries({ queryKey: ["belgium", "geofences"] });

  const create = async (values: Values) => {
    await api.post(geofencesApi, output(values));
    await refresh();
    toast(t("Geofence created"));
    setFormKey((n) => n + 1);
  };

  const saveEdit = async (values: Values) => {
    if (!editing) return;
    await api.put(`${geofencesApi}/${editing.id}`, output(values));
    await refresh();
    toast(t("Geofence updated"));
    setEditing(null);
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${geofencesApi}/${deleting.id}`);
    await refresh();
    toast(t("Geofence deleted"));
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Geofences")} sub={t("Field geofencing and attendance policies")} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card title={t("Configured Geofences")}>
        {query.isPending && <Loading />}
        {query.data && geofences.length === 0 && (
          <EmptyState
            title={t("No geofences configured yet.")}
            text={t("Add a work area below to check clock-ins against it.")}
          />
        )}
        {geofences.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Name")}</th>
                  <th scope="col">{t("Location")}</th>
                  <th scope="col">{t("Address (display only)")}</th>
                  <th scope="col">{t("Policy")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {geofences.map((geofence) => (
                  <tr key={geofence.id}>
                    <td data-label={t("Name")}>
                      <Data>{geofence.name}</Data>{" "}
                      {!geofence.is_active && <Badge tone="neutral">{t("Inactive")}</Badge>}
                    </td>
                    <td data-label={t("Location")}>
                      <Num value={geofence.lat} decimals={5} />, <Num value={geofence.lng} decimals={5} /> ·{" "}
                      <Num value={geofence.radius_m} /> m
                      {geofence.project_name && (
                        <>
                          {" "}· <Data>{geofence.project_name}</Data>
                        </>
                      )}
                    </td>
                    <td data-label={t("Address (display only)")}>
                      {geofence.address ? <Data>{geofence.address}</Data> : <span className="muted">—</span>}
                    </td>
                    <td data-label={t("Policy")}>{policyLabel(geofence.policy)}</td>
                    <td data-label={t("Actions")}>
                      <div className="row">
                        <Button small onClick={() => setEditing(geofence)}>{t("Edit")}</Button>
                        <Button small variant="danger" onClick={() => setDeleting(geofence)}>
                          {t("Delete")}
                        </Button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <Card title={t("Create Geofence")}>
        <Stack>
          <p className="muted">
            {t("Policies: log records violations, warn allows clock-in/out with a warning, block prevents the action.")}
          </p>
          <Form
            key={formKey}
            fields={geofenceFields()}
            values={{ radius_m: 100, policy: "log", is_active: true }}
            submitLabel={t("Create Geofence")}
            onSubmit={create}
          />
        </Stack>
      </Card>
      <Dialog open={editing !== null} title={t("Edit geofence")} onClose={() => setEditing(null)} wide>
        {editing && (
          <Form
            fields={geofenceFields()}
            values={editValues(editing)}
            submitLabel={t("Save")}
            cancelLabel={t("Cancel")}
            onCancel={() => setEditing(null)}
            onSubmit={saveEdit}
          />
        )}
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete this geofence?")}
        lost={
          deleting
            ? t("The geofence {name} will be removed. Clock-ins will no longer be checked against it.", {
                name: deleting.name,
              })
            : ""
        }
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
