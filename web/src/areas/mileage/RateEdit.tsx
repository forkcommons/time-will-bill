import { useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { api, Card, ErrorBox, Form, Loading, PageHead, t, useToast, useSettings, type Values } from "../../kit";
import { rateFields } from "./fields.ts";
import { ratesApi } from "./parts.tsx";
import { useRate } from "./hooks.ts";
import type { PerDiemRate } from "./types/index.ts";

export default function RateEdit() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const { id } = useParams();
  const editing = Boolean(id);
  const query = useRate();
  if (editing && !query.data) {
    return query.error ? <ErrorBox error={query.error} /> : <Loading />;
  }
  const rate: PerDiemRate | undefined = editing ? query.data : undefined;

  const save = async (values: Values) => {
    if (rate) {
      await api.put(`${ratesApi}/${rate.id}`, values);
      toast(t("Per diem rate updated successfully"));
    } else {
      await api.post(ratesApi, values);
      toast(t("Per diem rate created successfully"));
    }
    await client.invalidateQueries({ queryKey: ["rates"] });
    await navigate("/per-diem/rates");
  };

  return (
    <>
      <PageHead
        title={rate ? t("Edit Per Diem Rate") : t("New Per Diem Rate")}
        sub={rate ? t("Update rate details") : t("Create a new per diem rate")}
        back={{ to: "/per-diem/rates", label: t("Rates") }}
      />
      <Card>
        <Form
          fields={rateFields()}
          values={
            rate
              ? { ...rate }
              : {
                  currency_code: settings.currency ?? "EUR",
                  is_active: true,
                }
          }
          submitLabel={rate ? t("Update Rate") : t("Create Rate")}
          cancelLabel={t("Cancel")}
          onCancel={() => void navigate("/per-diem/rates")}
          onSubmit={save}
        />
      </Card>
    </>
  );
}
