import { useQuery } from "@tanstack/react-query";
import { useParams } from "react-router";
import { api, Card, Data, DataTable, DateText, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import { AuditBadge, auditApi, PersonName, valueText } from "./parts.tsx";
import type { AuditLogEntry } from "./types/index.ts";

export default function AuditEntityPage() {
  const { entity_type = "", entity_id = "" } = useParams();
  const base = `${auditApi}/entity/${encodeURIComponent(entity_type)}/${entity_id}`;
  const meta = useQuery({
    queryKey: ["audit-logs", "entity", entity_type, entity_id, "name"],
    queryFn: () => api.get<Page<AuditLogEntry> & { entity_name: string | null }>(base, { per_page: 1 }),
  });
  const name = meta.data?.entity_name;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Change History")}
        sub={
          name ? (
            <Data>{name}</Data>
          ) : (
            <span>
              <Data>{entity_type}</Data> #{entity_id}
            </span>
          )
        }
        back={{ to: "/audit-logs", label: t("Audit Logs") }}
      />
      <Card>
        <DataTable<AuditLogEntry>
          id={`audit-entity-${entity_type}-${entity_id}`}
          load={(params) => api.get<Page<AuditLogEntry>>(base, params)}
          search={false}
          perPage={50}
          columns={[
            { id: "created_at", label: t("Timestamp"), render: (row) => <DateText value={row.created_at} /> },
            { id: "user", label: t("User"), render: (row) => <PersonName row={row} /> },
            { id: "action", label: t("Action"), render: (row) => <AuditBadge action={row.action} /> },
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
            title: t("No Change History"),
            text: t("No recorded changes for this entity yet."),
          }}
        />
      </Card>
    </Stack>
  );
}
