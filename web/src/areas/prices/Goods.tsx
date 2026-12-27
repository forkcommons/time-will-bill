import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, Dialog, EmptyState, ErrorBox, Form, LinkButton, Loading, Money, PageHead, Row,
  Stack, t, useMe, useSettings, useToast,
} from "../../kit";
import { useProject } from "./parts.tsx";
import type { Good } from "./types/index.ts";

const categories = () => [
  { value: "product", label: t("Product") },
  { value: "service", label: t("Service") },
  { value: "material", label: t("Material") },
  { value: "license", label: t("License") },
  { value: "other", label: t("Other") },
];

function GoodDialog({ projectId, good, onClose }: { projectId: number; good?: Good; onClose: () => void }) {
  const client = useQueryClient();
  const settings = useSettings();
  const toast = useToast();
  const me = useMe();
  const seePrices = me.user.is_admin || me.permissions.includes("see_prices");
  return (
    <Dialog open title={good ? t("Edit Extra Good") : t("Add Extra Good")} onClose={onClose} wide>
      <Form
        fields={[
          { name: "name", label: t("Name"), type: "text", required: true, maxLength: 200 },
          { name: "description", label: t("Description"), type: "textarea" },
          { name: "category", label: t("Category"), type: "choice", required: true, options: categories() },
          { name: "quantity", label: t("Quantity"), type: "number", required: true },
          { name: "unit_price", label: t("Unit Price"), type: "money", required: seePrices },
          { name: "sku", label: t("SKU"), type: "text", maxLength: 100 },
          { name: "billable", label: t("Billable"), type: "switch" },
          { name: "currency_code", label: t("Currency"), type: "text", maxLength: 3 },
        ]}
        values={
          good
            ? {
                name: good.name,
                description: good.description ?? "",
                category: good.category,
                quantity: good.quantity,
                unit_price: good.unit_price,
                sku: good.sku ?? "",
                billable: good.billable,
                currency_code: good.currency_code,
              }
            : { category: "product", quantity: 1, billable: true, currency_code: settings.currency ?? "EUR" }
        }
        submitLabel={good ? t("Save Changes") : t("Add Good")}
        cancelLabel={t("Cancel")}
        onCancel={onClose}
        onSubmit={async (values) => {
          if (good) await api.put(`/api/v1/projects/${projectId}/goods/${good.id}`, values);
          else await api.post(`/api/v1/projects/${projectId}/goods`, values);
          await client.invalidateQueries({ queryKey: ["projects"] });
          toast(good ? t("Extra good updated successfully") : t("Extra good added successfully"));
          onClose();
        }}
      />
    </Dialog>
  );
}

export default function ProjectGoods() {
  const { id = "" } = useParams();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const detail = useProject();
  const [dialog, setDialog] = useState<{ good?: Good } | null>(null);
  const [deleting, setDeleting] = useState<Good | null>(null);
  const goods = useQuery({
    queryKey: ["projects", "goods", id],
    queryFn: () => api.get<{ goods: Good[]; total_amount: number; billable_amount: number; count: number }>(`/api/v1/projects/${id}/goods`),
  });
  if (!detail.data) return detail.error ? <ErrorBox error={detail.error} retry={() => void detail.refetch()} /> : <Loading />;
  const project = detail.data.project;
  const remove = async () => {
    if (!deleting) return;
    await api.del(`/api/v1/projects/${id}/goods/${deleting.id}`);
    toast(t("Extra good deleted successfully"));
    setDeleting(null);
    await client.invalidateQueries({ queryKey: ["projects"] });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Extra Goods")}
        sub={<span data-raw="">{project.name}</span>}
        back={{ to: `/projects/${id}`, label: t("Project") }}
        actions={
          <>
            <LinkButton to={`/projects/${id}`} small>{t("Project")}</LinkButton>
            <Button variant="primary" onClick={() => setDialog({})}>{t("Add Good")}</Button>
          </>
        }
      />
      <ErrorBox error={goods.error} />
      <Card title={t("Goods and Services")}>
        {goods.isPending && <Loading />}
        {goods.data && (
          <>
            <Row between>
              <span>{t("Total")}: <Money value={goods.data.total_amount} /></span>
              <span>{t("Billable")}: <Money value={goods.data.billable_amount} /></span>
            </Row>
            {!goods.data.goods.length ? (
              <EmptyState title={t("No extra goods yet")} text={t("Add products or services that belong to this project.")}>
                <Button variant="primary" onClick={() => setDialog({})}>{t("Add Your First Good")}</Button>
              </EmptyState>
            ) : (
              <table className="cards">
                <thead>
                  <tr>
                    <th scope="col">{t("Name")}</th>
                    <th scope="col">{t("Category")}</th>
                    <th scope="col" className="end">{t("Quantity")}</th>
                    <th scope="col" className="end">{t("Unit Price")}</th>
                    <th scope="col" className="end">{t("Total")}</th>
                    <th scope="col">{t("Billable")}</th>
                    <th scope="col">{t("Change")}</th>
                  </tr>
                </thead>
                <tbody>
                  {goods.data.goods.map((good) => (
                    <tr key={good.id}>
                      <td data-label={t("Name")} data-raw="">{good.name}</td>
                      <td data-label={t("Category")} data-raw="">{good.category}</td>
                      <td data-label={t("Quantity")} className="end"><span data-fmt="">{good.quantity}</span></td>
                      <td data-label={t("Unit Price")} className="end"><Money value={good.unit_price} currency={good.currency_code} /></td>
                      <td data-label={t("Total")} className="end"><Money value={good.total_amount} currency={good.currency_code} /></td>
                      <td data-label={t("Billable")}>{good.billable ? t("Yes") : t("No")}</td>
                      <td data-label={t("Change")}>
                        {(me.user.is_admin || me.user.id === good.created_by) && (
                          <Row>
                            <Button small onClick={() => setDialog({ good })}>{t("Edit")}</Button>
                            <Button small variant="danger" onClick={() => setDeleting(good)}>{t("Delete")}</Button>
                          </Row>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </>
        )}
      </Card>
      {dialog && <GoodDialog projectId={project.id} good={dialog.good} onClose={() => setDialog(null)} />}
      <ConfirmDelete open={deleting !== null} title={t("Delete Extra Good")} lost={t("This good is removed from the project.")} onClose={() => setDeleting(null)} onDelete={remove} />
    </Stack>
  );
}
