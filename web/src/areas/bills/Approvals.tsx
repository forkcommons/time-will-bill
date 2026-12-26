import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, Button, Card, DateText, Dialog, EmptyState, ErrorBox, Form, Loading, PageHead, Row, Stack, t, useLive, useMe } from "../../kit";
import { useAct } from "./act.ts";
import type { Approval } from "./types/index.ts";

const approvalsApi = "/api/v1/invoice-approvals";

export default function Approvals() {
  const me = useMe();
  const { run, error } = useAct();
  const [rejecting, setRejecting] = useState<Approval | null>(null);
  const query = useQuery({ queryKey: ["invoices", "approvals"], queryFn: () => api.get<{ approvals: Approval[] }>(approvalsApi) });
  useLive("invoice.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  return (
    <Stack gap="large">
      <PageHead title={t("Invoice Approvals")} />
      {Boolean(error) && <ErrorBox error={error} />}
      {!query.data.approvals.length && <EmptyState title={t("Nothing waits for you")} text={t("Invoices you are asked to approve show up here.")} />}
      {query.data.approvals.map((approval) => {
        const mine = approval.stages.find((s) => s.stage_number === approval.current_stage + 1)?.approver_id === me.user.id;
        return (
          <Card key={approval.id} actions={<Link to={`/invoices/${approval.invoice_id}`}>{t("Open invoice")}</Link>}>
            <Row between>
              <span>
                <strong data-raw="">{approval.invoice_number}</strong> · <span data-raw="">{approval.client_name}</span>
                <br />
                <span className="muted">
                  {t("Stage {stage} of {total}", { stage: approval.current_stage + 1, total: approval.total_stages })} · <DateText value={approval.requested_at} />
                </span>
              </span>
              {mine && (
                <Row>
                  <Button variant="primary" onClick={() => void run(() => api.post(`${approvalsApi}/${approval.id}/approve`, {}), t("Approved"))}>{t("Approve")}</Button>
                  <Button onClick={() => setRejecting(approval)}>{t("Reject")}</Button>
                </Row>
              )}
            </Row>
          </Card>
        );
      })}
      <Dialog title={t("Reject invoice")} open={rejecting !== null} onClose={() => setRejecting(null)}>
        {rejecting && (
          <Form
            fields={[{ name: "reason", label: t("Reason"), type: "textarea", required: true }]}
            submitLabel={t("Reject")}
            onCancel={() => setRejecting(null)}
            noGuard
            onSubmit={async (values) => {
              const id = rejecting.id;
              setRejecting(null);
              await run(() => api.post(`${approvalsApi}/${id}/reject`, values), t("Rejected"));
            }}
          />
        )}
      </Dialog>
    </Stack>
  );
}
