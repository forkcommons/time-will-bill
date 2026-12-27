import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  ErrorBox,
  Facts,
  Form,
  Hours,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Row,
  Stack,
  t,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import type { ComplianceOverview, SlackStatus } from "./types/index.ts";

function presetLabel(preset: string): string {
  if (preset === "belgium") return t("Belgium");
  if (preset === "eu_generic") return t("EU general");
  return t("Own rules");
}

const slackFields = (): Field[] => [
  {
    name: "bot_token",
    label: t("Bot token (xoxb-…)"),
    type: "password",
    placeholder: t("xoxb-..."),
    help: t("Leave empty to keep the saved token."),
  },
  {
    name: "signing_secret",
    label: t("Signing secret"),
    type: "password",
    help: t("Leave empty to keep the saved secret."),
  },
  {
    name: "attendance_channel_id",
    label: t("Attendance channel ID (e.g. C1234567890)"),
    type: "text",
    placeholder: t("C1234567890"),
    help: t("When set, slash commands only work in this channel."),
  },
];

export default function Compliance() {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const overview = useQuery({
    queryKey: ["belgium", "compliance"],
    queryFn: () => api.get<ComplianceOverview>("/api/v1/belgium/compliance"),
  });
  const status = useQuery({
    queryKey: ["belgium", "slack-status"],
    queryFn: () => api.get<Partial<SlackStatus>>("/api/integrations/slack-attendance/status"),
  });
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: ["belgium", "compliance"] }),
      client.invalidateQueries({ queryKey: ["belgium", "slack-status"] }),
    ]);

  const applyPreset = async () => {
    setBusy(true);
    try {
      await api.post("/api/v1/belgium/apply-belgium-preset", {});
      await refresh();
      toast(t("Belgium rules applied"));
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };

  const saveSlack = async (values: Values) => {
    await api.post("/api/integrations/slack-attendance/config", values);
    await refresh();
    toast(t("Saved"));
  };

  const testSlack = async () => {
    try {
      const reply = await api.post<{ ok: boolean; error?: string }>(
        "/api/integrations/slack-attendance/test",
        {},
      );
      if (reply.ok) {
        toast(t("Test message sent"));
      } else {
        toast(reply.error ?? t("The test message could not be sent"), { tone: "bad" });
      }
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
    }
  };

  const copyUrl = async () => {
    const url = status.data?.attendance_url;
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      toast(t("The slash command URL is copied"));
    } catch {
      toast(t("Copy the URL from the line above"), { tone: "bad" });
    }
  };

  const data = overview.data;
  const slack = status.data;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Belgium attendance rules and Slack")}
        sub={t("The office rules for work time, and the Slack commands that start and end the workday.")}
      />

      <Card
        title={t("Attendance rules")}
        actions={
          <div className="row">
            <LinkButton to="/settings/belgium" small>
              {t("Overwork note and Royal Decree settings")}
            </LinkButton>
            <Button variant="primary" disabled={busy} onClick={() => void applyPreset()}>
              {t("Use Belgium rules")}
            </Button>
          </div>
        }
      >
        <Stack>
          <ErrorBox error={overview.error} retry={() => void overview.refetch()} />
          {overview.isPending && <Loading />}
          {data && (
            <>
              <p className="muted">
                {t("Use Belgium rules writes the standard daily and weekly hours, the break rule, the daily rest, the retention and the hour limits of the Belgium preset.")}
              </p>
              <Facts
                items={[
                  [
                    t("Attendance rules for compliance"),
                    data.enabled ? <Badge tone="good">{t("Yes")}</Badge> : <Badge tone="neutral">{t("No")}</Badge>,
                  ],
                  [t("Attendance rules preset"), presetLabel(data.jurisdiction_preset)],
                  [t("Standard daily hours"), <Hours hours={data.standard_daily_hours} />],
                  [t("Standard weekly hours"), <Hours hours={data.standard_weekly_hours} />],
                  [t("A break is needed after hours"), <Hours hours={data.break_after_hours} />],
                  [t("Shortest break in minutes"), <Num value={data.min_break_minutes} />],
                  [t("Daily rest in hours"), <Hours hours={data.min_daily_rest_hours} />],
                  [t("Keep attendance records for years"), <Num value={data.retention_years} />],
                  [
                    t("Start and end of the workday must be recorded"),
                    data.require_workday_registration ? t("Yes") : t("No"),
                  ],
                  [
                    t("Royal Decree version"),
                    <Data>{String((data.royal_decree as { version?: string } | null)?.version ?? "—")}</Data>,
                  ],
                ]}
              />
            </>
          )}
        </Stack>
      </Card>

      <Card title={t("Slack Attendance")}>
        <Stack>
          <p className="muted">
            {t("Workspace clock-in/out and breaks via /in, /brb, /back, /out in a dedicated channel.")}
          </p>
          <ErrorBox error={status.error} retry={() => void status.refetch()} />
          {status.isPending && <Loading />}
          {slack && (
            <>
              <Row>
                {slack.connected ? (
                  <Badge tone="good">{t("Connected")}</Badge>
                ) : (
                  <Badge tone="neutral">{t("Not Connected")}</Badge>
                )}
                {slack.has_signing_secret && <Badge tone="info">{t("Signing secret saved")}</Badge>}
              </Row>
              {slack.attendance_url && (
                <Stack gap="small">
                  <span className="label">{t("Slash command URL")}</span>
                  <Row>
                    <span data-raw="" style={{ overflowWrap: "anywhere" }}>{slack.attendance_url}</span>
                    <Button small onClick={() => void copyUrl()}>
                      {t("Copy")}
                    </Button>
                  </Row>
                  <p className="muted">
                    {t("Register /in, /brb, /back, and /out slash commands in your Slack app pointing to this URL.")}
                  </p>
                </Stack>
              )}
              <Form
                key={slack.attendance_channel_id ?? "slack"}
                fields={slackFields()}
                values={{ attendance_channel_id: slack.attendance_channel_id ?? "" }}
                submitLabel={t("Save")}
                onSubmit={saveSlack}
              />
              <div className="row">
                <Button disabled={!slack.connected} title={slack.connected ? undefined : t("Connect Slack first")} onClick={() => void testSlack()}>
                  {t("Send test message")}
                </Button>
              </div>
            </>
          )}
        </Stack>
      </Card>
    </Stack>
  );
}
