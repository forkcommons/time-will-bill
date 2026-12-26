import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, ErrorBox, Facts, Form, Loading, PageHead, Stack, t, useToast, type Values,
} from "../../kit";
import { projectBody, projectFields, projectValues } from "./fields.ts";
import { NewClient } from "./NewClient.tsx";
import { StatusBadge, TypeBadge, useClients, useCustomFields, useMembers, usePeople, useProject } from "./parts.tsx";

export default function ProjectEdit() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const [clientId, setClientId] = useState<string | null>(null);
  const detail = useProject();
  const members = useMembers(id);
  const people = usePeople();
  const clients = useClients();
  const defs = useCustomFields();
  if (detail.isPending || members.isPending || people.isPending || clients.isPending || defs.isPending) return <Loading />;
  if (detail.error) return <ErrorBox error={detail.error} retry={() => void detail.refetch()} />;
  if (!detail.data) return <ErrorBox error={t("This was not found. It may have been deleted, or you may not see it.")} />;
  const project = detail.data.project;
  const fieldDefs = defs.data?.custom_fields ?? [];
  const memberIds = (members.data?.members ?? []).map((m) => m.user_id);

  const save = async (values: Values) => {
    const body = projectBody(values, fieldDefs, project.custom_fields);
    body.client_id = Number(values.client_id);
    body.budget_threshold_percent =
      values.budget_threshold_percent === null || values.budget_threshold_percent === ""
        ? null
        : Number(values.budget_threshold_percent);
    await api.patch(`/api/v1/projects/${project.id}`, body);
    const chosen = Array.isArray(values.members) ? (values.members as string[]).map(Number) : [];
    await api.put(`/api/v1/projects/${project.id}/members`, {
      members: chosen.map((user_id) => ({ user_id })),
    });
    await client.invalidateQueries({ queryKey: ["projects"] });
    toast(t("Project updated successfully"));
    await navigate(`/projects/${project.id}`);
  };

  const remove = async () => {
    await api.post(`/api/v1/projects/${project.id}/delete`, {});
    toast(t("Project deleted successfully"));
    await navigate("/projects");
    await client.invalidateQueries({ queryKey: ["projects"] });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Edit Project")}
        sub={<span data-raw="">{project.name}</span>}
        back={{ to: `/projects/${project.id}`, label: t("Project") }}
        actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete Project")}</Button>}
      />
      <Card>
        <Stack>
          <Facts
            items={[
              [t("Type"), <TypeBadge type={project.billing_type} />],
              [t("Status"), <StatusBadge status={project.status} />],
            ]}
          />
          <NewClient onMade={(made) => setClientId(String(made.id))} />
          <Form
            key={clientId ?? "edit"}
            fields={projectFields(clients.data?.clients ?? [], fieldDefs, true, people.data?.people ?? [])}
            values={{ ...projectValues(project, fieldDefs, memberIds), ...(clientId ? { client_id: clientId } : {}) }}
            submitLabel={t("Save Changes")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate(`/projects/${project.id}`)}
            onSubmit={save}
          />
        </Stack>
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Project")}
        label={t("Delete Project")}
        lost={t("The project and its tasks, milestones, costs, fees and attachments are lost. Projects with time entries or a fee on a bill cannot be deleted.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
