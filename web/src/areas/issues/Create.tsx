import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Card,
  ErrorBox,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { issuesApi, priorities } from "./parts.tsx";
import type { Issue, IssueOptions } from "./types/index.ts";

export default function IssueCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const options = useQuery({
    queryKey: ["issues", "options"],
    queryFn: () => api.get<IssueOptions>(`${issuesApi}/options`),
  });
  if (options.isPending) return <Loading />;
  if (options.error) return <ErrorBox error={options.error} retry={() => void options.refetch()} />;
  if (!options.data) return null;
  const data = options.data;
  const locked = data.locked_client;
  const clients = locked ? [locked] : data.clients;
  const single = clients.length === 1 ? clients[0] : undefined;
  const initialClient = locked ?? single;
  const fields: Field[] = [
    { name: "title", label: t("Title"), type: "text", required: true, maxLength: 300 },
    { name: "description", label: t("Description"), type: "textarea", maxLength: 5000 },
    {
      name: "client_id",
      label: t("Client"),
      type: "choice",
      required: true,
      placeholder: t("Select a client..."),
      options: clients.map((c) => ({ value: String(c.id), label: c.name })),
    },
    { name: "priority", label: t("Priority"), type: "choice", options: priorities() },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      placeholder: t("No project"),
      options: data.projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "assigned_to",
      label: t("Assigned To"),
      type: "choice",
      placeholder: t("Unassigned"),
      options: data.users.map((u) => ({ value: String(u.id), label: u.display_name })),
    },
  ];
  const create = async (values: Values) => {
    const reply = await api.post<{ issue: Issue }>(`${issuesApi}/create`, {
      title: values.title,
      description: values.description,
      client_id: values.client_id ? Number(values.client_id) : null,
      priority: values.priority || "medium",
      project_id: values.project_id ? Number(values.project_id) : null,
      assigned_to: values.assigned_to ? Number(values.assigned_to) : null,
    });
    await client.invalidateQueries({ queryKey: ["issues"] });
    toast(t("Issue created successfully."));
    await navigate(`/issues/${reply.issue.id}`);
  };
  return (
    <>
      <PageHead
        title={t("Create New Issue")}
        sub={t("Report a new issue or bug")}
        back={{ to: "/issues", label: t("Issues") }}
      />
      <Grid min={20}>
        <Card>
          <Form
            fields={fields}
            values={{ priority: "medium", client_id: initialClient ? String(initialClient.id) : "" }}
            submitLabel={t("Create Issue")}
            onCancel={() => void navigate("/issues")}
            onSubmit={create}
          />
        </Card>
        <Stack>
          <Card title={t("Before you save")}>
            <ul>
              <li>{t("Choose the client the issue belongs to.")}</li>
              <li>{t("A project is optional, but it must belong to the same client.")}</li>
              <li>{t("You can link a task or make one from the issue after you save it.")}</li>
            </ul>
          </Card>
          <Card title={t("Client list")}>
            <p className="muted">{t("Clients come from the Clients area of the program.")}</p>
            <p>
              <LinkButton to="/clients" small>
                {t("Open Clients")}
              </LinkButton>
            </p>
          </Card>
        </Stack>
      </Grid>
    </>
  );
}
