import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Button, Card, ConfirmDelete, ErrorBox, Form, LinkButton, Loading, PageHead, Stack, t, useLive, useMe, useToast, type Values } from "../../kit";
import { mileageFields } from "./fields.ts";
import { chosen, mileageApi } from "./parts.tsx";
import { useMileage } from "./hooks.ts";

export default function MileageEdit() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const query = useMileage();
  const [asking, setAsking] = useState(false);
  useLive("mileage.", () => void query.refetch());
  if (!query.data) return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  const entry = query.data.mileage;

  const locked = !me.user.is_admin && (entry.status === "approved" || entry.status === "reimbursed");
  if (locked) {
    return (
      <>
        <PageHead
          title={t("Edit Mileage Entry")}
          back={{ to: `/mileage/${entry.id}`, label: t("Mileage Entry #{id}", { id: entry.id }) }}
        />
        <Card>
          <Stack>
            <p>{t("Cannot edit approved or reimbursed mileage entries")}</p>
            <div>
              <LinkButton to={`/mileage/${entry.id}`}>{t("Back to the entry")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </>
    );
  }

  const save = async (values: Values) => {
    await api.put(`${mileageApi}/${entry.id}`, values);
    await client.invalidateQueries({ queryKey: ["mileage"] });
    toast(t("Mileage entry updated successfully"));
    await navigate(`/mileage/${entry.id}`);
  };
  const remove = async () => {
    await api.post(`${mileageApi}/${entry.id}/delete`, {});
    await client.invalidateQueries({ queryKey: ["mileage"], predicate: (q) => !(q.queryKey[1] === "one" && q.queryKey[2] === String(entry.id)) });
    toast(t("Mileage entry deleted successfully"));
    await navigate("/mileage");
  };

  return (
    <>
      <PageHead
        title={t("Edit Mileage Entry")}
        sub={t("Update mileage details")}
        back={{ to: `/mileage/${entry.id}`, label: t("Mileage Entry #{id}", { id: entry.id }) }}
        actions={<Button variant="danger" onClick={() => setAsking(true)}>{t("Delete")}</Button>}
      />
      <Card>
        <Form
          fields={mileageFields(false)}
          values={{
            ...entry,
            project_id: chosen(entry.project_id, entry.project),
            client_id: chosen(entry.client_id, entry.client),
          }}
          submitLabel={t("Update Mileage")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate(`/mileage/${entry.id}`)}
          onSubmit={save}
        />
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Delete Mileage Entry")}
        lost={t("The mileage entry and its notes are lost. This cannot be undone.")}
        onClose={() => setAsking(false)}
        onDelete={remove}
      />
    </>
  );
}
