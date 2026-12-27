import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Button,
  Card,
  DataTable,
  DateText,
  Hours,
  LinkButton,
  PageHead,
  Row,
  Stack,
  t,
  tn,
  useLive,
  useToast,
  type Page,
} from "../../kit";
import {
  proposalStatusOptions,
  ProposalStatusBadge,
  proposalsApi,
  ProviderBadge,
} from "./parts.tsx";
import type { AcceptAllResult, Proposal } from "./types/index.ts";

export default function Proposals() {
  const client = useQueryClient();
  const toast = useToast();
  const [address] = useSearchParams();
  const integrationId = address.get("integration_id") ?? "";
  const count = useQuery({
    queryKey: ["calendar_proposals", "proposed-count", integrationId],
    queryFn: () =>
      api.get<Page<Proposal>>(proposalsApi, {
        status: "proposed",
        per_page: 1,
        integration_id: integrationId || undefined,
      }),
  });
  const refresh = () => {
    void client.invalidateQueries({ queryKey: ["calendar_proposals"] });
    void client.invalidateQueries({ queryKey: ["calsync"] });
  };
  useLive("calsync.", refresh);

  const act = async (path: string, done: string) => {
    try {
      await api.post(path, {});
      refresh();
      toast(done);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };

  const acceptAll = async () => {
    try {
      const body = integrationId ? { integration_id: Number(integrationId) } : {};
      const result = await api.post<AcceptAllResult>(`${proposalsApi}/accept-all`, body);
      refresh();
      toast(tn("{count} meeting accepted.", "{count} meetings accepted.", result.accepted));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };

  const proposedCount = count.data?.total ?? 0;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Proposed hours")}
        sub={t("Meetings from your calendars. Accept one to turn it into a time entry, or dismiss it.")}
        actions={
          <>
            {integrationId && (
              <LinkButton to="/calendar/proposals">{t("Show all calendars")}</LinkButton>
            )}
            <LinkButton to="/calendar/integrations">{t("Calendar Integrations")}</LinkButton>
            <Button variant="primary" disabled={proposedCount === 0} title={proposedCount === 0 ? t("There is nothing to accept") : undefined} onClick={() => void acceptAll()}>
              {t("Accept all")}
            </Button>
          </>
        }
      />
      <Card title={t("Meetings waiting for you")}>
        <DataTable<Proposal>
          id="calendar_proposals"
          load={(params) =>
            api.get<Page<Proposal>>(proposalsApi, {
              ...params,
              integration_id: integrationId || undefined,
            })
          }
          filters={[{ name: "status", label: t("Status"), options: proposalStatusOptions() }]}
          columns={[
            {
              id: "title",
              label: t("Meeting"),
              sort: true,
              render: (proposal) => (
                <span>
                  <strong data-raw="">{proposal.title}</strong>
                  {proposal.description && (
                    <div className="muted" data-raw="">
                      {proposal.description.length > 100
                        ? `${proposal.description.slice(0, 100)}…`
                        : proposal.description}
                    </div>
                  )}
                  {proposal.location && (
                    <div className="muted" data-raw="">
                      {proposal.location}
                    </div>
                  )}
                </span>
              ),
            },
            {
              id: "start_time",
              label: t("Start"),
              sort: true,
              render: (proposal) => <DateText value={proposal.start_time} />,
            },
            {
              id: "duration_seconds",
              label: t("Duration"),
              end: true,
              render: (proposal) => <Hours seconds={proposal.duration_seconds} />,
            },
            {
              id: "provider",
              label: t("Calendar"),
              render: (proposal) => (
                <span>
                  <ProviderBadge provider={proposal.provider} />
                  {proposal.calendar_name && (
                    <div className="muted" data-raw="">
                      {proposal.calendar_name}
                    </div>
                  )}
                </span>
              ),
            },
            {
              id: "status",
              label: t("Status"),
              sort: true,
              render: (proposal) => <ProposalStatusBadge status={proposal.status} />,
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (proposal) => {
                if (proposal.status === "accepted") {
                  return (
                    <span className="muted">
                      {proposal.time_entry_id !== null
                        ? t("Time entry #{id}", { id: proposal.time_entry_id })
                        : t("Accepted")}
                    </span>
                  );
                }
                if (proposal.status === "dismissed") return <span className="muted">—</span>;
                return (
                  <Row>
                    <Button
                      small
                      variant="primary"
                      onClick={() =>
                        void act(
                          `${proposalsApi}/${proposal.id}/accept`,
                          t("Meeting accepted. Its hours are now a time entry."),
                        )
                      }
                    >
                      {t("Accept")}
                    </Button>
                    <Button
                      small
                      onClick={() =>
                        void act(`${proposalsApi}/${proposal.id}/dismiss`, t("Meeting dismissed."))
                      }
                    >
                      {t("Dismiss")}
                    </Button>
                  </Row>
                );
              },
            },
          ]}
          empty={{
            title: t("No proposed hours yet"),
            text: t("Connect a calendar and run a sync. Meetings from the calendar appear here for you to accept."),
            action: (
              <LinkButton to="/calendar/integrations" variant="primary">
                {t("Calendar Integrations")}
              </LinkButton>
            ),
          }}
        />
      </Card>
    </Stack>
  );
}
