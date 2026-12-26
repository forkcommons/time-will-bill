import { useEffect, useState } from "react";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  LinkButton,
  Loading,
  Stack,
  t,
  useLive,
  type Page,
} from "../../kit";
import { ActionBadge, activityApi, EntityLabel, StatusChange } from "./parts.tsx";
import type { ActivityEntry } from "./types/index.ts";

const types = ["", "project", "task", "time_entry", "time_entry_template", "invoice", "client", "user"];

const typeLabels: Record<string, string> = {
  "": "All Activities",
  project: "Projects",
  task: "Tasks",
  time_entry: "Time Entries",
  time_entry_template: "Time Templates",
  invoice: "Invoices",
  client: "Clients",
  user: "Users",
};

export default function ActivityFeedWidget() {
  const client = useQueryClient();
  const [entityType, setEntityType] = useState("");
  const show = useQuery({
    queryKey: ["settings", "activity"],
    queryFn: () => api.get<{ ui_show_activity_feed: boolean }>("/api/v1/settings/activity"),
  });
  const feed = useInfiniteQuery({
    queryKey: ["activity", "widget", entityType],
    initialPageParam: 1,
    queryFn: ({ pageParam }) =>
      api.get<Page<ActivityEntry>>(activityApi, {
        entity_type: entityType,
        limit: 10,
        page: pageParam,
      }),
    getNextPageParam: (last) => (last.page * last.per_page < last.total ? last.page + 1 : undefined),
  });
  const refresh = () => void client.invalidateQueries({ queryKey: ["activity", "widget"] });
  useLive("activity.created", refresh);
  useEffect(() => {
    const timer = setInterval(() => {
      if (!document.hidden) refresh();
    }, 30_000);
    return () => clearInterval(timer);
    // the client is stable
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  if (show.data && !show.data.ui_show_activity_feed) return null;
  const rows = feed.data?.pages.flatMap((p) => p.items) ?? [];
  return (
    <Card
      title={t("Recent Activity")}
      actions={
        <>
          <label className="filter">
            <span>{t("Filter")}</span>
            <select value={entityType} onChange={(e) => setEntityType(e.target.value)}>
              {types.map((type) => (
                <option key={type} value={type}>{t(typeLabels[type] ?? type)}</option>
              ))}
            </select>
          </label>
          <Button small onClick={refresh}>{t("Refresh")}</Button>
        </>
      }
    >
      <Stack gap="small">
        <ErrorBox error={feed.error} retry={refresh} />
        {feed.isPending && <Loading />}
        {feed.data && rows.length === 0 && (
          <EmptyState title={t("No recent activity")} text={t("Activity will appear here as you work")} />
        )}
        {rows.map((activity) => (
          <div key={activity.id} className="row between">
            <span className="grow">
              <strong data-raw="">{activity.display_name ?? activity.username ?? t("Unknown")}</strong>{" "}
              {activity.description ? (
                <span><Data>{activity.description}</Data></span>
              ) : (
                <>
                  <ActionBadge action={activity.action} />{" "}
                  <Badge><EntityLabel type={activity.entity_type} /></Badge>
                </>
              )}{" "}
              <StatusChange value={activity.extra_data} />
            </span>
            <DateText value={activity.created_at} />
          </div>
        ))}
        {feed.hasNextPage && (
          <div>
            <Button small disabled={feed.isFetchingNextPage} onClick={() => void feed.fetchNextPage()}>
              {feed.isFetchingNextPage ? t("Loading...") : t("Load More")}
            </Button>
          </div>
        )}
        <div>
          <LinkButton to="/activity" small>{t("Open the activity feed")}</LinkButton>
        </div>
      </Stack>
    </Card>
  );
}
