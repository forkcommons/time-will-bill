import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  Form,
  Grid,
  Hours,
  LinkButton,
  Loading,
  Money,
  PageHead,
  Progress,
  RichText,
  Row,
  Stack,
  t,
  Timeline,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import { billableLabel, Confirm, optionsApi, PriorityBadge, statusLabel, StatusBadge, tasksApi } from "./parts.tsx";
import type { SiblingTask, TaskDetail, TaskOptions } from "./types/index.ts";

function ChecklistAdd({ taskId, onAdded }: { taskId: number; onAdded: () => Promise<void> }) {
  const toast = useToast();
  return (
    <Form
      fields={[{ name: "text", label: t("Add checklist item"), type: "text", required: true, maxLength: 500, placeholder: t("Add an item…") }]}
      submitLabel={t("Add")}
      onSubmit={async (values: Values) => {
        await api.post(`${tasksApi}/${taskId}/checklist`, { text: values.text });
        await onAdded();
        toast(t("Checklist item added"));
      }}
    />
  );
}

function DependencyAdd({ taskId, siblings, onAdded }: { taskId: number; siblings: SiblingTask[]; onAdded: () => Promise<void> }) {
  return (
    <Form
      fields={[{
        name: "depends_on_id",
        label: t("Add blocker"),
        type: "choice",
        required: true,
        placeholder: t("Select a task…"),
        options: siblings.map((s) => ({ value: String(s.id), label: s.name })),
      }]}
      submitLabel={t("Add")}
      onSubmit={async (values: Values) => {
        await api.post(`${tasksApi}/${taskId}/dependencies`, { depends_on_id: Number(values.depends_on_id) });
        await onAdded();
      }}
    />
  );
}

const actionLabel = (action: string): string => {
  if (action === "created") return t("Created");
  if (action === "updated") return t("Updated");
  if (action === "deleted") return t("Deleted");
  return action;
};

export default function TaskDetailPage() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["tasks", "one", id],
    queryFn: () => api.get<TaskDetail>(`${tasksApi}/${id}`),
    enabled: Boolean(id),
  });
  const options = useQuery({ queryKey: ["tasks", "options"], queryFn: () => api.get<TaskOptions>(optionsApi) });
  const timer = useQuery({
    queryKey: ["timer", "status"],
    queryFn: () => api.get<{ active: boolean; timer?: { id?: number; task_id?: number | null } | null }>("/api/v1/timer/status"),
    retry: false,
  });
  useLive("task.", () => void query.refetch());
  const [askingDelete, setAskingDelete] = useState(false);
  const [deletingEntry, setDeletingEntry] = useState<number | null>(null);
  const [confirm, setConfirm] = useState<{ status: string; title: string; text: string; label: string } | null>(null);

  if (!query.data) return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  const { task, checklist, blocked_by: blockedBy, blocks: dependent, siblings, time_entries: entries, history, permissions } = query.data;

  const refresh = async () => {
    await client.invalidateQueries({ queryKey: ["tasks"] });
    await client.invalidateQueries({ queryKey: ["my-tasks"] });
  };
  const changeStatus = async (status: string) => {
    await api.post(`${tasksApi}/${task.id}/status`, { status });
    await refresh();
    toast(t("Task status updated to {status}", { status: statusLabel(status) }));
  };
  const timerAction = async (path: string, body?: unknown) => {
    try {
      await api.post(path, body);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["timer", "status"] }),
        client.invalidateQueries({ queryKey: ["tasks"] }),
        client.invalidateQueries({ queryKey: ["time-entries"] }),
      ]);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const removeTask = async () => {
    await api.del(`${tasksApi}/${task.id}`);
    toast(t("Task deleted successfully"));
    await navigate("/tasks");
    await client.invalidateQueries({ queryKey: ["tasks"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(task.id)) });
    await client.invalidateQueries({ queryKey: ["my-tasks"] });
  };
  const toggleItem = async (itemId: number) => {
    await api.post(`${tasksApi}/checklist/${itemId}/toggle`, {});
    await refresh();
  };
  const removeItem = async (itemId: number) => {
    await api.post(`${tasksApi}/checklist/${itemId}/delete`, {});
    await refresh();
    toast(t("Checklist item deleted"));
  };
  const removeDependency = async (depId: number) => {
    await api.del(`${tasksApi}/${task.id}/dependencies/${depId}`);
    await refresh();
    toast(t("Dependency removed"));
  };

  const statusButtons: ReactNode[] = [];
  if (permissions.manage) {
    if (task.status === "todo" || task.status === "review") {
      statusButtons.push(
        <Button
          key="start"
          variant="primary"
          onClick={() => setConfirm({ status: "in_progress", title: t("Change Task Status"), text: t("Start task and mark as In Progress?"), label: t("Start") })}
        >
          {t("Start")}
        </Button>,
      );
    } else if (task.status === "in_progress") {
      statusButtons.push(
        <Button
          key="pause"
          onClick={() => setConfirm({ status: "todo", title: t("Change Task Status"), text: t("Mark task as To Do?"), label: t("Pause") })}
        >
          {t("Pause")}
        </Button>,
        <Button
          key="complete"
          variant="primary"
          onClick={() => setConfirm({ status: "done", title: t("Complete Task"), text: t("Mark task as Done?"), label: t("Complete") })}
        >
          {t("Complete")}
        </Button>,
      );
    } else if (task.status === "done") {
      statusButtons.push(
        <Button
          key="reopen"
          onClick={() => setConfirm({ status: "review", title: t("Reopen Task"), text: t("Reopen task to Review?"), label: t("Reopen") })}
        >
          {t("Reopen")}
        </Button>,
      );
    }
  }

  const customEntries = task.custom_fields && typeof task.custom_fields === "object"
    ? Object.entries(task.custom_fields as Record<string, unknown>)
    : [];
  const assigneeNames = task.assignees.map((a) => a.display_name).join(", ");
  const running = timer.data?.active ? timer.data.timer : null;
  const actions = (
    <>
      {running && running.task_id === task.id ? (
        <Button variant="danger" onClick={() => void timerAction("/api/v1/timer/stop")}>{t("Stop Timer")}</Button>
      ) : !running ? (
        <Button variant="primary" onClick={() => void timerAction("/api/v1/timer/start", { project_id: task.project_id, task_id: task.id })}>
          {t("Start Timer")}
        </Button>
      ) : null}
      {permissions.edit && <LinkButton to={`/tasks/${task.id}/edit`} variant="primary">{t("Edit Task")}</LinkButton>}
      {statusButtons}
      {permissions.delete && <Button variant="danger" onClick={() => setAskingDelete(true)}>{t("Delete Task")}</Button>}
    </>
  );

  return (
    <Stack gap="large">
      <PageHead
        title={task.name}
        raw
        sub={<><Data>{task.project_name}</Data> · <Data>{task.project_code}</Data></>}
        back={{ to: "/tasks", label: t("Tasks") }}
        actions={actions}
      />
      <Grid min={20}>
        <Stack gap="large">
          {task.description && (
            <Card title={t("Description")}>
              <RichText value={task.description} />
            </Card>
          )}
          <Card title={t("Checklist")} actions={<span data-fmt="">{checklist.done} / {checklist.total}</span>}>
            <Stack gap="small">
              <Progress value={checklist.progress} label={t("Checklist progress")} tone="good" />
              {checklist.items.length === 0 && <p className="muted">{t("No checklist items yet.")}</p>}
              {checklist.items.length > 0 && (
                <ul>
                  {checklist.items.map((item) => (
                    <li key={item.id}>
                      <Row>
                        <label className="check grow">
                          <input
                            type="checkbox"
                            checked={item.is_done}
                            disabled={!permissions.manage}
                            onChange={() => void toggleItem(item.id)}
                          />
                          <span data-raw="" className={item.is_done ? "muted" : undefined}>{item.text}</span>
                        </label>
                        {permissions.manage && (
                          <Button small variant="quiet" aria-label={t("Delete checklist item")} onClick={() => void removeItem(item.id)}>
                            ✕
                          </Button>
                        )}
                      </Row>
                    </li>
                  ))}
                </ul>
              )}
              {permissions.manage && <ChecklistAdd key={`add-${checklist.total}`} taskId={task.id} onAdded={refresh} />}
            </Stack>
          </Card>
          <Card title={t("Dependencies")}>
            <Stack gap="small">
              {task.is_blocked && <p><Badge tone="warn">{t("Blocked")}</Badge> {t("This task is blocked until its dependencies are completed.")}</p>}
              <h3>{t("Blocked by")}</h3>
              {blockedBy.length === 0 && <p className="muted">{t("None")}</p>}
              {blockedBy.length > 0 && (
                <Row>
                  {blockedBy.map((dep) => (
                    <span key={dep.id} className="chip">
                      <LinkButton to={`/tasks/${dep.depends_on_id}`} small><Data>{dep.depends_on_name}</Data></LinkButton>
                      <StatusBadge status={dep.depends_on_status} label={dep.depends_on_status_display} />
                      {permissions.manage && (
                        <Button small variant="quiet" aria-label={t("Remove dependency")} onClick={() => void removeDependency(dep.id)}>
                          ✕
                        </Button>
                      )}
                    </span>
                  ))}
                </Row>
              )}
              <h3>{t("Blocks")}</h3>
              {dependent.length === 0 && <p className="muted">{t("None")}</p>}
              {dependent.length > 0 && (
                <Row>
                  {dependent.map((dep) => (
                    <LinkButton key={dep.id} to={`/tasks/${dep.task_id}`} small>
                      <Data>{dep.name}</Data>
                    </LinkButton>
                  ))}
                </Row>
              )}
              {permissions.manage && siblings.length > 0 && (
                <DependencyAdd key={`dep-${blockedBy.length}`} taskId={task.id} siblings={siblings} onAdded={refresh} />
              )}
            </Stack>
          </Card>
          <Card title={t("Time Entries")} actions={<span>{t("Total")}: <Hours hours={task.total_hours} /></span>}>
            {entries.length === 0 && <p className="muted">{t("No time has been logged for this task.")}</p>}
            {entries.length > 0 && (
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Date")}</th>
                    <th scope="col">{t("Duration")}</th>
                    <th scope="col">{t("User")}</th>
                    <th scope="col">{t("Notes")}</th>
                    <th scope="col">{t("Actions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {entries.map((entry) => (
                    <tr key={entry.id}>
                      <td data-label={t("Date")}><DateText value={entry.work_date} /></td>
                      <td data-label={t("Duration")}><Hours seconds={entry.duration_seconds} /></td>
                      <td data-label={t("User")}><Data>{entry.user_name}</Data></td>
                      <td data-label={t("Notes")}>
                        {entry.notes ? (
                          <Data>{entry.notes.length > 50 ? `${entry.notes.slice(0, 50)}…` : entry.notes}</Data>
                        ) : (
                          <span className="muted">—</span>
                        )}
                      </td>
                      <td data-label={t("Actions")}>
                        <Row>
                          <Button small onClick={() => void timerAction(`/api/v1/timer/resume/${entry.id}`)}>{t("Resume")}</Button>
                          <LinkButton to={`/time-entries/${entry.id}/edit`} small>{t("Edit")}</LinkButton>
                          <Button small variant="danger" onClick={() => setDeletingEntry(entry.id)}>{t("Delete")}</Button>
                        </Row>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {entries.length === 100 && (
              <p className="muted">{t("Showing the last 100 entries. The total above includes all time logged on this task.")}</p>
            )}
          </Card>
          {history.length > 0 && (
            <Card title={t("History")}>
              <Timeline
                items={history.map((entry) => ({
                  id: entry.id,
                  at: entry.created_at,
                  title: entry.description ? (
                    <Data>{entry.description}</Data>
                  ) : (
                    actionLabel(entry.action)
                  ),
                  text: entry.user_name ? <Data>{entry.user_name}</Data> : undefined,
                }))}
              />
            </Card>
          )}
        </Stack>
        <Card title={t("Details")}>
          <Facts
            items={[
              [t("Status"), <span><StatusBadge status={task.status} label={task.status_display} />{task.is_blocked && <> <Badge tone="warn">{t("Blocked")}</Badge></>}</span>],
              [t("Priority"), <PriorityBadge priority={task.priority} />],
              [t("Project"), <span><Data>{task.project_name}</Data> <Badge>{task.project_code}</Badge></span>],
              [t("Assigned To"), task.assignees.length ? <Data>{assigneeNames}</Data> : <span className="muted">{t("Unassigned")}</span>],
              [
                t("Tags"),
                task.tag_list.length ? (
                  <span className="row">{task.tag_list.map((tag) => <span key={tag} className="chip" data-raw="">{tag}</span>)}</span>
                ) : (
                  <span className="muted">—</span>
                ),
              ],
              ...(customEntries.length
                ? [[
                    t("Custom Fields"),
                    <Stack key="cf" gap="small">
                      {customEntries.map(([key, value]) => (
                        <span key={key}>
                          <span className="muted">{options.data?.custom_fields.find((d) => d.field_key === key)?.label ?? key}</span>{" "}
                          <Data>{value === null || value === undefined ? "" : String(value)}</Data>
                        </span>
                      ))}
                    </Stack>,
                  ] as [string, ReactNode]]
                : []),
              ...(task.milestone_name
                ? [[t("Milestone"), <LinkButton key="ms" to={`/projects/${task.project_id}/milestones`} small><Data>{task.milestone_name}</Data></LinkButton>] as [string, ReactNode]]
                : []),
              [t("Due Date"), task.due_date ? <span><DateText value={task.due_date} />{task.is_overdue && <> <Badge tone="bad">{t("Overdue")}</Badge></>}</span> : <span className="muted">—</span>],
              [t("Estimated"), <Hours hours={task.estimated_hours} />],
              [
                t("Tracked"),
                <span>
                  <Hours hours={task.total_hours} />
                  {task.total_billable_hours > 0 && (
                    <span className="muted"> (<Hours hours={task.total_billable_hours} /> {t("billable")})</span>
                  )}
                </span>,
              ],
              [t("Billable by default"), billableLabel(task.default_billable)],
              ...(task.hourly_rate !== null ? [[t("Hourly price"), <Money key="rate" value={task.hourly_rate} />] as [string, ReactNode]] : []),
            ]}
          />
        </Card>
      </Grid>
      <Confirm
        open={confirm !== null}
        title={confirm?.title ?? ""}
        text={confirm?.text ?? ""}
        confirmLabel={confirm?.label ?? ""}
        onClose={() => setConfirm(null)}
        onConfirm={() => changeStatus(confirm!.status)}
      />
      <ConfirmDelete
        open={askingDelete}
        title={t("Delete Task")}
        lost={t("Are you sure you want to delete this task? This action cannot be undone. Time entries and comments must be removed first.")}
        onClose={() => setAskingDelete(false)}
        onDelete={removeTask}
      />
      <ConfirmDelete
        open={deletingEntry !== null}
        title={t("Delete time entry")}
        lost={t("This time entry will be removed.")}
        onClose={() => setDeletingEntry(null)}
        onDelete={async () => {
          if (deletingEntry === null) return;
          await api.del(`/api/v1/time-entries/${deletingEntry}`);
          setDeletingEntry(null);
          toast(t("Entry deleted."));
          await refresh();
          await client.invalidateQueries({ queryKey: ["time-entries"] });
        }}
      />
    </Stack>
  );
}
