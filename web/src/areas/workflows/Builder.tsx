import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  Dialog,
  ErrorBox,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useToast,
} from "../../kit";
import { actionLabel, asObjects, triggerLabel, triggerTypes, V1, WORKFLOWS } from "./parts.tsx";
import {
  ActionEditor,
  actionPlain,
  ConditionRowEditor,
  conditionPlain,
  RuleTry,
  ruleProblems,
  ruleSentence,
} from "./RuleEditor.tsx";
import type { Rule } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

interface Position {
  x: number;
  y: number;
}

const NODE_W = 208;
const GAP_X = 220;
const GAP_Y = 120;

export default function WorkflowBuilder() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["workflows", "one", id],
    queryFn: () => api.get<{ workflow: Rule }>(`${WORKFLOWS}/${encodeURIComponent(id)}`),
  });
  const rule = query.data?.workflow;
  const [triggerType, setTriggerType] = useState("");
  const [conditions, setConditions] = useState<Record<string, JsonValue>[]>([]);
  const [actions, setActions] = useState<Record<string, JsonValue>[]>([]);
  const [positions, setPositions] = useState<Record<string, Position>>({});
  const [addingCondition, setAddingCondition] = useState(false);
  const [draftCondition, setDraftCondition] = useState<JsonValue>({ field: "", operator: "==", value: "" });
  const [editingCondition, setEditingCondition] = useState<number | null>(null);
  const [editingAction, setEditingAction] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState<{ ok: boolean; text: string } | null>(null);
  const [loadError, setLoadError] = useState<unknown>(null);
  const drag = useRef<{ id: string; startX: number; startY: number; origX: number; origY: number } | null>(null);
  const loaded = useRef(false);

  useEffect(() => {
    if (!rule || loaded.current) return;
    loaded.current = true;
    setTriggerType(rule.trigger_type);
    setConditions(asObjects(rule.trigger_conditions));
    setActions(asObjects(rule.actions));
  }, [rule]);

  const ensurePositions = (base: Record<string, Position> = positions): Record<string, Position> => {
    const ids: string[] = [];
    if (triggerType) ids.push("trigger");
    conditions.forEach((_, index) => ids.push(`cond-${index}`));
    actions.forEach((_, index) => ids.push(`act-${index}`));
    const next = { ...base };
    ids.forEach((nodeId, index) => {
      if (!next[nodeId]) {
        next[nodeId] = { x: 40 + (index % 3) * GAP_X, y: 40 + Math.floor(index / 3) * GAP_Y };
      }
    });
    return next;
  };

  const removeNode = (nodeId: string) => {
    if (nodeId === "trigger") {
      setTriggerType("");
    } else if (nodeId.startsWith("cond-")) {
      setConditions((list) => list.filter((_, index) => index !== Number(nodeId.split("-")[1])));
    } else if (nodeId.startsWith("act-")) {
      setActions((list) => list.filter((_, index) => index !== Number(nodeId.split("-")[1])));
    }
    setPositions((old) => {
      const next = { ...old };
      delete next[nodeId];
      return next;
    });
  };

  const startDrag = (event: ReactPointerEvent<HTMLDivElement>, nodeId: string) => {
    if ((event.target as HTMLElement).closest("button")) return;
    const merged = ensurePositions();
    const origin = merged[nodeId] ?? { x: 40, y: 40 };
    drag.current = {
      id: nodeId,
      startX: event.clientX,
      startY: event.clientY,
      origX: origin.x,
      origY: origin.y,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  };
  const moveDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    const current = drag.current;
    if (!current) return;
    const next = {
      x: Math.max(0, current.origX + (event.clientX - current.startX)),
      y: Math.max(0, current.origY + (event.clientY - current.startY)),
    };
    setPositions((old) => ({ ...old, [current.id]: next }));
  };
  const endDrag = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (drag.current) {
      event.currentTarget.releasePointerCapture(event.pointerId);
      drag.current = null;
    }
  };

  const save = async () => {
    const problems = ruleProblems(triggerType, conditions, actions);
    if (problems.length) {
      setStatus({ ok: false, text: problems.join(" ") });
      return;
    }
    setSaving(true);
    setStatus(null);
    try {
      await api.post(`${V1}/${id}/builder`, {
        trigger_type: triggerType,
        trigger_conditions: conditions,
        actions,
      });
      setStatus({ ok: true, text: t("Saved successfully") });
      toast(t("Workflow saved"));
      await client.invalidateQueries({ queryKey: ["workflows"] });
    } catch (error) {
      setLoadError(error);
      setStatus({ ok: false, text: t("Save failed") });
    } finally {
      setSaving(false);
    }
  };

  if (!rule) {
    return query.error ? <ErrorBox error={query.error} retry={() => void query.refetch()} /> : <Loading />;
  }

  const merged = ensurePositions();
  const chain: string[] = [];
  if (triggerType) chain.push("trigger");
  conditions.forEach((_, index) => chain.push(`cond-${index}`));
  actions.forEach((_, index) => chain.push(`act-${index}`));
  const maxY = Math.max(40, ...chain.map((nodeId) => merged[nodeId]?.y ?? 40));
  const canvasHeight = maxY + 200;
  const conditionList: JsonValue[] = conditions;
  const actionList: JsonValue[] = actions;

  const node = (
    nodeId: string,
    kind: "trigger" | "condition" | "action",
    title: string,
    subtitle: string,
    onEdit?: () => void,
  ) => {
    const pos = merged[nodeId] ?? { x: 40, y: 40 };
    const kindLabel = kind === "trigger" ? t("Trigger") : kind === "condition" ? t("Condition") : t("Action");
    return (
      <div
        key={nodeId}
        className="card"
        style={{
          position: "absolute",
          left: pos.x,
          top: pos.y,
          width: NODE_W,
          boxSizing: "border-box",
          padding: "0.6rem 0.75rem",
          cursor: "grab",
          touchAction: "none",
          userSelect: "none",
        }}
        onPointerDown={(event) => startDrag(event, nodeId)}
        onPointerMove={moveDrag}
        onPointerUp={endDrag}
        onPointerCancel={endDrag}
      >
        <div className="row between">
          <Badge tone={kind === "trigger" ? "warn" : kind === "condition" ? "info" : "good"}>{kindLabel}</Badge>
          <button type="button" className="icon-btn" aria-label={t("Remove node")} onClick={() => removeNode(nodeId)}>
            ×
          </button>
        </div>
        <div style={{ marginTop: "0.35rem" }} data-raw="">
          {title}
        </div>
        {subtitle && (
          <div className="muted" style={{ overflowWrap: "anywhere" }}>
            {subtitle}
          </div>
        )}
        {onEdit && (
          <div style={{ marginTop: "0.3rem" }}>
            <button type="button" className="link-btn" onClick={onEdit}>
              {t("Edit")}
            </button>
          </div>
        )}
      </div>
    );
  };

  const draftIsObject = (value: JsonValue): value is Record<string, JsonValue> =>
    typeof value === "object" && value !== null && !Array.isArray(value);

  const addCondition = () => {
    if (!draftIsObject(draftCondition) || typeof draftCondition.field !== "string" || !draftCondition.field.trim()) {
      setStatus({ ok: false, text: t("Choose a field and a comparison.") });
      return;
    }
    setConditions((list) => [...list, draftCondition]);
    setStatus(null);
    setAddingCondition(false);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Visual Builder")}
        sub={<Data>{rule.name}</Data>}
        back={{ to: `/workflows/${id}`, label: t("Workflow Details") }}
        actions={
          <>
            <LinkButton to={`/workflows/${id}/edit`}>{t("Form Editor")}</LinkButton>
            <LinkButton to={`/workflows/${id}`}>{t("View")}</LinkButton>
            <Button variant="primary" onClick={() => void save()} disabled={saving}>
              {saving ? t("Saving…") : t("Save")}
            </Button>
          </>
        }
      />
      <Card title={t("What this step will do")}>
        <Stack gap="small">
          <p>{ruleSentence(triggerType, conditionList, actionList)}</p>
          <RuleTry trigger={triggerType} conditions={conditionList} actions={actionList} />
        </Stack>
      </Card>
      <div className="grid" style={{ alignItems: "start" }}>
        <Card title={t("Trigger")}>
          <Stack gap="small">
            {triggerTypes().map((option) => (
              <Button key={option.value} small variant={triggerType === option.value ? "primary" : "plain"} onClick={() => setTriggerType(String(option.value))}>
                {option.label}
              </Button>
            ))}
          </Stack>
        </Card>
        <Card title={t("Actions")}>
          <Stack gap="small">
            <select
              aria-label={t("Add an action")}
              value=""
              onChange={(event) => {
                if (!event.target.value) return;
                setActions((list) => [...list, { type: event.target.value }]);
                setStatus(null);
              }}
            >
              <option value="">{t("Add an action")}</option>
              {[
                "log_time",
                "send_notification",
                "update_status",
                "assign_task",
                "create_task",
                "update_project",
                "send_email",
                "webhook",
              ].map((value) => (
                <option key={value} value={value}>
                  {actionLabel(value) ?? value}
                </option>
              ))}
            </select>
            <Button small onClick={() => { setDraftCondition({ field: "", operator: "==", value: "" }); setAddingCondition(true); }}>
              {t("Add Condition")}
            </Button>
          </Stack>
        </Card>
      </div>
      <Card title={t("Canvas")}>
        <p className="muted">{t("Click a trigger, then add conditions and actions. Drag nodes to rearrange.")}</p>
        <div style={{ overflow: "auto", border: "1px solid var(--line)", borderRadius: "var(--radius)" }}>
          <div style={{ position: "relative", width: 720, height: canvasHeight, minWidth: 720 }}>
            <svg
              aria-hidden="true"
              style={{ position: "absolute", inset: 0, width: "100%", height: "100%", pointerEvents: "none" }}
              viewBox={`0 0 720 ${canvasHeight}`}
            >
              <defs>
                <marker id="wb-arrow" markerWidth="8" markerHeight="8" refX="6" refY="3" orient="auto">
                  <path d="M0,0 L6,3 L0,6 Z" fill="var(--muted)" />
                </marker>
              </defs>
              {chain.slice(0, -1).map((from, index) => {
                const a = merged[from] ?? { x: 40, y: 40 };
                const b = merged[chain[index + 1]!] ?? { x: 40, y: 40 };
                const x1 = a.x + NODE_W / 2;
                const y1 = a.y + 52;
                const x2 = b.x + NODE_W / 2;
                const y2 = b.y + 20;
                const midY = (y1 + y2) / 2;
                return (
                  <path
                    key={`${from}-${index}`}
                    d={`M${x1} ${y1} C${x1} ${midY} ${x2} ${midY} ${x2} ${y2}`}
                    stroke="var(--muted)"
                    strokeWidth="2"
                    fill="none"
                    markerEnd="url(#wb-arrow)"
                  />
                );
              })}
            </svg>
            {triggerType && node("trigger", "trigger", triggerLabel(triggerType) ?? triggerType, triggerType)}
            {conditions.map((condition, index) =>
              node(
                `cond-${index}`,
                "condition",
                conditionPlain(condition, triggerType),
                "",
                () => setEditingCondition(index),
              ),
            )}
            {actions.map((action, index) => {
              const type = typeof action.type === "string" ? action.type : "action";
              return node(`act-${index}`, "action", actionLabel(type) ?? type, actionPlain(action, triggerType), () =>
                setEditingAction(index),
              );
            })}
          </div>
        </div>
        {status && (
          <p role="status">
            <Badge tone={status.ok ? "good" : "bad"}>{status.text}</Badge>
          </p>
        )}
        <ErrorBox error={loadError} />
      </Card>
      <Dialog
        open={addingCondition}
        title={t("Add Condition")}
        onClose={() => setAddingCondition(false)}
        actions={
          <>
            <Button onClick={() => setAddingCondition(false)}>{t("Cancel")}</Button>
            <Button variant="primary" onClick={addCondition}>{t("Add Condition")}</Button>
          </>
        }
      >
        <ConditionRowEditor condition={draftCondition} trigger={triggerType} onChange={setDraftCondition} />
      </Dialog>
      <Dialog open={editingCondition !== null} title={t("Edit Condition")} onClose={() => setEditingCondition(null)}>
        {editingCondition !== null && (
          <ConditionRowEditor
            condition={conditions[editingCondition]!}
            trigger={triggerType}
            onChange={(next) => {
              if (!draftIsObject(next)) return;
              setConditions((list) => list.map((item, index) => (index === editingCondition ? next : item)));
            }}
          />
        )}
      </Dialog>
      <Dialog open={editingAction !== null} title={t("Edit Action")} onClose={() => setEditingAction(null)} wide>
        {editingAction !== null && (
          <ActionEditor
            action={actions[editingAction]!}
            trigger={triggerType}
            onChange={(next) => {
              if (!draftIsObject(next)) return;
              setActions((list) => list.map((item, index) => (index === editingAction ? next : item)));
            }}
          />
        )}
      </Dialog>
    </Stack>
  );
}
