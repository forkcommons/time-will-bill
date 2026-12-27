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
import { actionTypes, triggerTypes, WORKFLOWS } from "./parts.tsx";
import type { Rule } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

const EXAMPLE_ACTIONS = [
  { type: "send_notification", title: "Workflow triggered", message: "A workflow rule was triggered." },
];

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

function WorkflowEditor({ rule }: { rule: Rule | undefined }) {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const editing = rule !== undefined;
  const [conditionsText, setConditionsText] = useState(() =>
    JSON.stringify(rule?.trigger_conditions ?? [], null, 2),
  );
  const [actionsText, setActionsText] = useState(() =>
    JSON.stringify(rule?.actions ?? EXAMPLE_ACTIONS, null, 2),
  );
  const [conditionError, setConditionError] = useState("");
  const [actionError, setActionError] = useState("");

  const fields: Field[] = [
    {
      name: "name",
      label: t("Name"),
      type: "text",
      required: true,
      maxLength: 200,
      placeholder: t("For example, Notify on task completion"),
    },
    { name: "description", label: t("Description"), type: "textarea", placeholder: t("Optional description") },
    { name: "trigger_type", label: t("Trigger"), type: "choice", required: true, options: triggerTypes() },
    {
      name: "priority",
      label: t("Priority"),
      type: "number",
      help: t("Higher priority rules run first"),
    },
    { name: "enabled", label: t("Enabled"), type: "switch" },
  ];

  const values: Values = rule
    ? {
        name: rule.name,
        description: rule.description ?? "",
        trigger_type: rule.trigger_type,
        priority: String(rule.priority),
        enabled: rule.enabled,
      }
    : {
        name: "",
        description: "",
        trigger_type: "task_status_change",
        priority: "0",
        enabled: true,
      };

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
    const payload = {
      name: input.name,
      description: description === "" ? null : description,
      trigger_type: input.trigger_type,
      trigger_conditions,
      actions,
      enabled: Boolean(input.enabled),
      priority: Number(input.priority) || 0,
    };
    if (editing && rule) {
      await api.put(`${WORKFLOWS}/${rule.id}`, payload);
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(t("Workflow updated successfully"));
      await navigate(`/workflows/${rule.id}`);
    } else {
      const reply = await api.post<{ workflow: Rule }>(WORKFLOWS, payload);
      await client.invalidateQueries({ queryKey: ["workflows"] });
      toast(t("Workflow created successfully"));
      await navigate(`/workflows/${reply.workflow.id}`);
    }
  };

  return (
    <Stack gap="large">
      <PageHead
        title={editing ? t("Edit Workflow") : t("Create Workflow")}
        back={
          editing && rule
            ? { to: `/workflows/${rule.id}`, label: t("Workflow Details") }
            : { to: "/workflows", label: t("Workflows") }
        }
      />
      <Card>
        <Form
          fields={fields}
          values={values}
          submitLabel={editing ? t("Save") : t("Create Workflow")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(editing && rule ? `/workflows/${rule.id}` : "/workflows")}
          onSubmit={save}
        >
          <div className="field">
            <label htmlFor="workflow-conditions">{t("Trigger Conditions (JSON)")}</label>
            <textarea
              id="workflow-conditions"
              data-raw=""
              rows={4}
              value={conditionsText}
              aria-describedby="workflow-conditions-help"
              onChange={(event) => {
                setConditionsText(event.target.value);
                setConditionError("");
              }}
            />
            <p className="help" id="workflow-conditions-help">
              {t("Leave empty [] to run on every matching trigger")}
            </p>
            {conditionError && <p className="field-error">{conditionError}</p>}
          </div>
          <div className="field">
            <label htmlFor="workflow-actions">{t("Actions (JSON)")}</label>
            <textarea
              id="workflow-actions"
              data-raw=""
              rows={8}
              required
              value={actionsText}
              aria-describedby="workflow-actions-help"
              onChange={(event) => {
                setActionsText(event.target.value);
                setActionError("");
              }}
            />
            <p className="help" id="workflow-actions-help">
              {t("Available action types: {types}", { types: actionTypes().map((a) => a.value).join(", ") })}
            </p>
            {actionError && <p className="field-error">{actionError}</p>}
          </div>
        </Form>
      </Card>
    </Stack>
  );
}

export default function WorkflowForm() {
  const { id } = useParams();
  const editing = id !== undefined;
  const query = useQuery({
    queryKey: ["workflows", "one", id],
    enabled: editing,
    queryFn: () => api.get<{ workflow: Rule }>(`${WORKFLOWS}/${encodeURIComponent(id ?? "")}`),
  });
  if (editing) {
    if (!query.data?.workflow) {
      return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
    }
    return <WorkflowEditor key={query.data.workflow.id} rule={query.data.workflow} />;
  }
  return <WorkflowEditor key="new" rule={undefined} />;
}
