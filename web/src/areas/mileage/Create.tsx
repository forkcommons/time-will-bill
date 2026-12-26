import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Facts, Form, Money, PageHead, Stack, t, today, useSettings, useToast, type Values } from "../../kit";
import { mileageFields } from "./fields.ts";
import { mileageApi } from "./parts.tsx";
import type { MileageEntry } from "./types/index.ts";

export default function MileageCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const settings = useSettings();
  const [shown, setShown] = useState<Values>({});
  const distance = Number(shown.distance_km ?? 0) || 0;
  const rate = Number(shown.rate_per_km ?? 0) || 0;
  const amount = distance * rate * (shown.is_round_trip ? 2 : 1);
  const currency = String(shown.currency_code || settings.currency || "EUR");

  const create = async (values: Values) => {
    const reply = await api.post<{ mileage: MileageEntry }>(mileageApi, values);
    await client.invalidateQueries({ queryKey: ["mileage"] });
    toast(t("Mileage entry created successfully"));
    await navigate(`/mileage/${reply.mileage.id}`);
  };

  return (
    <>
      <PageHead
        title={t("New Mileage Entry")}
        sub={t("Record a new vehicle mileage entry")}
        back={{ to: "/mileage", label: t("Mileage") }}
      />
      <Card>
        <Stack>
          <Form
            fields={mileageFields(true)}
            values={{
              trip_date: today(settings.timezone),
              currency_code: currency,
              rate_per_km: "0.30",
              create_expense: true,
              is_round_trip: false,
            }}
            submitLabel={t("Create Mileage Entry")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/mileage")}
            onChange={setShown}
            onSubmit={create}
          />
          <Facts
            items={[[t("Calculated Amount"), <Money value={amount} currency={currency} />]]}
          />
        </Stack>
      </Card>
    </>
  );
}
