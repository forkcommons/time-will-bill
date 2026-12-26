import { useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  DataTable,
  DateText,
  Dialog,
  ErrorBox,
  Grid,
  Hours,
  LinkButton,
  Num,
  PageHead,
  Progress,
  Stack,
  StatTile,
  Tabs,
  t,
  useLive,
  useToast,
  type BulkAction,
  type Filter,
  type Params,
} from "../../kit";
import { optionsApi, priorities, PriorityBadge, StatusBadge, statusesFor, tasksApi } from "./parts.tsx";
import type { BulkResult, Task, TaskListReply, TaskOptions } from "./types/index.ts";

type BulkKind = "status" | "assign" | "project";

function MultiFilter({ label, options, chosen, onToggle }: {
  label: string;
  options: { value: string; label: string }[];
  chosen: string[];
  onToggle: (value: string) => void;
}) {
  return (
    <div className="field">
      <span>{label}</span>
      <div className="checks" role="group" aria-label={label}>
        {options.map((option) => (
          <label key={option.value} className="check">
            <input type="checkbox" checked={chosen.includes(option.value)} onChange={() => onToggle(option.value)} />
            <span data-raw="">{option.label}</span>
          </label>
        ))}
      </div>
    </div>
  );
}

function BulkDialog({ bulk, options, onClose }: {
  bulk: { kind: BulkKind; ids: number[] };
  options: TaskOptions | undefined;
  onClose: (ok: boolean) => void;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [choice, setChoice] = useState("");
  const [people, setPeople] = useState<number[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<unknown>(null);
  const title = bulk.kind === "status"
    ? t("Change Status for Selected Tasks")
    : bulk.kind === "assign"
      ? t("Assign Selected Tasks")
      : t("Move Selected Tasks to Project");
  const submitLabel = bulk.kind === "status" ? t("Update Status") : bulk.kind === "assign" ? t("Assign Tasks") : t("Move Tasks");
  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      let result: BulkResult;
      if (bulk.kind === "status") {
        result = await api.post<BulkResult>(`${tasksApi}/bulk-status`, { task_ids: bulk.ids, status: choice });
      } else if (bulk.kind === "assign") {
        result = await api.post<BulkResult>(`${tasksApi}/bulk-assign`, { task_ids: bulk.ids, assignee_ids: people });
      } else {
        result = await api.post<BulkResult>(`${tasksApi}/bulk-move-project`, { task_ids: bulk.ids, project_id: Number(choice) });
      }
      await Promise.all([
        client.invalidateQueries({ queryKey: ["tasks"] }),
        client.invalidateQueries({ queryKey: ["my-tasks"] }),
      ]);
      if (result.entries_moved !== undefined || result.entries_stayed !== undefined) {
        toast(t("Moved {moved} time entries to the new project. {stayed} stayed.", { moved: result.entries_moved ?? 0, stayed: result.entries_stayed ?? 0 }));
      } else if (result.updated > 0) {
        toast(result.message || t("Done"));
      }
      if (result.skipped > 0) toast(result.message || t("Some tasks were skipped"), { tone: "bad" });
      onClose(true);
    } catch (e) {
      setError(e);
    } finally {
      setBusy(false);
    }
  };
  const ready = bulk.kind === "assign" ? people.length > 0 : choice !== "";
  return (
    <Dialog
      open
      title={title}
      onClose={() => onClose(false)}
      actions={
        <>
          <Button onClick={() => onClose(false)}>{t("Cancel")}</Button>
          <Button variant="primary" disabled={busy || !ready} onClick={() => void submit()}>{submitLabel}</Button>
        </>
      }
    >
      <ErrorBox error={error} />
      {bulk.kind === "status" && (
        <label className="field">
          <span>{t("Select Status")}</span>
          <select value={choice} onChange={(e) => setChoice(e.target.value)}>
            <option value="">{t("Choose…")}</option>
            {statusesFor(options, null).map((o) => <option key={o.value} value={o.value}>{o.label}</option>)}
          </select>
        </label>
      )}
      {bulk.kind === "assign" && (
        <div className="field">
          <span>{t("Select Users")}</span>
          <div className="checks" role="group" aria-label={t("Select Users")}>
            {(options?.users ?? []).map((u) => (
              <label key={u.id} className="check">
                <input
                  type="checkbox"
                  checked={people.includes(u.id)}
                  onChange={(e) => setPeople(e.target.checked ? [...people, u.id] : people.filter((x) => x !== u.id))}
                />
                <span>{u.display_name}</span>
              </label>
            ))}
          </div>
          <p className="help">{t("Choose one or more people. This replaces the current assignees.")}</p>
        </div>
      )}
      {bulk.kind === "project" && (
        <label className="field">
          <span>{t("Select Project")}</span>
          <select value={choice} onChange={(e) => setChoice(e.target.value)}>
            <option value="">{t("Choose…")}</option>
            {(options?.projects ?? []).map((p) => <option key={p.id} value={String(p.id)}>{p.name}</option>)}
          </select>
        </label>
      )}
    </Dialog>
  );
}

export default function TaskList() {
  const client = useQueryClient();
  const toast = useToast();
  const [address, setAddress] = useSearchParams();
  const mine = address.get("mine") === "1";
  const options = useQuery({ queryKey: ["tasks", "options"], queryFn: () => api.get<TaskOptions>(optionsApi) });
  const [counts, setCounts] = useState<Record<string, number>>({});
  const [bulk, setBulk] = useState<{ kind: BulkKind; ids: number[] } | null>(null);
  const settle = useRef<((ok: boolean) => void) | null>(null);
  const timer = useQuery({
    queryKey: ["timer", "status"],
    queryFn: () => api.get<{ active: boolean; timer?: { id?: number; task_id?: number | null } | null }>("/api/v1/timer/status"),
    retry: false,
  });
  const multi = (name: string) => (address.get(name) ?? "").split(",").map((value) => value.trim()).filter(Boolean);
  const toggleMulti = (name: string, value: string) => {
    const nextValues = multi(name).includes(value) ? multi(name).filter((item) => item !== value) : [...multi(name), value];
    setAddress(
      (old) => {
        const next = new URLSearchParams(old);
        if (nextValues.length) next.set(name, nextValues.join(","));
        else next.delete(name);
        next.delete("page");
        return next;
      },
      { replace: true },
    );
  };
  const multiParams: Record<string, string> = {};
  for (const name of ["status", "project_ids", "assigned_to_ids", "tags"]) {
    const values = multi(name);
    if (values.length) multiParams[name] = values.join(",");
  }
  const multiKey = JSON.stringify(multiParams);
  const multiQuery = new URLSearchParams(multiParams).toString();
  const timerAction = async (path: string, body?: unknown) => {
    try {
      await api.post(path, body);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["timer", "status"] }),
        client.invalidateQueries({ queryKey: ["tasks"] }),
        client.invalidateQueries({ queryKey: ["my-tasks"] }),
        client.invalidateQueries({ queryKey: ["time-entries"] }),
      ]);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  useLive("task.", () => {
    void client.invalidateQueries({ queryKey: ["tasks"] });
    void client.invalidateQueries({ queryKey: ["my-tasks"] });
  });

  const load = async (params: Params) => {
    const reply = await api.get<TaskListReply>(tasksApi, { ...params, ...multiParams, mine: mine ? "1" : "" });
    setCounts(reply.counts);
    return reply;
  };

  const ask = (kind: BulkKind) => (ids: (string | number)[]) =>
    new Promise<void>((resolve, reject) => {
      settle.current = (ok) => (ok ? resolve() : reject(new Error(t("Cancelled"))));
      setBulk({ kind, ids: ids.map(Number) });
    });
  const finishBulk = (ok: boolean) => {
    setBulk(null);
    const done = settle.current;
    settle.current = null;
    done?.(ok);
  };

  const actions: BulkAction[] = [
    { label: t("Change Status"), run: ask("status") },
    { label: t("Assign To"), run: ask("assign") },
    { label: t("Move to Project"), run: ask("project") },
    {
      label: t("Delete"),
      confirm: t("Are you sure you want to delete the selected tasks? This action cannot be undone. Tasks with existing time entries will be skipped."),
      run: async (ids) => {
        const result = await api.post<BulkResult>(`${tasksApi}/bulk-delete`, { task_ids: ids.map(Number) });
        await Promise.all([
          client.invalidateQueries({ queryKey: ["tasks"] }),
          client.invalidateQueries({ queryKey: ["my-tasks"] }),
        ]);
        if (result.skipped > 0) toast(result.message || t("Some tasks were skipped"), { tone: "bad" });
      },
    },
  ];

  const filters: Filter[] = [
    { name: "priority", label: t("Priority"), options: priorities() },
    { name: "milestone_id", label: t("Milestone"), options: (options.data?.milestones ?? []).map((m) => ({ value: String(m.id), label: m.name })) },
    { name: "overdue", label: t("Overdue"), options: [{ value: "1", label: t("Overdue only") }] },
  ];
  if (mine) {
    filters.push({
      name: "task_type",
      label: t("Task Type"),
      options: [
        { value: "assigned", label: t("Assigned to me") },
        { value: "created", label: t("Created by me") },
      ],
    });
  }

  const pickTab = (id: string) => {
    setAddress((old) => {
      const next = new URLSearchParams(old);
      if (id === "mine") next.set("mine", "1");
      else {
        next.delete("mine");
        next.delete("task_type");
      }
      next.delete("page");
      return next;
    }, { replace: true });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Tasks")}
        sub={t("Manage your tasks here")}
        actions={<LinkButton to="/tasks/new" variant="primary">{t("Create Task")}</LinkButton>}
      />
      <ErrorBox error={options.error} retry={() => void options.refetch()} />
      <Grid min={10}>
        <StatTile label={t("To Do")} value={<Num value={counts.todo ?? 0} />} />
        <StatTile tone="info" label={t("In Progress")} value={<Num value={counts.in_progress ?? 0} />} />
        <StatTile tone="warn" label={t("In Review")} value={<Num value={counts.review ?? 0} />} />
        <StatTile tone="good" label={t("Completed")} value={<Num value={counts.done ?? 0} />} />
      </Grid>
      <Card>
        <Stack>
          <Tabs
            label={t("Task lists")}
            tabs={[
              { id: "all", label: t("All Tasks") },
              { id: "mine", label: t("My Tasks") },
            ]}
            value={mine ? "mine" : "all"}
            onChange={pickTab}
          />
          <div className="row table-tools" role="group" aria-label={t("Filters")}>
            <MultiFilter label={t("Status")} options={statusesFor(options.data, null)} chosen={multi("status")} onToggle={(value) => toggleMulti("status", value)} />
            <MultiFilter label={t("Project")} options={(options.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name }))} chosen={multi("project_ids")} onToggle={(value) => toggleMulti("project_ids", value)} />
            <MultiFilter label={t("Assigned To")} options={(options.data?.users ?? []).map((u) => ({ value: String(u.id), label: u.display_name }))} chosen={multi("assigned_to_ids")} onToggle={(value) => toggleMulti("assigned_to_ids", value)} />
            <MultiFilter label={t("Tags")} options={(options.data?.tags ?? []).map((tag) => ({ value: tag, label: tag }))} chosen={multi("tags")} onToggle={(value) => toggleMulti("tags", value)} />
          </div>
          <DataTable<Task>
            key={multiKey}
            id={mine ? "my-tasks" : "tasks"}
            load={load}
            filters={filters}
            rowLink={(task) => `/tasks/${task.id}`}
            actions={actions}
            exports={[{ label: t("Export"), path: `${tasksApi}/export${multiQuery ? `?${multiQuery}` : ""}` }]}
            columns={[
              { id: "name", label: t("Name"), sort: true, render: (task) => <span data-raw="">{task.name}</span> },
              { id: "project", label: t("Project"), sort: true, render: (task) => <span data-raw="">{task.project_name}</span> },
              {
                id: "tags",
                label: t("Tags"),
                render: (task) =>
                  task.tag_list.length ? (
                    <span className="row">
                      {task.tag_list.map((tag) => <span key={tag} className="chip" data-raw="">{tag}</span>)}
                    </span>
                  ) : (
                    <span className="muted">—</span>
                  ),
              },
              { id: "priority", label: t("Priority"), sort: true, render: (task) => <PriorityBadge priority={task.priority} /> },
              { id: "status", label: t("Status"), sort: true, render: (task) => <StatusBadge status={task.status} label={task.status_display} /> },
              ...(mine
                ? [{
                    id: "timer",
                    label: t("Timer"),
                    render: (task: Task) => {
                      const running = timer.data?.active ? timer.data.timer : null;
                      if (running && running.task_id === task.id) {
                        return <Button small variant="danger" onClick={() => void timerAction("/api/v1/timer/stop")}>{t("Stop Timer")}</Button>;
                      }
                      if (!running) {
                        return (
                          <Button small variant="primary" onClick={() => void timerAction("/api/v1/timer/start", { project_id: task.project_id, task_id: task.id })}>
                            {t("Start Timer")}
                          </Button>
                        );
                      }
                      return <span className="muted">—</span>;
                    },
                  }]
                : []),
              {
                id: "due_date",
                label: t("Due Date"),
                sort: true,
                end: true,
                render: (task) =>
                  task.due_date ? (
                    task.is_overdue ? (
                      <Badge tone="bad"><DateText value={task.due_date} /></Badge>
                    ) : (
                      <DateText value={task.due_date} />
                    )
                  ) : (
                    <span className="muted">—</span>
                  ),
              },
              { id: "estimated_hours", label: t("Estimated"), sort: true, end: true, render: (task) => <Hours hours={task.estimated_hours} /> },
              {
                id: "total_hours",
                label: t("Tracked"),
                sort: true,
                end: true,
                render: (task) => (task.total_hours > 0 ? <Hours hours={task.total_hours} /> : <span className="muted">—</span>),
              },
              {
                id: "progress",
                label: t("Progress"),
                end: true,
                render: (task) => <Progress value={task.progress_percentage} label={t("Progress")} />,
              },
            ]}
            empty={{
              title: t("No tasks yet"),
              text: t("Tasks help you break down projects into work. Create your first task to get started."),
              action: <LinkButton to="/tasks/new" variant="primary">{t("Create Your First Task")}</LinkButton>,
            }}
          />
        </Stack>
      </Card>
      {bulk && <BulkDialog bulk={bulk} options={options.data} onClose={finishBulk} />}
    </Stack>
  );
}
