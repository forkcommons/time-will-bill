import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, Card, ErrorBox, Form, Loading, PageHead, Stack, t, useToast } from "../../kit";
import { useProject } from "./parts.tsx";

const quickReasons = () => [
  t("Project completed successfully"),
  t("Client contract ended"),
  t("Project cancelled by client"),
  t("Project on hold indefinitely"),
  t("Maintenance period ended"),
];

export default function ProjectArchive() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const detail = useProject();
  const [quick, setQuick] = useState("");
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;

  const archive = async (values: Record<string, unknown>) => {
    await api.post(`/api/v1/projects/${project.id}/archive`, { reason: values.reason ?? "" });
    await client.invalidateQueries({ queryKey: ["projects"] });
    toast(t("Project archived successfully"));
    await navigate(`/projects/${project.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead title={t("Archive Project")} sub={<span data-raw="">{project.name}</span>} back={{ to: `/projects/${project.id}`, label: t("Project") }} />
      <Card>
        <Stack>
          <ul>
            <li>{t("The project is hidden from active project lists.")}</li>
            <li>{t("No new time entries can be added to this project.")}</li>
            <li>{t("Existing data and time entries are preserved.")}</li>
            <li>{t("You can unarchive the project later if needed.")}</li>
          </ul>
          <div>
            <p>{t("Quick Select")}</p>
            <div className="row">
              {quickReasons().map((reason) => (
                <Button key={reason} small onClick={() => setQuick(reason)}>{reason}</Button>
              ))}
            </div>
          </div>
          <Form
            key={quick}
            fields={[
              { name: "reason", label: t("Reason for Archiving"), type: "textarea", help: t("Optional. Helps with project organization and future reference.") },
            ]}
            values={{ reason: quick }}
            submitLabel={t("Archive Project")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate(`/projects/${project.id}`)}
            onSubmit={archive}
          />
        </Stack>
      </Card>
    </Stack>
  );
}
