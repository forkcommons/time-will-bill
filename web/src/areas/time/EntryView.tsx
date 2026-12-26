// One time entry, read-only, with Edit, Duplicate, Request approval and Delete.
import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  ErrorBox,
  Facts,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
} from "../../kit";
import { entriesApi, hm, StatusBadge } from "./parts.tsx";
import type { Entry } from "./types/index.ts";

export default function EntryViewPage() {
  const { id: idParam } = useParams();
  const id = Number(idParam);
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const me = useMe();
  const [deleteOpen, setDeleteOpen] = useState(false);
  const entry = useQuery({ queryKey: ["time-entries", "one", id], queryFn: () => api.get<{ time_entry: Entry }>(`${entriesApi}/${id}`) });
  const e = entry.data?.time_entry;
  const approvalsOn = me.modules.includes("time_approvals");

  if (entry.isPending) return <Loading />;
  if (entry.error || !e) return <ErrorBox error={entry.error} retry={() => void entry.refetch()} />;

  return (
    <Stack gap="large">
      <PageHead
        title={t("Time entry")}
        back={{ to: "/time-entries", label: t("Time Entries") }}
        actions={
          <>
            <LinkButton to={`/time-entries/${e.id}/edit`} variant="primary">{t("Edit")}</LinkButton>
            <LinkButton to={`/timer/manual?duplicate=${e.id}`}>{t("Duplicate")}</LinkButton>
            {approvalsOn && e.user_id === me.user.id && !e.is_active && (
              <Button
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
            <Button variant="danger" onClick={() => setDeleteOpen(true)}>{t("Delete")}</Button>
          </>
        }
      />
      <Card>
        <Stack>
          <StatusBadge entry={e} />
          <Facts
            items={[
              [t("User"), <span data-raw="">{e.user_display ?? e.user ?? "–"}</span>],
              [t("Project"), <span data-raw="">{e.project ?? "–"}</span>],
              [t("Client"), <span data-raw="">{e.client ?? "–"}</span>],
              [t("Task"), <span data-raw="">{e.task ?? "–"}</span>],
              [t("Date"), <DateText value={e.work_date} weekday />],
              [t("Start"), <DateText value={e.start_time} />],
              [t("End"), e.end_time ? <DateText value={e.end_time} /> : t("Running")],
              [t("Duration"), <span className="num" data-fmt="">{hm(e.seconds)}</span>],
              [t("Break"), <span className="num" data-fmt="">{e.break_formatted}</span>],
              [t("Billable"), e.billable ? t("Yes") : t("No")],
              [t("Paid"), e.paid ? t("Yes") : t("No")],
              [t("Invoice Ref"), <span data-raw="">{e.invoice_number ?? "–"}</span>],
              [t("Source"), <span data-raw="">{e.source}</span>],
              [t("Created"), <DateText value={e.created_at} />],
              [t("Updated"), <DateText value={e.updated_at} />],
            ]}
          />
          <div>
            <h2>{t("Notes")}</h2>
            <p><Data>{e.notes || "–"}</Data></p>
          </div>
          <div>
            <h2>{t("Tags")}</h2>
            <p><Data>{e.tag_list.length ? e.tag_list.join(", ") : "–"}</Data></p>
          </div>
        </Stack>
      </Card>

      <ConfirmDelete
        open={deleteOpen}
        title={t("Delete time entry")}
        lost={t("This time entry and its {hours} will be removed.", { hours: hm(e.seconds) })}
        onClose={() => setDeleteOpen(false)}
        onDelete={async () => {
          await api.del(`${entriesApi}/${e.id}`);
          await client.invalidateQueries({ queryKey: ["time-entries"] });
          toast(t("Entry deleted."));
          await navigate("/time-entries");
        }}
      />
    </Stack>
  );
}
