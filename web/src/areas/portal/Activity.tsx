import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Card, Data, DateText, ErrorBox, Loading, PageHead, Stack, t } from "../../kit";
import { PortalNav, portalApi, usePortalLive as useLive } from "./parts.tsx";
import type { ActivityReply } from "./types/index.ts";

export default function PortalActivity() {
  const query = useQuery({ queryKey: ["portal", "activity"], queryFn: () => api.get<ActivityReply>(`${portalApi}/activity`, { limit: 50 }) });
  useLive("comment.", () => void query.refetch());
  const items = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PortalNav />
      <PageHead title={t("Activity Feed")} sub={t("Recent project activities")} back={{ to: "/client-portal", label: t("Dashboard") }} />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && items.length === 0 && (
        <Card><p className="muted">{t("No recent activity to display. Activity will appear here as projects are updated and time entries are logged.")}</p></Card>
      )}
      {items.length > 0 && (
        <Card title={t("Activity")}>
          <Stack gap="small">
            {items.map((item) => (
              <div key={`${item.entity_type}-${item.entity_id}-${item.feed_type}`}>
                <div>
                  <strong data-raw="">{item.description || item.action}</strong>
                </div>
                <div className="row muted">
                  {item.project_name && <Data>{item.project_name}</Data>}
                  {item.user_display_name && <Data>{item.user_display_name}</Data>}
                  <DateText value={item.created_at} />
                  {item.link_url.startsWith("/") && <Link to={item.link_url}>{t("View details")}</Link>}
                </div>
              </div>
            ))}
          </Stack>
        </Card>
      )}
    </Stack>
  );
}
