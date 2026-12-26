import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  DateText,
  Dialog,
  ErrorBox,
  Form,
  Hours,
  LinkButton,
  Loading,
  Row,
  Stack,
  t,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import { elapsedText, splitLocal, useClockActions, useNow, workdayApi } from "./parts.tsx";
import type { Session, Widget } from "./types/index.ts";

export interface ResolveReply {
  success: boolean;
  message: string;
  data: { session: Session; applied: boolean; pending_review: boolean; already_resolved: boolean };
}

function wasDismissed(key: string): boolean {
  try {
    return sessionStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

function markDismissed(key: string) {
  try {
    sessionStorage.setItem(key, "1");
  } catch {
    // No storage: the dialog can be closed again.
  }
}

function LeaveTimeForm({
  initial,
  submitLabel,
  cancelLabel,
  onSubmit,
  onCancel,
  extra,
}: {
  initial: { date: string; time: string };
  submitLabel: string;
  cancelLabel: string;
  onSubmit: (endTime: string) => Promise<void>;
  onCancel: () => void;
  extra?: React.ReactNode;
}) {
  return (
    <Form
      fields={[
        { name: "end_date", label: t("When did you leave?"), type: "date", required: true },
        { name: "end_time_time", label: t("Time"), type: "time", required: true },
      ]}
      values={{ end_date: initial.date, end_time_time: initial.time }}
      submitLabel={submitLabel}
      cancelLabel={cancelLabel}
      onCancel={onCancel}
      onSubmit={async (values: Values) => onSubmit(`${String(values.end_date)}T${String(values.end_time_time)}`)}
    >
      {extra}
    </Form>
  );
}

export default function WorkdayWidget() {
  const actions = useClockActions();
  const toast = useToast();
  const client = useQueryClient();
  const now = useNow(1000);
  const [closed, setClosed] = useState<Record<string, boolean>>({});
  const query = useQuery({
    queryKey: ["workday", "widget"],
    queryFn: () => api.get<Widget>(`${workdayApi}/widget`),
    refetchInterval: 60_000,
  });
  useLive("workday.", () => void query.refetch());

  const dismiss = (key: string) => {
    markDismissed(key);
    setClosed((old) => ({ ...old, [key]: true }));
  };
  const isDismissed = (key: string) => Boolean(closed[key]) || wasDismissed(key);

  const resolve = async (sessionId: number, body: Record<string, unknown>, message: string) => {
    try {
      await api.post<ResolveReply>(`${workdayApi}/auto-closed/${sessionId}/resolve`, body);
      toast(message);
      await client.invalidateQueries({ queryKey: ["workday"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const widget = query.data;
  const active = widget?.active_session ?? null;
  const elapsed = active ? Math.max(0, Math.floor((now - Date.parse(active.start_time)) / 1000)) : 0;
  const overnightKey = active ? `overnight_workday_dismissed_${active.id}` : "";
  const overnightOpen = Boolean(widget?.overnight_open_workday && active && !isDismissed(overnightKey));
  const autoClosed = widget?.auto_closed_session ?? null;
  const autoClosedKey = autoClosed ? `auto_closed_workday_dismissed_${autoClosed.id}` : "";
  const autoClosedOpen = Boolean(autoClosed && !overnightOpen && !isDismissed(autoClosedKey));

  return (
    <>
      <Card title={t("Workday")} actions={<LinkButton to="/workday" small>{t("History")}</LinkButton>}>
        <Stack gap="small">
          <ErrorBox error={query.error} retry={() => void query.refetch()} />
          {query.isPending && <Loading />}
          {widget && (
            <>
              <Row>
                {active ? (
                  <Badge tone="good">
                    {t("At work")} · <span data-fmt="">{elapsedText(elapsed)}</span>
                  </Badge>
                ) : (
                  <span className="muted">{t("Not at work")}</span>
                )}
              </Row>
              <p className="muted">
                {t("At work today")}: <Hours hours={widget.workday_today_hours} /> · {t("On projects")}: <Hours hours={widget.today_hours} />
              </p>
              <p className="muted">{t("Workday tracks attendance; the timer above logs project time.")}</p>
              <Row>
                {active ? (
                  <>
                    <Button small variant="danger" onClick={() => void actions.end()}>{t("End Workday")}</Button>
                    {widget.break_active ? (
                      <Button small onClick={() => void actions.endBreak()}>{t("End Break")}</Button>
                    ) : (
                      <Button small onClick={() => void actions.startBreak()}>{t("Break")}</Button>
                    )}
                  </>
                ) : (
                  <Button small variant="primary" onClick={() => void actions.start()}>{t("Start Workday")}</Button>
                )}
              </Row>
            </>
          )}
        </Stack>
      </Card>

      {widget && active && overnightOpen && (
        <Dialog
          open
          title={t("Forgot to end your workday?")}
          onClose={() => dismiss(overnightKey)}
        >
          <Stack gap="small">
            <p>
              {t("You still have an open workday from")} <DateText value={active.start_time} />.{" "}
              {t("Confirm when you left so yesterday and today are recorded correctly before you start a new day.")}
            </p>
            <LeaveTimeForm
              initial={splitLocal(widget.suggested_leave_time)}
              submitLabel={t("Save leave time")}
              cancelLabel={t("Still working")}
              onCancel={() => dismiss(overnightKey)}
              onSubmit={async (endTime) => {
                await actions.endAt(endTime);
                dismiss(overnightKey);
              }}
              extra={
                <Row>
                  <Button
                    onClick={() => {
                      void actions.end();
                      dismiss(overnightKey);
                    }}
                  >
                    {t("End now")}
                  </Button>
                </Row>
              }
            />
          </Stack>
        </Dialog>
      )}

      {widget && autoClosed && autoClosedOpen && (
        <Dialog
          open
          title={t("Forgot to end your workday?")}
          onClose={() => dismiss(autoClosedKey)}
        >
          <Stack gap="small">
            <p>
              {t("Your workday from")} <DateText value={autoClosed.start_time} />{" "}
              {t("was automatically stopped after the maximum shift length. Confirm when you actually left so your hours are correct.")}
            </p>
            <LeaveTimeForm
              initial={splitLocal(widget.auto_closed_suggested_leave_time)}
              submitLabel={t("Save leave time")}
              cancelLabel={t("Remind me later")}
              onCancel={() => dismiss(autoClosedKey)}
              onSubmit={async (endTime) => {
                await resolve(autoClosed.id, { end_time: endTime }, t("Leave time corrected"));
                dismiss(autoClosedKey);
              }}
              extra={
                <Row>
                  <Button
                    onClick={() => {
                      void resolve(autoClosed.id, { keep: true }, t("Recorded leave time accepted"));
                      dismiss(autoClosedKey);
                    }}
                  >
                    {t("The recorded time is correct")}
                  </Button>
                </Row>
              }
            />
          </Stack>
        </Dialog>
      )}
    </>
  );
}
