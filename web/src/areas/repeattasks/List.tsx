import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  ConfirmDelete,
  DataTable,
  DateText,
  LinkButton,
  Menu,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
  type Params,
} from "../../kit";
import { API, repeatLabel, statusOptions } from "./parts.tsx";
import type { Options, Page, RecurringTask } from "./types/index.ts";

export default function RecurringTaskList() {
  const client = useQueryClient();
  const toast = useToast();
  const [deleting, setDeleting] = useState<RecurringTask | null>(null);
  const options = useQuery({
    queryKey: ["recurring_tasks", "options"],
    queryFn: () => api.get<Options>(`${API}/options`),
  });
  useLive("recurring_task.", () =>
    void client.invalidateQueries({ queryKey: ["recurring_tasks"] }),
  );

  const refresh = () => client.invalidateQueries({ queryKey: ["recurring_tasks"] });

  const toggle = async (task: RecurringTask) => {
    try {
      await api.post(`${API}/${task.id}/toggle`, {});
      await refresh();
      toast(task.is_active ? t("Recurring task deactivated") : t("Recurring task activated"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const runNow = async (task: RecurringTask) => {
    try {
      await api.post(`${API}/${task.id}/run-now`, {});
      await refresh();
      toast(t("Task created successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${API}/${deleting.id}`);
    await refresh();
    toast(t("Recurring task deleted"));
  };

  const load = (params: Params) =>
    api.get<Page<RecurringTask>>(API, {
      ...params,
      active_only: params.status ? undefined : "false",
      sort: params.sort || "next_run_date",
    });

  return (
    <Stack gap="large">
      <PageHead
        title={t("Recurring Tasks")}
        sub={t("Automated task creation templates")}
        actions={
          <LinkButton to="/recurring-tasks/new" variant="primary">
            {t("Create Recurring Task")}
          </LinkButton>
        }
      />
      <DataTable<RecurringTask>
        id="recurring_tasks"
        load={load}
        filters={[
          { name: "status", label: t("Status"), options: statusOptions() },
          {
            name: "project_id",
            label: t("Project"),
            options: (options.data?.projects ?? []).map((p) => ({
              value: String(p.id),
              label: p.name,
            })),
          },
        ]}
        rowLink={(task) => `/recurring-tasks/${task.id}`}
        columns={[
          {
            id: "is_active",
            label: t("Active"),
            render: (task) => (
              <Badge tone={task.is_active ? "good" : "neutral"}>
                {task.is_active ? t("Active") : t("Inactive")}
              </Badge>
            ),
          },
          {
            id: "name",
            label: t("Name"),
            sort: true,
            render: (task) => (
              <span>
                {task.name}
                {task.description && (
                  <span className="muted" data-raw="">
                    {" "}
                    ·{" "}
                    {task.description.length > 50
                      ? `${task.description.slice(0, 50)}…`
                      : task.description}
                  </span>
                )}
              </span>
            ),
          },
          {
            id: "project",
            label: t("Project"),
            render: (task) => task.project_name ?? t("No project"),
          },
          {
            id: "frequency",
            label: t("Frequency"),
            render: (task) => repeatLabel(task),
          },
          {
            id: "next_run_date",
            label: t("Next Run"),
            sort: true,
            render: (task) => <DateText value={task.next_run_date} />,
          },
          {
            id: "last_created_at",
            label: t("Last Run"),
            render: (task) =>
              task.last_created_at ? <DateText value={task.last_created_at} /> : t("Never"),
          },
          {
            id: "actions",
            label: t("Actions"),
            render: (task) => (
              <Menu
                label={t("Actions")}
                button={<span aria-hidden="true">⋯</span>}
                items={[
                  ...(task.is_active
                    ? [{ label: t("Run now"), onSelect: () => void runNow(task) }]
                    : []),
                  {
                    label: task.is_active ? t("Deactivate") : t("Activate"),
                    onSelect: () => void toggle(task),
                  },
                  { label: t("Edit"), to: `/recurring-tasks/${task.id}/edit` },
                  { label: t("Delete"), danger: true, onSelect: () => setDeleting(task) },
                ]}
              />
            ),
          },
        ]}
        empty={{
          title: t("No recurring tasks"),
          text: t("Create recurring task templates to automatically generate tasks on a schedule."),
          action: (
            <LinkButton to="/recurring-tasks/new" variant="primary">
              {t("Create Recurring Task")}
            </LinkButton>
          ),
        }}
      />
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Recurring Task")}
        lost={t('The template "{name}" will be deleted. Tasks it already made stay.', {
          name: deleting?.name ?? "",
        })}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
