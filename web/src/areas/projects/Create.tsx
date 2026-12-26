import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast, type Values } from "../../kit";
import { projectBody, projectFields } from "./fields.ts";
import { NewClient } from "./NewClient.tsx";
import { useClients, useCustomFields } from "./parts.tsx";
import type { Project } from "./types/index.ts";

export default function ProjectCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [clientId, setClientId] = useState<string | null>(null);
  const clients = useClients();
  const defs = useCustomFields();
  if (clients.isPending || defs.isPending) return <Loading />;
  if (clients.error || defs.error) return <ErrorBox error={clients.error ?? defs.error} />;

  const create = async (values: Values) => {
    const body = projectBody(values, defs.data?.custom_fields ?? []);
    body.client_id = Number(values.client_id);
    body.budget_threshold_percent =
      values.budget_threshold_percent === null || values.budget_threshold_percent === ""
        ? null
        : Number(values.budget_threshold_percent);
    const reply = await api.post<{ project: Project }>("/api/v1/projects", body);
    await client.invalidateQueries({ queryKey: ["projects"] });
    toast(t("Project created successfully"));
    await navigate(`/projects/${reply.project.id}`);
  };

  return (
    <>
      <PageHead title={t("Create Project")} sub={t("Set up a new project to organize your work and track time")} back={{ to: "/projects", label: t("Projects") }} />
      <Card>
        <NewClient onMade={(made) => setClientId(String(made.id))} />
        <Form
          key={clientId ?? "new"}
          fields={projectFields(clients.data?.clients ?? [], defs.data?.custom_fields ?? [])}
          values={{ billing_type: "hourly", budget_threshold_percent: 80, ...(clientId ? { client_id: clientId } : {}) }}
          submitLabel={t("Create Project")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/projects")}
          onSubmit={create}
        />
      </Card>
    </>
  );
}
