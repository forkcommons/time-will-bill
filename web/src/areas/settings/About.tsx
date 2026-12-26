import { useQuery } from "@tanstack/react-query";
import { api, Card, Data, Facts, LinkButton, PageHead, Stack, t } from "../../kit";

export default function About() {
  const info = useQuery({ queryKey: ["info"], queryFn: () => api.get<{ app_version: string }>("/api/v1/info") });
  return (
    <Stack gap="large">
      <PageHead title={t("About")} sub={t("Professional time tracking and project management.")} />
      <Card title={t("Time Will Bill")}>
        <Stack>
          <p>{t("A web program for time tracking, projects, invoices and reports. It runs on your own computer or server and keeps its data in one file.")}</p>
          <Facts items={[[t("Version"), <Data>{info.data?.app_version ?? "—"}</Data>]]} />
          <div className="row">
            <LinkButton to="/help">{t("Help")}</LinkButton>
            <LinkButton to="/settings/office">{t("Settings")}</LinkButton>
          </div>
        </Stack>
      </Card>
      <Card title={t("What it does")}>
        <ul>
          <li>{t("Track time with timers or by hand.")}</li>
          <li>{t("Keep clients, projects and tasks in one place.")}</li>
          <li>{t("Make bills and quotes from the hours and costs.")}</li>
          <li>{t("See reports and send reminders.")}</li>
        </ul>
      </Card>
    </Stack>
  );
}
