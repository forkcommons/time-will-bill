import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, DateText, Dialog, EmptyState, ErrorBox, Form, LinkButton, Loading, Money, PageHead, Row,
  Stack, t, useMe, useToast,
} from "../../kit";
import { usePeople, useProject } from "./parts.tsx";
import type { RateOverride } from "./types/index.ts";

function RateDialog({ projectId, rate, people, onClose }: { projectId: number; rate?: RateOverride; people: { id: number; name: string }[]; onClose: () => void }) {
  const client = useQueryClient();
  const me = useMe();
  const seePrices = me.user.is_admin || me.permissions.includes("see_prices");
  const toast = useToast();
  return (
    <Dialog open title={rate ? t("Edit Rate Override") : t("Add Rate Override")} onClose={onClose}>
      <Form
        fields={[
          {
            name: "user_id",
            label: t("Person"),
            type: "choice",
            options: [{ value: "", label: t("Everyone") }, ...people.map((p) => ({ value: String(p.id), label: p.name }))],
          },
          { name: "hourly_rate", label: t("Hourly Rate"), type: "money", required: seePrices },
          { name: "effective_from", label: t("Effective From"), type: "date" },
          { name: "effective_to", label: t("Effective To"), type: "date" },
        ]}
        values={
          rate
            ? {
                user_id: rate.user_id === null ? "" : String(rate.user_id),
                hourly_rate: rate.hourly_rate,
                effective_from: rate.effective_from ?? "",
                effective_to: rate.effective_to ?? "",
              }
            : {}
        }
        submitLabel={rate ? t("Save Changes") : t("Add Override")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          const body = {
            user_id: values.user_id === null || values.user_id === "" ? null : Number(values.user_id),
            hourly_rate: values.hourly_rate,
            effective_from: values.effective_from || null,
            effective_to: values.effective_to || null,
          };
          if (rate) await api.put(`/api/v1/rate-overrides/${rate.id}`, body);
          else await api.post(`/api/v1/projects/${projectId}/rate-overrides`, body);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(rate ? t("Rate override updated successfully") : t("Rate override added successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectRates() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const detail = useProject();
  const people = usePeople();
  const [dialog, setDialog] = useState<{ rate?: RateOverride } | null>(null);
  const [deleting, setDeleting] = useState<RateOverride | null>(null);
  const rates = useQuery({
    queryKey: ["projects", "rates", id],
    queryFn: () => api.get<{ rate_overrides: RateOverride[] }>(`/api/v1/projects/${id}/rate-overrides`),
  });
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  const remove = async () => {
    if (!deleting) return;
    await api.del(`/api/v1/rate-overrides/${deleting.id}`);
    toast(t("Rate override deleted successfully"));
    setDeleting(null);
    await client.invalidateQueries({ queryKey: ["projects"] });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Hourly Rate Overrides")}
        sub={<span data-raw="">{project.name}</span>}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={
          <>
            <LinkButton to={`/projects/${id}`} small>{t("Project")}</LinkButton>
            {project.can_edit && <Button variant="primary" onClick={() => setDialog({})}>{t("Add Override")}</Button>}
          </>
        }
      />
      <ErrorBox error={rates.error} />
      <Card title={t("Rates")}>
        {rates.isPending && <Loading />}
        {rates.data && !rates.data.rate_overrides.length && (
          <EmptyState title={t("No rate overrides yet")} text={t("An override sets a special hourly rate for one person or for everyone on this project.")} />
        )}
        {rates.data && rates.data.rate_overrides.length > 0 && (
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Person")}</th>
                <th scope="col" className="end">{t("Hourly Rate")}</th>
                <th scope="col">{t("Effective From")}</th>
                <th scope="col">{t("Effective To")}</th>
                {project.can_edit && <th scope="col">{t("Change")}</th>}
              </tr>
            </thead>
            <tbody>
              {rates.data.rate_overrides.map((rate) => (
                <tr key={rate.id}>
                  <td data-label={t("Person")}>{rate.user_id === null ? t("Everyone") : <span data-raw="">{rate.user_display_name ?? rate.username ?? ""}</span>}</td>
                  <td data-label={t("Hourly Rate")} className="end"><Money value={rate.hourly_rate} /></td>
                  <td data-label={t("Effective From")}>{rate.effective_from ? <DateText value={rate.effective_from} /> : t("Any time")}</td>
                  <td data-label={t("Effective To")}>{rate.effective_to ? <DateText value={rate.effective_to} /> : t("No end")}</td>
                  {project.can_edit && (
                    <td data-label={t("Change")}>
                      <Row>
                        <Button small onClick={() => setDialog({ rate })}>{t("Edit")}</Button>
                        <Button small variant="danger" onClick={() => setDeleting(rate)}>{t("Delete")}</Button>
                      </Row>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {dialog && <RateDialog projectId={project.id} rate={dialog.rate} people={people.data?.people ?? []} onClose={() => setDialog(null)} />}
      <ConfirmDelete open={deleting !== null} title={t("Delete Rate Override")} lost={t("This hourly rate override is removed.")} onClose={() => setDeleting(null)} onDelete={remove} />
    </Stack>
  );
}
