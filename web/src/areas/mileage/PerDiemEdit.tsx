import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, Card, ConfirmDelete, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useLive, useMe, useToast, type Values } from "../../kit";
import { perDiemFields } from "./fields.ts";
import { chosen, perDiemApi } from "./parts.tsx";
import { usePerDiem } from "./hooks.ts";

const hhmm = (value: string | null) => (value ? value.slice(0, 5) : "");

export default function PerDiemEdit() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const query = usePerDiem();
  const [asking, setAsking] = useState(false);
  useLive("per_diem.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const claim = query.data.per_diem;

  const locked = !me.user.is_admin && (claim.status === "approved" || claim.status === "reimbursed");
  if (locked) {
    return (
      <>
        <PageHead
          title={t("Edit Per Diem Claim")}
          back={{ to: `/per-diem/${claim.id}`, label: t("Per Diem Claim #{id}", { id: claim.id }) }}
        />
        <Card>
          <Stack>
            <p>{t("Cannot edit approved or reimbursed per diem claims")}</p>
            <div>
              <LinkButton to={`/per-diem/${claim.id}`}>{t("Back to the claim")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </>
    );
  }

  const save = async (values: Values) => {
    await api.put(`${perDiemApi}/${claim.id}`, values);
    await client.invalidateQueries({ queryKey: ["per-diems"] });
    toast(t("Per diem claim updated successfully"));
    await navigate(`/per-diem/${claim.id}`);
  };
  const remove = async () => {
    await api.post(`${perDiemApi}/${claim.id}/delete`, {});
    await client.invalidateQueries({ queryKey: ["per-diems"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(claim.id)) });
    toast(t("Per diem claim deleted successfully"));
    await navigate("/per-diem");
  };

  return (
    <>
      <PageHead
        title={t("Edit Per Diem Claim")}
        sub={t("Update claim details")}
        back={{ to: `/per-diem/${claim.id}`, label: t("Per Diem Claim #{id}", { id: claim.id }) }}
        actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>}
      />
      <Card>
        <Form
          fields={perDiemFields("edit")}
          values={{
            ...claim,
            departure_time: hhmm(claim.departure_time),
            return_time: hhmm(claim.return_time),
            project_id: chosen(claim.project_id, claim.project),
            client_id: chosen(claim.client_id, claim.client),
          }}
          submitLabel={t("Update Claim")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/per-diem/${claim.id}`)}
          onSubmit={save}
        />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Per Diem Claim")}
        lost={t("The per diem claim and its notes are lost. This cannot be undone.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </>
  );
}
