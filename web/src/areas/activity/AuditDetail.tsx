import type { ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link, useParams } from "react-router";
import { api, Card, Data, DateText, ErrorBox, Facts, Grid, Loading, PageHead, Stack, t } from "../../kit";
import { AuditBadge, auditApi, PersonName, valueText } from "./parts.tsx";
import type { AuditLogEntry } from "./types/index.ts";

export default function AuditDetailPage() {
  const { id } = useParams();
  const query = useQuery({
    queryKey: ["audit-logs", "one", id],
    queryFn: () => api.get<{ audit_log: AuditLogEntry }>(`${auditApi}/${id}`),
  });
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  if (!query.data) return <Loading />;
  const log = query.data.audit_log;
  const metadata = log.entity_metadata;
  return (
    <Stack gap="large">
      <PageHead
        title={t("Audit Log Details")}
        sub={t("Detailed information about this change")}
        back={{ to: "/audit-logs", label: t("Audit Logs") }}
      />
      <Card title={t("Change Information")}>
        <Facts
          items={[
            [t("Timestamp"), <DateText value={log.created_at} />],
            [
              t("User"),
              log.display_name || log.username ? (
                <span>
                  <PersonName row={log} />
                  {log.username && log.display_name && (
                    <>
                      {" "}(<Data>{log.username}</Data>)
                    </>
                  )}
                </span>
              ) : (
                <span className="muted">{t("System")}</span>
              ),
            ],
            [t("Action"), <AuditBadge action={log.action} />],
            [
              t("Entity"),
              <span>
                <Link to={`/audit-logs/entity/${encodeURIComponent(log.entity_type)}/${log.entity_id}`}>
                  <Data>{log.entity_type}#{log.entity_id}</Data>
                </Link>
                {log.entity_name && (
                  <>
                    {" "}<span className="muted"><Data>{log.entity_name}</Data></span>
                  </>
                )}
              </span>,
            ],
            ...(log.field_name ? [[t("Field"), <Data>{log.field_name}</Data>] as [string, ReactNode]] : []),
            ...(log.change_description
              ? [[t("Description"), <Data>{log.change_description}</Data>] as [string, ReactNode]]
              : []),
            ...(log.reason ? [[t("Reason"), <Data>{log.reason}</Data>] as [string, ReactNode]] : []),
          ]}
        />
        {metadata !== null && metadata !== undefined && (
          <div>
            <h3>{t("Entity Context")}</h3>
            <pre data-raw="" style={{ whiteSpace: "pre-wrap" }}>{valueText(metadata)}</pre>
          </div>
        )}
      </Card>
      {(log.field_name || log.old_value !== null || log.new_value !== null) && (
        <Card title={t("Field Change Details")}>
          <Grid min={20}>
            {log.old_value !== null && log.old_value !== undefined && (
              <div>
                <h3>{t("Old Value")}</h3>
                <pre data-raw="" style={{ whiteSpace: "pre-wrap" }}>{valueText(log.old_value)}</pre>
              </div>
            )}
            {log.new_value !== null && log.new_value !== undefined && (
              <div>
                <h3>{t("New Value")}</h3>
                <pre data-raw="" style={{ whiteSpace: "pre-wrap" }}>{valueText(log.new_value)}</pre>
              </div>
            )}
          </Grid>
        </Card>
      )}
      {(log.full_old_state !== null || log.full_new_state !== null) && (
        <Card title={t("Full Entity State")}>
          <Grid min={20}>
            {log.full_old_state !== null && log.full_old_state !== undefined && (
              <div>
                <h3>{t("Before Change")}</h3>
                <pre data-raw="" style={{ whiteSpace: "pre-wrap" }}>{valueText(log.full_old_state)}</pre>
              </div>
            )}
            {log.full_new_state !== null && log.full_new_state !== undefined && (
              <div>
                <h3>{t("After Change")}</h3>
                <pre data-raw="" style={{ whiteSpace: "pre-wrap" }}>{valueText(log.full_new_state)}</pre>
              </div>
            )}
          </Grid>
        </Card>
      )}
      {(log.ip_address || log.request_path || log.user_agent) && (
        <Card title={t("Request Information")}>
          <Facts
            items={[
              ...(log.ip_address ? [[t("IP Address"), <Data>{log.ip_address}</Data>] as [string, ReactNode]] : []),
              ...(log.request_path ? [[t("Request Path"), <Data>{log.request_path}</Data>] as [string, ReactNode]] : []),
              ...(log.user_agent ? [[t("User Agent"), <Data>{log.user_agent}</Data>] as [string, ReactNode]] : []),
            ]}
          />
        </Card>
      )}
      <div>
        <Link className="btn" to={`/audit-logs/entity/${encodeURIComponent(log.entity_type)}/${log.entity_id}`}>
          {t("View Entity History")}
        </Link>
      </div>
    </Stack>
  );
}
