import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  RichText,
  Stack,
  t,
  useLive,
  useMe,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { issuesApi, priorities, statuses } from "./parts.tsx";
import type { IssueDetail } from "./types/index.ts";

export default function IssueDetailPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [asking, setAsking] = useState(false);
  const query = useQuery({
    queryKey: ["issues", "one", id],
    queryFn: () => api.get<IssueDetail>(`${issuesApi}/${encodeURIComponent(id)}/detail`),
  });
  useLive("issue.", () => void query.refetch());

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["issues"] });
  };
  const act = async (path: string, body: unknown, message?: string) => {
    try {
      await api.post(`${issuesApi}/${id}/${path}`, body);
      await refresh();
      if (message) toast(message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
      await refresh();
    }
  };

  if (!query.data) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }
  const { issue, related_tasks: relatedTasks, projects, users } = query.data;
  const remove = async () => {
    await api.post(`${issuesApi}/${issue.id}/delete`, {});
    toast(t("Issue deleted successfully."));
    await navigate("/issues");
    await client.invalidateQueries({
      queryKey: ["issues"],
      predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(issue.id)),
    });
  };
  const linkFields: Field[] = [
    {
      name: "task_id",
      label: t("Select a task"),
      type: "choice",
      required: true,
      placeholder: t("Select a task"),
      options: relatedTasks.map((task) => ({
        value: String(task.id),
        label: `${task.name} (${task.status_display})`,
      })),
    },
  ];
  const taskFields: Field[] = [
    {
      name: "project_id",
      label: t("Select a project"),
      type: "choice",
      required: true,
      placeholder: t("Select a project"),
      options: projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "assigned_to",
      label: t("Assigned To"),
      type: "choice",
      placeholder: t("Unassigned"),
      options: users.map((u) => ({ value: String(u.id), label: u.display_name })),
    },
  ];
  return (
    <Stack gap="large">
      <PageHead
        title={issue.title}
        raw
        sub={t("Issue #{id}", { id: issue.id })}
        back={{ to: "/issues", label: t("Back to Issues") }}
        actions={
          <>
            <LinkButton to={`/issues/${issue.id}/edit`} variant="primary">
              {t("Edit Issue")}
            </LinkButton>
            {me.user.is_admin && (
              <Button variant="danger" onClick={() => setAsking(true)}>
                {t("Delete")}
              </Button>
            )}
          </>
        }
      />
      <Grid min={20}>
        <Stack gap="large">
          {issue.description && (
            <Card title={t("Description")}>
              <RichText value={issue.description} />
            </Card>
          )}
          <Card title={t("Task Management")}>
            {issue.task_id ? (
              <Facts
                items={[
                  [
                    t("Linked Task"),
                    <LinkButton to={`/tasks/${issue.task_id}`} small>
                      {issue.task_name ?? `#${issue.task_id}`}
                    </LinkButton>,
                  ],
                ]}
              />
            ) : (
              <Stack>
                <div>
                  <p className="muted">{t("Link to existing task")}:</p>
                  <Form
                    fields={linkFields}
                    submitLabel={t("Link")}
                    noGuard
                    onSubmit={async (values: Values) => {
                      await api.post(`${issuesApi}/${issue.id}/link-task`, {
                        task_id: Number(values.task_id),
                      });
                      await refresh();
                      toast(t("Issue linked to task successfully."));
                    }}
                  />
                </div>
                <div>
                  <p className="muted">{t("Create new task from this issue")}:</p>
                  <Form
                    fields={taskFields}
                    values={{
                      project_id: issue.project_id ? String(issue.project_id) : "",
                      assigned_to: "",
                    }}
                    submitLabel={t("Create Task")}
                    noGuard
                    onSubmit={async (values: Values) => {
                      const reply = await api.post<{ task_id: number }>(
                        `${issuesApi}/${issue.id}/create-task`,
                        {
                          project_id: Number(values.project_id),
                          assigned_to: values.assigned_to ? Number(values.assigned_to) : null,
                        },
                      );
                      await refresh();
                      toast(t("Task created from issue successfully."));
                      await navigate(`/tasks/${reply.task_id}`);
                    }}
                  />
                </div>
              </Stack>
            )}
          </Card>
        </Stack>
        <Card title={t("Details")}>
          <Stack>
            <label className="field">
              <span>{t("Status")}</span>
              <select
                value={issue.status}
                onChange={(e) => void act("status", { status: e.target.value }, t("Issue status updated successfully."))}
              >
                {statuses().map((s) => (
                  <option key={s.value} value={s.value}>
                    {s.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              <span>{t("Priority")}</span>
              <select
                value={issue.priority}
                onChange={(e) =>
                  void act("priority", { priority: e.target.value }, t("Issue priority updated successfully."))
                }
              >
                {priorities().map((p) => (
                  <option key={p.value} value={p.value}>
                    {p.label}
                  </option>
                ))}
              </select>
            </label>
            <label className="field">
              <span>{t("Assigned To")}</span>
              <select
                value={issue.assigned_to ? String(issue.assigned_to) : ""}
                onChange={(e) =>
                  void act(
                    "assign",
                    { user_id: e.target.value ? Number(e.target.value) : null },
                    t("Issue assigned successfully."),
                  )
                }
              >
                <option value="">{t("Unassigned")}</option>
                {users.map((u) => (
                  <option key={u.id} value={String(u.id)}>
                    {u.display_name}
                  </option>
                ))}
              </select>
            </label>
            <Facts
              items={[
                [t("Client"), <Data>{issue.client_name ?? "—"}</Data>],
                ...(issue.project_name ? [[t("Project"), <Data>{issue.project_name}</Data>] as [string, ReactNode]] : []),
                ...(issue.submitted_by_client
                  ? [
                      [
                        t("Submitted By"),
                        <span>
                          <Data>{issue.client_submitter_name || t("Client")}</Data>
                          {issue.client_submitter_email && (
                            <>
                              <br />
                              <span className="muted">
                                <Data>{issue.client_submitter_email}</Data>
                              </span>
                            </>
                          )}
                        </span>,
                      ] as [string, ReactNode],
                    ]
                  : []),
                [t("Created"), <DateText value={issue.created_at} />],
                ...(issue.updated_at !== issue.created_at
                  ? [[t("Last Updated"), <DateText value={issue.updated_at} />] as [string, ReactNode]]
                  : []),
                ...(issue.resolved_at
                  ? [[t("Resolved"), <DateText value={issue.resolved_at} />] as [string, ReactNode]]
                  : []),
              ]}
            />
          </Stack>
        </Card>
      </Grid>
      <ConfirmDelete
        open={asking}
        title={t("Delete Issue")}
        lost={t("Are you sure you want to delete this issue? The issue and its description are lost. Its linked task and time entries stay.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
