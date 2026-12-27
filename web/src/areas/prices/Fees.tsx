import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, DateText, Dialog, EmptyState, ErrorBox, Facts, Form, LinkButton, Loading, Money,
  PageHead, Row, Stack, t, useMe, useToast,
} from "../../kit";
import { useProject } from "./parts.tsx";
import type { Fee } from "./types/index.ts";

function FeeDialog({ projectId, fee, monthly, onClose }: { projectId: number; fee?: Fee; monthly?: boolean; onClose: () => void }) {
  const client = useQueryClient();
  const me = useMe();
  const seePrices = me.user.is_admin || me.permissions.includes("see_prices");
  const toast = useToast();
  const fields = monthly
    ? [
        { name: "name", label: t("Name"), type: "text" as const, required: true, maxLength: 200 },
        { name: "amount", label: t("Amount"), type: "money" as const, required: seePrices },
        { name: "first_date", label: t("First Date"), type: "date" as const, required: true },
        { name: "months", label: t("Number of Months"), type: "number" as const, required: true, presets: ["3", "12"].map((n) => ({ label: n, value: n })) },
      ]
    : [
        { name: "name", label: t("Name"), type: "text" as const, required: true, maxLength: 200 },
        { name: "fee_date", label: t("Date"), type: "date" as const, required: true },
        { name: "amount", label: t("Amount"), type: "money" as const, required: seePrices },
      ];
  return (
    <Dialog open title={fee ? t("Edit Fee") : monthly ? t("Add Monthly Fees") : t("Add Fee")} onClose={onClose}>
      <Form
        fields={fields}
        values={fee ? { name: fee.name, fee_date: fee.fee_date, amount: fee.amount } : undefined}
        submitLabel={fee ? t("Save") : monthly ? t("Add monthly fees") : t("Add fee")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          const body = monthly ? { ...values, months: Number(values.months) } : values;
          if (fee) await api.put(`/api/v1/projects/${projectId}/fees/${fee.id}`, body);
          else if (monthly) await api.post(`/api/v1/projects/${projectId}/fees/monthly`, body);
          else await api.post(`/api/v1/projects/${projectId}/fees`, body);
          await client.invalidateQueries({ queryKey: ["projects", "one"] });
          toast(fee ? t("Fee saved") : t("Fee added"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectFees() {
  const { id = "" } = useParams();
  const projectId = Number(id);
  const client = useQueryClient();
  const toast = useToast();
  const detail = useProject();
  const [dialog, setDialog] = useState<{ fee?: Fee; monthly?: boolean } | null>(null);
  const [deleting, setDeleting] = useState<Fee | null>(null);
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  const fees = detail.data.fees;
  const refresh = () => client.invalidateQueries({ queryKey: ["projects", "one"] });
  const remove = async () => {
    if (!deleting) return;
    await api.del(`/api/v1/projects/${projectId}/fees/${deleting.id}`);
    toast(t("Fee deleted"));
    setDeleting(null);
    await refresh();
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Fixed Fees")}
        sub={<span data-raw="">{project.name}</span>}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={
          <>
            <LinkButton to={`/projects/${id}`} small>{t("Project")}</LinkButton>
            {project.can_edit && project.is_fixed_fee && (
              <>
                <Button onClick={() => setDialog({ monthly: true })}>{t("Add Monthly Fees")}</Button>
                <Button variant="primary" onClick={() => setDialog({})}>{t("Add Fee")}</Button>
              </>
            )}
          </>
        }
      />
      <ErrorBox error={detail.error} />
      <Card title={t("Fixed Fees")}>
        <Facts items={[[t("Total"), <Money value={detail.data.fees_total} />], [t("Fees"), <span data-fmt="">{fees.length}</span>]]} />
        {!project.is_fixed_fee ? (
          <p className="muted">{t("Fees are for fixed fee projects.")}</p>
        ) : !fees.length ? (
          <EmptyState title={t("No fixed fees yet")} text={t("Add the fees that this project bills.")} />
        ) : (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Name")}</th>
                <th scope="col">{t("Date")}</th>
                <th scope="col" className="end">{t("Amount")}</th>
                <th scope="col">{t("State")}</th>
                {project.can_edit && <th scope="col">{t("Change")}</th>}
              </tr>
            </thead>
            <tbody>
              {fees.map((fee) => (
                <tr key={fee.id}>
                  <td data-label={t("Name")} data-raw="">{fee.name}</td>
                  <td data-label={t("Date")}><DateText value={fee.fee_date} /></td>
                  <td data-label={t("Amount")} className="end"><Money value={fee.amount} /></td>
                  <td data-label={t("State")}>{fee.is_billed ? (fee.invoice_number ? <span data-raw="">{fee.invoice_number}</span> : t("Billed")) : t("Not billed")}</td>
                  {project.can_edit && (
                    <td data-label={t("Change")}>
                      {!fee.is_billed && (
                        <Row>
                          <Button small onClick={() => setDialog({ fee })}>{t("Edit")}</Button>
                          <Button small variant="danger" onClick={() => setDeleting(fee)}>{t("Delete")}</Button>
                        </Row>
                      )}
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {dialog && <FeeDialog projectId={projectId} fee={dialog.fee} monthly={dialog.monthly} onClose={() => setDialog(null)} />}
      <ConfirmDelete open={deleting !== null} title={t("Delete Fee")} lost={t("This fee is removed from the project.")} onClose={() => setDeleting(null)} onDelete={remove} />
    </Stack>
  );
}
