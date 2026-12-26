// Time entries overview: filters, bulk actions, inline edit of duration and notes, exports, approval requests.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  DataTable,
  DateText,
  LinkButton,
  PageHead,
  Stack,
  t,
  useCan,
  useMe,
  useToast,
  type Page,
} from "../../kit";
import { entriesApi, hm, InlineEdit, parseDurationText, StatusBadge } from "./parts.tsx";
import type { Entry, FormOptions } from "./types/index.ts";

export default function EntriesPage() {
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const can = useCan();
  const canSeeAll = can("view_all_time_entries");
  const approvalsOn = me.modules.includes("time_approvals");
  const [address, setAddress] = useSearchParams();
  const options = useQuery({ queryKey: ["time-entries", "options"], queryFn: () => api.get<FormOptions>(`${entriesApi}/options`) });
  const customFields = options.data?.client_custom_fields ?? [];
  const customParams: Record<string, string> = {};
  for (const def of customFields) {
    const key = `custom_field_${def.field_key}`;
    const value = address.get(key) ?? "";
    if (value.trim()) customParams[key] = value.trim();
  }
  const customKey = JSON.stringify(customParams);
  const customQuery = new URLSearchParams(customParams).toString();
  const setCustom = (name: string, value: string) => {
    setAddress(
      (old) => {
        const next = new URLSearchParams(old);
        if (value.trim()) next.set(name, value);
        else next.delete(name);
        next.delete("page");
        return next;
      },
      { replace: true },
    );
  };
  const mine = useQuery({
    queryKey: ["approvals", "mine"],
    queryFn: () => api.get<{ approvals: { time_entry_id: number }[] }>("/api/v1/time-entry-approvals/mine"),
    enabled: approvalsOn,
    retry: false,
  });
  const pendingIds = new Set((mine.data?.approvals ?? []).map((a) => a.time_entry_id));

  const patchEntry = async (id: number, body: Record<string, unknown>, success: string) => {
    await api.patch(`${entriesApi}/${id}`, body);
    toast(success);
    await client.invalidateQueries({ queryKey: ["time-entries"] });
  };

  const bulk = async (ids: (string | number)[], body: Record<string, unknown>) => {
    const result = await api.post<{ affected: number; skipped: number; skipped_reasons: Record<string, number> }>(`${entriesApi}/bulk`, {
      entry_ids: ids.map(Number),
      ...body,
    });
    await client.invalidateQueries({ queryKey: ["time-entries"] });
    return result;
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Time Entries")}
        sub={t("All time entries with filters and bulk actions")}
        actions={
          <>
            <LinkButton to="/timer/manual" variant="primary">{t("Log Time")}</LinkButton>
            <LinkButton to="/timesheet">{t("Timesheet")}</LinkButton>
          </>
        }
      />
      {customFields.length > 0 && (
        <div className="row table-tools">
          {customFields.map((def) => {
            const name = `custom_field_${def.field_key}`;
            return (
              <label key={def.field_key} className="filter">
                <span>
                  <span data-raw="">{def.label}</span> ({t("Client")})
                </span>
                <input
                  type="text"
                  value={address.get(name) ?? ""}
                  placeholder={def.description ?? ""}
                  onChange={(e) => setCustom(name, e.target.value)}
                />
              </label>
            );
          })}
        </div>
      )}
      <DataTable<Entry>
        key={customKey}
        id="time-entries"
        load={(params) => api.get<Page<Entry>>(entriesApi, customQuery ? { ...params, ...customParams } : params)}
        filters={[
          ...(canSeeAll
            ? [{ name: "user_id", label: t("User"), options: (options.data?.users ?? []).map((u) => ({ value: String(u.id), label: u.display_name })) }]
            : []),
          { name: "project_id", label: t("Project"), options: (options.data?.projects ?? []).map((p) => ({ value: String(p.id), label: p.name })) },
          { name: "client_id", label: t("Client"), options: (options.data?.clients ?? []).map((c) => ({ value: String(c.id), label: c.name })) },
          { name: "billable", label: t("Billable"), options: [{ value: "true", label: t("Yes") }, { value: "false", label: t("No") }] },
          { name: "paid", label: t("Paid"), options: [{ value: "true", label: t("Yes") }, { value: "false", label: t("No") }] },
          { name: "start_date", label: t("From"), type: "date" },
          { name: "end_date", label: t("To"), type: "date" },
        ]}
        exports={[
          { label: t("Export CSV"), path: `${entriesApi}/export/csv${customQuery ? `?${customQuery}` : ""}` },
          { label: t("Export PDF"), path: `${entriesApi}/export/pdf${customQuery ? `?${customQuery}` : ""}` },
        ]}
        actions={[
          {
            label: t("Mark billable"),
            run: async (ids) => {
              await bulk(ids, { action: "set_billable", value: true });
              toast(t("Changed."));
            },
          },
          {
            label: t("Mark non-billable"),
            run: async (ids) => {
              await bulk(ids, { action: "set_billable", value: false });
              toast(t("Changed."));
            },
          },
          {
            label: t("Mark paid"),
            run: async (ids) => {
              await bulk(ids, { action: "set_paid", value: true });
              toast(t("Changed."));
            },
          },
          {
            label: t("Mark unpaid"),
            run: async (ids) => {
              await bulk(ids, { action: "set_paid", value: false });
              toast(t("Changed."));
            },
          },
          {
            label: t("Delete"),
            confirm: t("The chosen time entries will be deleted. Entries on an invoice are kept."),
            run: async (ids) => {
              const result = await bulk(ids, { action: "delete" });
              toast(t("{count} entries deleted", { count: result.affected }));
            },
          },
        ]}
        columns={[
          {
            id: "work_date",
            label: t("Date"),
            sort: true,
            render: (e) => (
              <Link to={`/time-entries/${e.id}`}>
                <DateText value={e.start_time} />
              </Link>
            ),
          },
          { id: "user", label: t("User"), hidden: !canSeeAll, render: (e) => <span data-raw="">{e.user_display ?? e.user ?? ""}</span> },
          {
            id: "project",
            label: t("Project/Client"),
            sort: true,
            render: (e) => <span data-raw="">{e.project || e.client || t("No project")}</span>,
          },
          { id: "task", label: t("Task"), render: (e) => <span data-raw="">{e.task ?? "–"}</span> },
          {
            id: "duration_seconds",
            label: t("Duration"),
            sort: true,
            end: true,
            render: (e) =>
              e.is_active ? (
                <span className="num" data-fmt="">{hm(e.seconds)}</span>
              ) : (
                <InlineEdit
                  label={t("Edit duration")}
                  value={hm(e.seconds)}
                  display={hm(e.seconds)}
                  onSave={async (next) => {
                    const seconds = parseDurationText(next);
                    if (seconds === null) throw new Error(t("Enter the duration as 1:30 or 1.5"));
                    const end = new Date(Date.parse(e.start_time) + (seconds + e.break_seconds) * 1000).toISOString().replace(/\.\d{3}Z$/, "Z");
                    await patchEntry(e.id, { end_time: end }, t("Saved."));
                  }}
                />
              ),
          },
          {
            id: "notes",
            label: t("Notes"),
            render: (e) => (
              <InlineEdit
                label={t("Edit notes")}
                multiline
                value={e.notes ?? ""}
                display={e.notes ? (e.notes.length > 60 ? `${e.notes.slice(0, 60)}…` : e.notes) : "–"}
                onSave={async (next) => {
                  await patchEntry(e.id, { notes: next }, t("Saved."));
                }}
              />
            ),
          },
          { id: "tags", label: t("Tags"), render: (e) => e.tag_list.length ? e.tag_list.map((tag) => <Badge key={tag}>{tag}</Badge>) : <span className="muted">–</span> },
          { id: "invoice_number", label: t("Invoice Ref"), hidden: true, render: (e) => <span data-raw="">{e.invoice_number ?? "–"}</span> },
          { id: "status", label: t("Status"), render: (e) => <StatusBadge entry={e} /> },
          {
            id: "actions",
            label: t("Actions"),
            render: (e) => (
              <span className="row" style={{ flexWrap: "nowrap", whiteSpace: "nowrap" }}>
                <LinkButton to={`/time-entries/${e.id}/edit`} small>{t("Edit")}</LinkButton>
                {approvalsOn && e.user_id === me.user.id && !e.is_active && !pendingIds.has(e.id) && (
                  <Button
                    small
                    onClick={async () => {
                      try {
                        await api.post(`/api/v1/time-entries/${e.id}/request-approval`, {});
                        toast(t("Approval requested"));
                        await client.invalidateQueries({ queryKey: ["approvals"] });
                      } catch (err) {
                        toast((err as Error).message, { tone: "bad" });
                      }
                    }}
                  >
                    {t("Request approval")}
                  </Button>
                )}
              </span>
            ),
          },
        ]}
        empty={{
          title: t("No time entries yet"),
          text: t("Log time to see your entries here. Use the timer or log time manually."),
          action: <LinkButton to="/timer/manual" variant="primary">{t("Log Time")}</LinkButton>,
        }}
      />
    </Stack>
  );
}
