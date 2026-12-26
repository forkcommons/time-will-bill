import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Card, Data, DataTable, DateText, PageHead, Stack, t, useLive, type Page } from "../../kit";
import { actionLabel, ActionBadge, entityLabel, EntityBadge, feedApi, PersonName, StatusChange } from "./parts.tsx";
import type { ActivityChoices, ActivityEntry } from "./types/index.ts";

export default function ActivityFeedPage() {
  const client = useQueryClient();
  const filters = useQuery({
    queryKey: ["activity", "filters"],
    queryFn: () => api.get<ActivityChoices>(`${feedApi}/filters`),
  });
  useLive("activity.created", () => void client.invalidateQueries({ queryKey: ["activity-feed"] }));
  return (
    <Stack gap="large">
      <PageHead title={t("Activity Feed")} sub={t("Recent actions across the system")} />
      <Card>
        <DataTable<ActivityEntry>
          id="activity-feed"
          load={(params) => api.get<Page<ActivityEntry>>(feedApi, params)}
          search={false}
          perPage={50}
          filters={[
            {
              name: "entity_type",
              label: t("Entity Type"),
              options: (filters.data?.entity_types ?? []).map((type) => ({ value: type, label: entityLabel(type) })),
            },
            {
              name: "action",
              label: t("Action"),
              options: (filters.data?.actions ?? []).map((action) => ({ value: action, label: actionLabel(action) })),
            },
            { name: "start_date", label: t("Start Date"), type: "date" },
            { name: "end_date", label: t("End Date"), type: "date" },
          ]}
          columns={[
            { id: "user", label: t("User"), render: (row) => <PersonName row={row} /> },
            { id: "action", label: t("Action"), render: (row) => <ActionBadge action={row.action} /> },
            {
              id: "description",
              label: t("Description"),
              render: (row) =>
                row.description || row.extra_data ? (
                  <span>
                    {row.description && <Data>{row.description}</Data>} <StatusChange value={row.extra_data} />
                  </span>
                ) : (
                  <span className="muted">—</span>
                ),
            },
            {
              id: "entity",
              label: t("Entity"),
              render: (row) => (
                <span className="row">
                  <EntityBadge type={row.entity_type} />
                  <Data>#{row.entity_id}</Data>
                  {row.entity_name && <Data>{row.entity_name}</Data>}
                </span>
              ),
            },
            { id: "created_at", label: t("When"), render: (row) => <DateText value={row.created_at} /> },
          ]}
          empty={{
            title: t("No Activity Yet"),
            text: t("Activity will appear here as users create and update records."),
          }}
        />
      </Card>
    </Stack>
  );
}
