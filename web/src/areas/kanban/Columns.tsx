import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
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
  LinkButton,
  Loading,
  PageHead,
  Row,
  SortableList,
  Stack,
  t,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import { COLUMNS_API, colorLabel, colorTone, OPTIONS_API, TEMPLATES_API } from "./parts.tsx";
import type { Column, Options, Template } from "./types/index.ts";

export default function KanbanColumns() {
  const client = useQueryClient();
  const toast = useToast();
  const [address, setAddress] = useSearchParams();
  const projectId = address.get("project_id") ?? "";
  const [deleting, setDeleting] = useState<Column | null>(null);
  const [saving, setSaving] = useState(false);
  const [applyId, setApplyId] = useState("");
  const [replace, setReplace] = useState(false);

  const options = useQuery({
    queryKey: ["kanban", "options"],
    queryFn: () => api.get<Options>(OPTIONS_API),
  });
  const columns = useQuery({
    queryKey: ["kanban", "columns", projectId],
    queryFn: () =>
      api.get<{ columns: Column[] }>(COLUMNS_API, {
        project_id: projectId ? Number(projectId) : undefined,
      }),
  });
  const templates = useQuery({
    queryKey: ["kanban", "templates"],
    queryFn: () => api.get<{ templates: Template[] }>(TEMPLATES_API),
  });
  const refresh = () => client.invalidateQueries({ queryKey: ["kanban"] });
  useLive("kanban_columns_updated", () => void refresh());

  if (columns.isPending || options.isPending || templates.isPending) return <Loading />;
  if (columns.error || options.error || templates.error) {
    return (
      <ErrorBox
        error={columns.error ?? options.error ?? templates.error}
        retry={() => {
          void columns.refetch();
          void options.refetch();
          void templates.refetch();
        }}
      />
    );
  }
  const list = columns.data.columns;
  const projectIdNumber = projectId ? Number(projectId) : null;
  const newColumnLink = `/kanban/columns/new${projectId ? `?project_id=${projectId}` : ""}`;

  const reorder = async (ids: string[]) => {
    try {
      await api.post(`${COLUMNS_API}/reorder`, {
        column_ids: ids.map(Number),
        project_id: projectIdNumber,
      });
      await refresh();
      toast(t("Columns reordered successfully"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const toggle = async (column: Column) => {
    try {
      await api.post(`${COLUMNS_API}/${column.id}/toggle`, {});
      await refresh();
      toast(column.is_active ? t("Column deactivated") : t("Column activated"));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  const remove = async () => {
    if (!deleting) return;
    await api.del(`${COLUMNS_API}/${deleting.id}`);
    await refresh();
    toast(t("Column deleted successfully"));
  };

  const saveTemplate = async (values: Values) => {
    const reply = await api.post<{ message: string }>(TEMPLATES_API, {
      name: values.name,
      description: values.description || null,
      project_id: projectIdNumber,
    });
    await refresh();
    setSaving(false);
    toast(reply.message);
  };

  const apply = async () => {
    if (!applyId) {
      toast(t("Please choose a template to apply."), { tone: "bad" });
      return;
    }
    try {
      const reply = await api.post<{ created: number; message: string }>(
        `${TEMPLATES_API}/${applyId}/apply`,
        { project_id: projectIdNumber, replace },
      );
      await refresh();
      toast(reply.message);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Manage Kanban Columns")}
        sub={t("Customize your kanban board columns and task states")}
        actions={
          <>
            <LinkButton to="/kanban/templates">{t("Board Templates")}</LinkButton>
            <LinkButton to={newColumnLink} variant="primary">
              {t("Add Column")}
            </LinkButton>
          </>
        }
      />
      <Card>
        <Row>
          <label className="filter">
            <span>{t("Project")}</span>
            <select
              value={projectId}
              onChange={(e) => {
                const next = new URLSearchParams(address);
                if (e.target.value) next.set("project_id", e.target.value);
                else next.delete("project_id");
                setAddress(next, { replace: true });
              }}
            >
              <option value="">{t("Global Columns")}</option>
              {options.data.projects.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
          </label>
        </Row>
      </Card>
      <Card title={t("Board Templates")}>
        <Stack>
          <p className="muted">
            {t("Save this column layout as a reusable template, or apply an existing one to this board.")}
          </p>
          <Row>
            {templates.data.templates.length > 0 && (
              <>
                <label className="filter">
                  <span>{t("Apply template")}</span>
                  <select value={applyId} onChange={(e) => setApplyId(e.target.value)}>
                    <option value="">{t("Choose a template")}</option>
                    {templates.data.templates.map((template) => (
                      <option key={template.id} value={template.id}>
                        {template.name} ({template.column_count})
                      </option>
                    ))}
                  </select>
                </label>
                <label className="check">
                  <input
                    type="checkbox"
                    checked={replace}
                    onChange={(e) => setReplace(e.target.checked)}
                  />
                  <span>{t("Replace existing columns")}</span>
                </label>
                <Button onClick={() => void apply()}>{t("Apply")}</Button>
              </>
            )}
            <Button onClick={() => setSaving(true)}>{t("Save as Template")}</Button>
          </Row>
        </Stack>
      </Card>
      <Card title={t("Columns")}>
        {list.length === 0 ? (
          <EmptyState
            title={t("No kanban columns found")}
            text={t("Create your first column to get started.")}
          >
            <LinkButton to={newColumnLink} variant="primary">
              {t("Add Column")}
            </LinkButton>
          </EmptyState>
        ) : (
          <SortableList<Column>
            items={list}
            id={(c) => String(c.id)}
            name={(c) => c.label}
            label={t("Kanban columns")}
            onReorder={(ids) => void reorder(ids)}
            render={(column) => (
              <Stack gap="small">
                <Row between>
                  <Row>
                    <strong>
                      <Data>{column.label}</Data>
                    </strong>
                    <Badge tone={colorTone(column.color)}>{colorLabel(column.color)}</Badge>
                    <Badge tone={column.is_active ? "good" : "neutral"}>
                      {column.is_active ? t("Active") : t("Inactive")}
                    </Badge>
                    <Badge tone={column.is_system ? "info" : "neutral"}>
                      {column.is_system ? t("System") : t("Custom")}
                    </Badge>
                    {column.is_complete_state && <Badge tone="good">{t("Complete")}</Badge>}
                    {column.wip_limit !== null && (
                      <Badge tone="warn">
                        {t("WIP limit: {count}", { count: column.wip_limit })}
                      </Badge>
                    )}
                  </Row>
                  <Row>
                    <LinkButton small to={`/kanban/columns/${column.id}/edit`}>
                      {t("Edit")}
                    </LinkButton>
                    <Button small onClick={() => void toggle(column)}>
                      {column.is_active ? t("Deactivate") : t("Activate")}
                    </Button>
                    {!column.is_system && (
                      <Button small variant="danger" onClick={() => setDeleting(column)}>
                        {t("Delete")}
                      </Button>
                    )}
                  </Row>
                </Row>
                <span className="muted">
                  <Data>{column.key}</Data> · <Data>{column.icon}</Data>
                </span>
              </Stack>
            )}
          />
        )}
      </Card>
      <Card title={t("Tips")}>
        <ul>
          <li>{t("Drag the handle, or use the arrow keys, to reorder columns")}</li>
          <li>{t("System columns cannot be deleted, but they can be changed")}</li>
          <li>{t('Columns marked as "Complete" mark tasks as completed when moved there')}</li>
          <li>{t("Inactive columns are hidden from the board, but tasks with that status stay accessible")}</li>
        </ul>
      </Card>
      <Dialog
        open={saving}
        title={t("Save Board Template")}
        onClose={() => setSaving(false)}
      >
        <Stack>
          <p className="muted">
            {t("Captures the current {count} column(s) so you can re-apply this layout to other boards.", {
              count: list.length,
            })}
          </p>
          <Form
            fields={[
              {
                name: "name",
                label: t("Template name"),
                type: "text",
                required: true,
                maxLength: 100,
                placeholder: t("e.g. Standard Delivery Board"),
              },
              {
                name: "description",
                label: t("Description"),
                type: "text",
                maxLength: 255,
                placeholder: t("Optional"),
              },
            ]}
            submitLabel={t("Save Template")}
            cancelLabel={t("Cancel")}
            onCancel={() => setSaving(false)}
            onSubmit={saveTemplate}
          />
        </Stack>
      </Dialog>
      <ConfirmDelete
        open={deleting !== null}
        title={t("Delete Kanban Column")}
        lost={t(
          'The column "{label}" will be deleted. Tasks with this status stay accessible, but the column will no longer appear on the board.',
          { label: deleting?.label ?? "" },
        )}
        label={t("Delete Column")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
