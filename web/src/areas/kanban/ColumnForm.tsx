import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams, useSearchParams } from "react-router";
import {
  api,
  Card,
  Data,
  ErrorBox,
  Facts,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { COLUMNS_API, colorOptions, OPTIONS_API } from "./parts.tsx";
import type { Column, Options } from "./types/index.ts";

/** Old form: a key from the label, lowercase with underscores. */
function keyFromLabel(label: string): string {
  return label
    .toLowerCase()
    .replace(/[^a-z0-9\s]/g, "")
    .replace(/\s+/g, "_");
}

export default function ColumnForm() {
  const { id } = useParams();
  const editing = Boolean(id);
  const [address] = useSearchParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const options = useQuery({
    queryKey: ["kanban", "options"],
    queryFn: () => api.get<Options>(OPTIONS_API),
  });
  const column = useQuery({
    queryKey: ["kanban", "column", id],
    queryFn: () => api.get<{ column: Column }>(`${COLUMNS_API}/${id}`),
    enabled: editing,
  });
  if (options.isPending || (editing && column.isPending)) return <Loading />;
  if (options.error || column.error) {
    return (
      <ErrorBox
        error={options.error ?? column.error}
        retry={() => {
          void options.refetch();
          void column.refetch();
        }}
      />
    );
  }
  const projects = options.data.projects;
  const current = column.data?.column;
  const backTo = (projectId: number | null | undefined) =>
    `/kanban/columns${projectId ? `?project_id=${projectId}` : ""}`;
  const wanted = address.get("project_id") ?? "";

  const fields: Field[] = [];
  if (!editing) {
    fields.push({
      name: "label",
      label: t("Column Label"),
      type: "text",
      required: true,
      maxLength: 100,
      placeholder: t("e.g., In Review, Blocked, Testing"),
      help: t("The display name shown on the kanban board"),
    });
    fields.push({
      name: "key",
      label: t("Column Key"),
      type: "text",
      maxLength: 50,
      placeholder: t("e.g., in_review, blocked, testing"),
      help: t("Unique identifier (lowercase, no spaces, use underscores). Auto-generated from label if empty."),
    });
    fields.push({
      name: "project_id",
      label: t("Project"),
      type: "choice",
      placeholder: t("Global (for all projects)"),
      options: [
        { value: "", label: t("Global (for all projects)") },
        ...projects.map((p) => ({ value: String(p.id), label: p.name })),
      ],
      help: t("Select a project to create project-specific columns, or leave as Global for all projects"),
    });
  } else {
    fields.push({
      name: "label",
      label: t("Column Label"),
      type: "text",
      required: true,
      maxLength: 100,
      help: t("The display name shown on the kanban board"),
    });
  }
  fields.push(
    {
      name: "icon",
      label: t("Icon Class"),
      type: "text",
      maxLength: 100,
      placeholder: t("fas fa-circle"),
      help: t("Font Awesome icon class, like fas fa-circle"),
    },
    {
      name: "color",
      label: t("Color"),
      type: "choice",
      options: colorOptions(),
      help: t("Style of the column on the board"),
    },
    {
      name: "wip_limit",
      label: t("WIP Limit"),
      type: "number",
      placeholder: t("No limit"),
      help: t(
        "Maximum number of tasks allowed in this column. Leave blank for no limit; the board flags the column when it is over.",
      ),
    },
    {
      name: "is_complete_state",
      label: t("Mark as Complete State"),
      type: "switch",
      help: t("Tasks moved to this column will be marked as completed"),
    },
  );
  if (editing) {
    fields.push({
      name: "is_active",
      label: t("Active"),
      type: "switch",
      help: t("Inactive columns are hidden from the kanban board"),
    });
  }

  const values: Values = current
    ? {
        label: current.label,
        icon: current.icon,
        color: current.color,
        wip_limit: current.wip_limit ?? "",
        is_complete_state: current.is_complete_state,
        is_active: current.is_active,
      }
    : {
        label: "",
        key: "",
        project_id: projects.some((p) => String(p.id) === wanted) ? wanted : "",
        icon: "fas fa-circle",
        color: "secondary",
        wip_limit: "",
        is_complete_state: false,
      };

  const save = async (form: Values) => {
    const wip =
      form.wip_limit === null || form.wip_limit === "" || form.wip_limit === undefined
        ? null
        : Number(form.wip_limit);
    if (editing && current) {
      await api.patch(`${COLUMNS_API}/${current.id}`, {
        label: form.label,
        icon: form.icon,
        color: form.color,
        wip_limit: wip,
        is_complete_state: Boolean(form.is_complete_state),
        is_active: Boolean(form.is_active),
      });
      await client.invalidateQueries({ queryKey: ["kanban"] });
      toast(t("Column updated successfully"));
      await navigate(backTo(current.project_id));
    } else {
      const key = String(form.key ?? "").trim() || keyFromLabel(String(form.label ?? ""));
      const projectId = form.project_id ? Number(form.project_id) : null;
      await api.post(COLUMNS_API, {
        label: form.label,
        key,
        project_id: projectId,
        icon: form.icon || "fas fa-circle",
        color: form.color || "secondary",
        wip_limit: wip,
        is_complete_state: Boolean(form.is_complete_state),
      });
      await client.invalidateQueries({ queryKey: ["kanban"] });
      toast(t("Column created successfully"));
      await navigate(backTo(projectId));
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Kanban Column") : t("Create Kanban Column")}
        sub={editing ? t("Modify column settings") : t("Add a new column to your kanban board")}
        back={{
          to: editing ? backTo(current?.project_id) : backTo(wanted ? Number(wanted) : null),
          label: t("Manage Kanban Columns"),
        }}
      />
      <Card>
        <Stack>
          {editing && current && (
            <Facts
              items={[
                [
                  t("Column Key"),
                  <>
                    <Data>{current.key}</Data>{" "}
                    <span className="muted">{t("The key cannot be changed after creation")}</span>
                  </>,
                ],
                [
                  t("Scope"),
                  current.project_id === null
                    ? t("This is a global column (for all projects)")
                    : t("This is a project-specific column"),
                ],
              ]}
            />
          )}
          <Form
            fields={fields}
            values={values}
            submitLabel={editing ? t("Save Changes") : t("Create Column")}
            onCancel={() =>
              void navigate(editing ? backTo(current?.project_id) : backTo(wanted ? Number(wanted) : null))
            }
            onSubmit={save}
          />
          {editing && current?.is_system && (
            <p className="muted">
              {t("This is a system column. You can customize its appearance but cannot delete it.")}
            </p>
          )}
        </Stack>
      </Card>
      {!editing && (
        <Card>
          <p className="muted">
            {t("The column will be added at the end of the board. You can reorder columns later from the management page.")}
          </p>
        </Card>
      )}
    </Stack>
  );
}
