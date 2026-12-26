import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Card, Data, DataTable, DateText, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import { actionLabel, AuditBadge, auditApi, PersonName, valueText } from "./parts.tsx";
import type { AuditChoicesReply, AuditLogEntry } from "./types/index.ts";

export default function AuditListPage() {
  const filters = useQuery({
    queryKey: ["audit-logs", "filters"],
    queryFn: () => api.get<AuditChoicesReply>(`${auditApi}/filters`),
  });
  return (
    <Stack gap="large">
      <PageHead title={t("Audit Logs")} sub={t("Track who changed what and when")} />
      <Card>
        <DataTable<AuditLogEntry>
          id="audit-logs"
          load={(params) => api.get<Page<AuditLogEntry>>(auditApi, { ...params, days: params.days || "30" })}
          search={false}
          perPage={50}
          filters={[
            {
              name: "entity_type",
              label: t("Entity Type"),
              options: (filters.data?.entity_types ?? []).map((type) => ({ value: type, label: type })),
            },
            {
              name: "entity_id",
              label: t("Entity ID"),
              options: (filters.data?.entity_ids ?? []).map((id) => ({ value: String(id), label: `#${id}` })),
            },
            {
              name: "user_id",
              label: t("User"),
              options: (filters.data?.users ?? []).map((user) => ({ value: String(user.id), label: user.display_name })),
            },
            {
              name: "action",
              label: t("Action"),
              options: (filters.data?.actions ?? ["created", "updated", "deleted"]).map((action) => ({ value: action, label: actionLabel(action) })),
            },
            {
              name: "days",
              label: t("Time Range"),
              options: [
                { value: "7", label: t("Last 7 days") },
                { value: "30", label: t("Last 30 days") },
                { value: "90", label: t("Last 90 days") },
                { value: "365", label: t("Last year") },
                { value: "0", label: t("All time") },
              ],
            },
          ]}
          columns={[
            { id: "created_at", label: t("Timestamp"), render: (row) => <DateText value={row.created_at} /> },
            { id: "user", label: t("User"), render: (row) => <PersonName row={row} /> },
            { id: "action", label: t("Action"), render: (row) => <AuditBadge action={row.action} /> },
            {
              id: "entity",
              label: t("Entity"),
              render: (row) => (
                <span>
                  <Link to={`/audit-logs/entity/${encodeURIComponent(row.entity_type)}/${row.entity_id}`}>
                    <Data>{row.entity_type}#{row.entity_id}</Data>
                  </Link>
                  {row.entity_name && (
                    <>
                      <br />
                      <span className="muted"><Data>{row.entity_name}</Data></span>
                    </>
                  )}
                  {row.reason && (
                    <>
                      <br />
                      <span className="muted"><Data>{row.reason}</Data></span>
                    </>
                  )}
                </span>
              ),
            },
            {
              id: "field_name",
              label: t("Field"),
              render: (row) => (row.field_name ? <Data>{row.field_name}</Data> : <span className="muted">—</span>),
            },
            {
              id: "change",
              label: t("Change"),
              render: (row) => {
                if (row.field_name) {
                  return (
                    <span>
                      {row.old_value !== null && row.old_value !== undefined && (
                        <span><Data>− {valueText(row.old_value)}</Data><br /></span>
                      )}
                      {row.new_value !== null && row.new_value !== undefined && (
                        <span><Data>+ {valueText(row.new_value)}</Data></span>
                      )}
                    </span>
                  );
                }
                return row.change_description ? <Data>{row.change_description}</Data> : <span className="muted">—</span>;
              },
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (row) => (
                <LinkButton to={`/audit-logs/${row.id}`} small>
                  {t("View")}
                </LinkButton>
              ),
            },
          ]}
          empty={{
            title: t("No Audit Logs Yet"),
            text: t("Changes to records will appear here once activity is logged."),
          }}
        />
      </Card>
    </Stack>
  );
}
