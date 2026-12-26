import { useEffect, useState, type ReactNode } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import { api, Card, Facts, Form, Money, PageHead, Stack, t, useToast, type Values } from "../../kit";
import { perDiemFields } from "./fields.ts";
import { perDiemApi, ratesApi } from "./parts.tsx";
import type { PerDiem, PerDiemRate } from "./types/index.ts";

export default function PerDiemCreate() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [values, setValues] = useState<Values>({});
  const [rate, setRate] = useState<PerDiemRate | null>(null);
  const [missing, setMissing] = useState(false);

  const country = String(values.country ?? "").trim();
  const city = String(values.city ?? "").trim();
  const date = String(values.start_date ?? "").trim();
  useEffect(() => {
    if (!country || !date) {
      setRate(null);
      setMissing(false);
      return;
    }
    let stale = false;
    api
      .get<PerDiemRate>(`${ratesApi}/search`, { country, city: city || undefined, date })
      .then(
        (found) => {
          if (!stale) {
            setRate(found);
            setMissing(false);
          }
        },
        () => {
          if (!stale) {
            setRate(null);
            setMissing(true);
          }
        },
      );
    return () => {
      stale = true;
    };
  }, [country, city, date]);

  const create = async (input: Values) => {
    const reply = await api.post<{ per_diem: PerDiem }>(perDiemApi, input);
    await client.invalidateQueries({ queryKey: ["per-diems"] });
    toast(t("Per diem claim created successfully"));
    await navigate(`/per-diem/${reply.per_diem.id}`);
  };

  return (
    <>
      <PageHead
        title={t("New Per Diem Claim")}
        sub={t("Create a new per diem claim")}
        back={{ to: "/per-diem", label: t("Per Diem") }}
      />
      <Stack>
        <Card title={t("Applicable Rate")}>
          {rate && (
            <Facts
              items={[
                [t("Location"), <span><span data-raw="">{rate.city ? `${rate.city}, ` : ""}{rate.country}</span></span>],
                [t("Full Day Rate"), <Money value={rate.full_day_rate} currency={rate.currency_code} />],
                [t("Half Day Rate"), <Money value={rate.half_day_rate} currency={rate.currency_code} />],
                ...(rate.breakfast_rate !== null
                  ? [[t("Breakfast Deduction"), <Money value={rate.breakfast_rate} currency={rate.currency_code} />] as [string, ReactNode]]
                  : []),
                ...(rate.lunch_rate !== null
                  ? [[t("Lunch Deduction"), <Money value={rate.lunch_rate} currency={rate.currency_code} />] as [string, ReactNode]]
                  : []),
                ...(rate.dinner_rate !== null
                  ? [[t("Dinner Deduction"), <Money value={rate.dinner_rate} currency={rate.currency_code} />] as [string, ReactNode]]
                  : []),
              ]}
            />
          )}
          {missing && <p>{t("No per diem rate found for this location. Please configure rates first.")}</p>}
          {!rate && !missing && <p className="muted">{t("Choose the country and the start date to see the rate.")}</p>}
        </Card>
        <Card>
          <Form
            fields={perDiemFields("create")}
            values={{ auto_calculate_days: true, create_expense: true }}
            submitLabel={t("Create Claim")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/per-diem")}
            onChange={setValues}
            onSubmit={create}
          />
        </Card>
      </Stack>
    </>
  );
}
