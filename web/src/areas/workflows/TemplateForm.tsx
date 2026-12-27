import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  ApiError,
  Card,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { actionTypes, triggerTypes, V1 } from "./parts.tsx";
import type { Template } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

function parseList(value: string, field: "trigger_conditions" | "actions"): JsonValue {
  const text = value.trim();
  if (!text) return [];
  let parsed: JsonValue;
  try {
    parsed = JSON.parse(text) as JsonValue;
  } catch {
    throw new ApiError(422, t("Some entries are not right. Please check them."), "", {
      [field]: t("Enter valid JSON."),
    });
  }
  if (Array.isArray(parsed)) return parsed;
  if (parsed === null || parsed === false || parsed === "") return [];
  if (typeof parsed === "object") return [parsed];
  throw new ApiError(422, t("Some entries are not right. Please check them."), "", {
    [field]: t("Enter a list, like an array with square brackets."),
  });
}

function TemplateEditor({ template }: { template: Template | undefined }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editing = template !== undefined;
  const [conditionsText, setConditionsText] = useState(() =>
    JSON.stringify(template?.trigger_conditions ?? [], null, 2),
  );
  const [actionsText, setActionsText] = useState(() =>
    JSON.stringify(
      template?.actions ?? [{ type: "send_notification", title: "Workflow triggered", message: "A rule was triggered." }],
      null,
      2,
    ),
  );
  const [conditionError, setConditionError] = useState("");
  const [actionError, setActionError] = useState("");
  const fields: Field[] = [
    { name: "category", label: t("Category"), type: "text", placeholder: t("For example, Notifications") },
    { name: "tags", label: t("Tags"), type: "text", placeholder: t("comma, separated"), help: t("Comma separated") },
    { name: "is_public", label: t("Public template (visible to all users)"), type: "switch" },
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Optional description") },
    { name: "trigger_type", label: t("Trigger"), type: "choice", required: true, options: triggerTypes() },
  ];
  const tags = Array.isArray(template?.tags) ? template.tags.map((tag) => String(tag)).join(", ") : "";
  const values: Values = template
    ? {
        category: template.category ?? "",
        tags,
        is_public: template.is_public,
        name: template.name,
        description: template.description ?? "",
        trigger_type: template.trigger_type,
      }
    : { category: "", tags: "", is_public: true, name: "", description: "", trigger_type: "task_status_change" };
  const save = async (input: Values) => {
    setConditionError("");
    setActionError("");
    let trigger_conditions: JsonValue;
    let actions: JsonValue;
    try {
      trigger_conditions = parseList(conditionsText, "trigger_conditions");
    } catch (error) {
      setConditionError(error instanceof ApiError ? (error.fields.trigger_conditions ?? error.message) : String(error));
      throw error;
    }
    try {
      actions = parseList(actionsText, "actions");
    } catch (error) {
      setActionError(error instanceof ApiError ? (error.fields.actions ?? error.message) : String(error));
      throw error;
    }
    const description = String(input.description ?? "").trim();
    const category = String(input.category ?? "").trim();
    const payload = {
      category: category === "" ? null : category,
      tags: String(input.tags ?? "").split(",").map((tag) => tag.trim()).filter(Boolean),
      is_public: Boolean(input.is_public),
      name: input.name,
      description: description === "" ? null : description,
      trigger_type: input.trigger_type,
      trigger_conditions,
      actions,
    };
    if (editing && template) {
      await api.put(`${V1}/templates/${template.id}`, payload);
      await client.invalidateQueries({ queryKey: ["workflows", "templates"] });
      toast(t("Workflow template updated"));
    } else {
      await api.post(`${V1}/templates`, payload);
      await client.invalidateQueries({ queryKey: ["workflows", "templates"] });
      toast(t("Workflow template created"));
    }
    await navigate("/workflows/templates");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Workflow Template") : t("New Workflow Template")}
        back={{ to: "/workflows/templates", label: t("Workflow Templates") }}
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={editing ? t("Save Template") : t("Create Template")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/workflows/templates")}
          onSubmit={save}
        >
          <div className="field">
            <label htmlFor="template-conditions">{t("Trigger Conditions (JSON)")}</label>
            <textarea
              id="template-conditions"
              data-raw=""
              rows={4}
              value={conditionsText}
              aria-describedby="template-conditions-help"
              onChange={(event) => {
                setConditionsText(event.target.value);
                setConditionError("");
              }}
            />
            <p className="help" id="template-conditions-help">
              {t("Leave empty [] to run on every matching trigger")}
            </p>
            {conditionError && <p className="field-error">{conditionError}</p>}
          </div>
          <div className="field">
            <label htmlFor="template-actions">{t("Actions (JSON)")}</label>
            <textarea
              id="template-actions"
              data-raw=""
              rows={8}
              required
              value={actionsText}
              aria-describedby="template-actions-help"
              onChange={(event) => {
                setActionsText(event.target.value);
                setActionError("");
              }}
            />
            <p className="help" id="template-actions-help">
              {t("Available action types: {types}", { types: actionTypes().map((a) => a.value).join(", ") })}
            </p>
            {actionError && <p className="field-error">{actionError}</p>}
          </div>
        </Form>
      </Card>
    </Stack>
  );
}

export default function WorkflowTemplateForm() {
  const { id } = useParams();
  const editing = id !== undefined;
  const query = useQuery({
    queryKey: ["workflows", "template", id],
    enabled: editing,
    queryFn: () => api.get<{ template: Template }>(`${V1}/templates/${encodeURIComponent(id ?? "")}`),
  });
  if (editing) {
    if (!query.data?.template) {
      return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
    }
    return <TemplateEditor key={query.data.template.id} template={query.data.template} />;
  }
  return <TemplateEditor key="new" template={undefined} />;
}
