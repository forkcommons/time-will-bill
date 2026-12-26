import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  Button,
  Card,
  ErrorBox,
  Form,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  toFormData,
  useToast,
  type Field,
  type Values,
} from "../../kit";
import { integrationsApi, syncFields } from "./parts.tsx";
import type { Choices, Integration, Page, TestResult } from "./types/index.ts";

async function testExisting(
  integration: Integration | undefined,
  toast: ReturnType<typeof useToast>,
) {
  if (!integration) return;
  try {
    const result = await api.post<TestResult>(`${integrationsApi}/${integration.id}/test`, {});
    toast(result.message, { tone: result.success ? "good" : "bad" });
  } catch (error) {
    toast((error as Error).message, { tone: "bad" });
  }
}

export default function IcsSetup() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["calsync", "integrations", "ics"],
    queryFn: () => api.get<Page<Integration>>(integrationsApi, { per_page: 100 }),
  });
  const choices = useQuery({
    queryKey: ["calsync", "choices"],
    queryFn: () => api.get<Choices>(`${integrationsApi}/choices`),
  });

  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;

  const items = query.data?.items ?? [];
  const feed = items.find((i) => i.provider === "ics_feed");
  const file = items.find((i) => i.provider === "ics_file");
  const projects = choices.data?.projects ?? [];
  const base = (integration: Integration | undefined): Values => ({
    calendar_name: integration?.sync_settings.calendar_name ?? "",
    default_project_id:
      integration?.sync_settings.default_project_id != null
        ? String(integration.sync_settings.default_project_id)
        : "",
    lookback_days: integration?.sync_settings.lookback_days ?? 90,
    lookahead_days: integration?.sync_settings.lookahead_days ?? 7,
    sync_interval: integration?.sync_settings.sync_interval ?? 60,
    auto_sync: integration?.sync_settings.auto_sync ?? false,
  });

  const feedFields = syncFields("ics_feed", projects, false);
  const fileFields: Field[] = [
    {
      name: "file",
      label: t("ICS file"),
      type: "file",
      accept: ".ics,text/calendar",
      current: file?.sync_settings.file_name ?? undefined,
      help: t("Choose a calendar file with the ending .ics."),
    },
    ...syncFields("ics_file", projects, false),
  ];

  const saveFeed = async (values: Values) => {
    const reply = await api.post<{ integration: Integration }>(`${integrationsApi}/ics-feed`, values);
    await client.invalidateQueries({ queryKey: ["calsync"] });
    toast(t("ICS feed saved."));
    await navigate(`/calendar/integrations/${reply.integration.id}`);
  };

  const saveFile = async (values: Values) => {
    const reply = await api.post<{ integration: Integration }>(
      `${integrationsApi}/ics-file`,
      toFormData(values),
    );
    await client.invalidateQueries({ queryKey: ["calsync"] });
    toast(t("ICS file saved."));
    await navigate(`/calendar/integrations/${reply.integration.id}`);
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("ICS Calendar")}
        sub={t("Read meetings from an ICS file or from an ICS feed shared by a calendar")}
        back={{ to: "/calendar/integrations", label: t("Calendar Integrations") }}
      />
      <Card
        title={t("ICS feed")}
        actions={
          feed ? (
            <Row>
              <LinkButton to={`/calendar/integrations/${feed.id}`} small>
                {t("Manage")}
              </LinkButton>
              <Button small onClick={() => void testExisting(feed, toast)}>
                {t("Test connection")}
              </Button>
            </Row>
          ) : undefined
        }
      >
        <Form
          fields={feedFields}
          values={{ feed_url: feed?.sync_settings.feed_url ?? "", ...base(feed) }}
          submitLabel={t("Save feed")}
          onSubmit={saveFeed}
          onCancel={() => void navigate("/calendar/integrations")}
        />
      </Card>
      <Card
        title={t("ICS file")}
        actions={
          file ? (
            <Row>
              <LinkButton to={`/calendar/integrations/${file.id}`} small>
                {t("Manage")}
              </LinkButton>
              <Button small onClick={() => void testExisting(file, toast)}>
                {t("Test connection")}
              </Button>
            </Row>
          ) : undefined
        }
      >
        <Form
          fields={fileFields}
          values={base(file)}
          submitLabel={t("Upload file")}
          onSubmit={saveFile}
          onCancel={() => void navigate("/calendar/integrations")}
        />
      </Card>
    </Stack>
  );
}
