import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  ApiError,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  Dialog,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Hours,
  Loading,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import { workdayApi } from "./parts.tsx";
import type { Violation, ViolationList } from "./types/index.ts";

function periodLabel(violation: Violation): string {
  return violation.period_type === "daily" ? t("Daily limit") : t("Weekly limit");
}

function violationStatusLabel(status: string): string {
  switch (status) {
    case "pending":
      return t("Pending");
    case "submitted":
      return t("Submitted");
    case "acknowledged":
      return t("Acknowledged");
    default:
      return status;
  }
}

function statusTone(status: string) {
  if (status === "acknowledged") return "good" as const;
  if (status === "submitted") return "info" as const;
  return "warn" as const;
}

function JustifyDialog({ violation, onClose }: { violation: Violation; onClose: () => void }) {
  const client = useQueryClient();
  const toast = useToast();
  const submit = async (values: Values) => {
    const text = String(values.justification ?? "").trim();
    if (text.length < 10) {
      const problem = t("Please write at least 10 characters.");
      throw new ApiError(422, problem, "", { justification: problem });
    }
    await api.post(`${workdayApi}/violations/${violation.id}/justify`, { justification: text });
    toast(t("Thank you. Your justification has been submitted."));
    await client.invalidateQueries({ queryKey: ["workday"] });
    onClose();
  };
  return (
    <Dialog open title={t("Submit justification")} onClose={onClose}>
      <Stack gap="small">
        <p className="muted">{t("Explain why you worked beyond the allowed limit.")}</p>
        <Facts
          items={[
            [t("Period"), <>{violation.period_start} – {violation.period_end}</>],
            [t("Limit"), <Hours hours={violation.limit_hours} />],
            [t("Actual"), <Hours hours={violation.actual_hours} />],
            [t("Over by"), <Hours hours={violation.hours_over} />],
          ]}
        />
        <Form
          fields={[
            {
              name: "justification",
              label: t("Your reason"),
              type: "textarea",
              required: true,
              placeholder: t("Please describe why you worked longer than the allowed limit..."),
              maxLength: 4000,
            },
          ]}
          values={{ justification: violation.justification ?? "" }}
          submitLabel={t("Submit")}
          cancelLabel={t("Cancel")}
          onCancel={onClose}
          onSubmit={submit}
        />
      </Stack>
    </Dialog>
  );
}

export default function WorkdayViolations() {
  const [selected, setSelected] = useState<Violation | null>(null);
  const query = useQuery({
    queryKey: ["workday", "violations"],
    queryFn: () => api.get<ViolationList>(`${workdayApi}/violations`),
  });
  useLive("working_time_violation.", () => void query.refetch());
  const violations = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Working time limits")}
        sub={t("Review and submit justifications for exceeded limits.")}
        back={{ to: "/workday", label: t("My attendance") }}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card>
        {query.isPending && <Loading />}
        {query.data && violations.length === 0 && (
          <EmptyState title={t("No pending working time limit items.")} text={t("When a day or a week passes the limit, it appears here.")} />
        )}
        {violations.length > 0 && (
          <Stack>
            {violations.map((violation) => (
              <Stack key={violation.id} gap="small">
                <p>
                  <strong>{periodLabel(violation)}</strong> — <DateText value={violation.period_start} />
                  {violation.period_end !== violation.period_start && (
                    <> – <DateText value={violation.period_end} /></>
                  )}
                </p>
                <p className="muted">
                  {t("Limit")}: <Hours hours={violation.limit_hours} /> · {t("Actual")}: <Hours hours={violation.actual_hours} /> · +<Hours hours={violation.hours_over} />
                </p>
                <div>
                  <Badge tone={statusTone(violation.status)}>{violationStatusLabel(violation.status)}</Badge>
                </div>
                {violation.status === "pending" && (
                  <div>
                    <Button small variant="primary" onClick={() => setSelected(violation)}>{t("Submit justification")}</Button>
                  </div>
                )}
                {violation.status !== "pending" && violation.justification && (
                  <p><Data>{violation.justification}</Data></p>
                )}
              </Stack>
            ))}
          </Stack>
        )}
      </Card>
      {selected && <JustifyDialog violation={selected} onClose={() => setSelected(null)} />}
    </Stack>
  );
}
