import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Loading,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
} from "../../kit";
import { correctionTypeLabel, workdayApi } from "./parts.tsx";
import type { CorrectionList, CorrectionView } from "./types/index.ts";

function ReviewActions({ correction }: { correction: CorrectionView }) {
  const client = useQueryClient();
  const toast = useToast();
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);
  const review = async (approve: boolean) => {
    setBusy(true);
    try {
      await api.post(`${workdayApi}/corrections/${correction.id}/review`, {
        [approve ? "approve" : "reject"]: true,
        review_comment: comment.trim() || null,
      });
      toast(approve ? t("Correction approved and applied") : t("Correction rejected"));
      await client.invalidateQueries({ queryKey: ["workday"] });
    } catch (e) {
      toast(e instanceof Error ? e.message : t("Something went wrong. Please try again."), { tone: "bad" });
      setBusy(false);
    }
  };
  return (
    <div className="row">
      <input
        type="text"
        aria-label={t("Comment")}
        placeholder={t("Comment")}
        value={comment}
        onChange={(e) => setComment(e.target.value)}
      />
      <Button small variant="primary" disabled={busy} onClick={() => void review(true)}>{t("Approve")}</Button>
      <Button small disabled={busy} onClick={() => void review(false)}>{t("Reject")}</Button>
    </div>
  );
}

function ChangeCell({ correction }: { correction: CorrectionView }) {
  const change = correction.change_summary;
  const hasAny = change.start_time || change.end_time || change.notes;
  if (!hasAny) return <span className="muted">—</span>;
  return (
    <div>
      {change.start_time && (
        <div>
          {t("Start")}: <DateText value={change.start_time} />
        </div>
      )}
      {change.end_time && (
        <div>
          {t("End")}: <DateText value={change.end_time} />
        </div>
      )}
      {change.notes && (
        <div>
          {t("Notes")}: <Data>{change.notes}</Data>
        </div>
      )}
    </div>
  );
}

export default function AdminCorrections() {
  const query = useQuery({
    queryKey: ["workday", "corrections"],
    queryFn: () => api.get<CorrectionList>(`${workdayApi}/corrections`),
  });
  useLive("workday.", () => void query.refetch());
  const items = query.data?.items ?? [];
  return (
    <Stack gap="large">
      <PageHead
        title={t("Attendance corrections")}
        sub={t("Review pending correction requests.")}
        back={{ to: "/workday", label: t("My attendance") }}
      />
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      <Card>
        {query.isPending && <Loading />}
        {query.data && items.length === 0 && (
          <EmptyState title={t("No pending corrections.")} text={t("Requests of the people appear here for review.")} />
        )}
        {items.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("Date")}</th>
                  <th scope="col">{t("Requested by")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col">{t("Change")}</th>
                  <th scope="col">{t("Reason")}</th>
                  <th scope="col">{t("Requested")}</th>
                  <th scope="col">{t("Actions")}</th>
                </tr>
              </thead>
              <tbody>
                {items.map((correction) => (
                  <tr key={correction.id}>
                    <td data-label={t("Date")}><DateText value={correction.work_date} /></td>
                    <td data-label={t("Requested by")}>
                      {correction.requester_name ?? correction.requester_username ? (
                        <Data>{correction.requester_name ?? correction.requester_username}</Data>
                      ) : (
                        <span className="muted">—</span>
                      )}
                    </td>
                    <td data-label={t("Type")}>
                      {correction.entity_type === "AddWorkPeriod" ? (
                        correctionTypeLabel(correction.entity_type)
                      ) : (
                        <>
                          <Data>{correctionTypeLabel(correction.entity_type)}</Data> <Data>#{correction.entity_id}</Data>
                        </>
                      )}
                    </td>
                    <td data-label={t("Change")}><ChangeCell correction={correction} /></td>
                    <td data-label={t("Reason")}><Data>{correction.reason}</Data></td>
                    <td data-label={t("Requested")}><DateText value={correction.created_at} /></td>
                    <td data-label={t("Actions")}><ReviewActions correction={correction} /></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
    </Stack>
  );
}
