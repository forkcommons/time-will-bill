import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  ErrorBox,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  today,
  useToast,
  type Field,
  type Page,
  type Values,
} from "../../kit";
import { timeOffApi } from "./parts.tsx";
import type { CalendarReply, CompanyHoliday, CountriesReply, ImportReply } from "./types/index.ts";

export default function Holidays() {
  const client = useQueryClient();
  const toast = useToast();
  const year = today().slice(0, 4);
  const [asking, setAsking] = useState<CompanyHoliday | null>(null);
  const [manualKey, setManualKey] = useState(0);

  const countries = useQuery({
    queryKey: ["time_off", "holiday-countries"],
    queryFn: () => api.get<CountriesReply>(`${timeOffApi}/holidays/countries`),
  });

  const defaults: Values = { country: "", region: "", start_date: `${year}-01-01`, end_date: `${year}-12-31` };
  const [importValues, setImportValues] = useState<Values>(defaults);
  const country = String(importValues.country ?? "");
  const region = String(importValues.region ?? "");
  const start = String(importValues.start_date ?? "");
  const end = String(importValues.end_date ?? "");
  const selected = countries.data?.countries.find((c) => c.code === country);

  const preview = useQuery({
    queryKey: ["time_off", "holiday-calendar", country, region, start, end],
    queryFn: () =>
      api.get<CalendarReply>(`${timeOffApi}/holidays/calendar`, {
        country,
        region: region || null,
        start_date: start,
        end_date: end,
      }),
    enabled: Boolean(country && start && end && end >= start),
  });

  const importFields = (): Field[] => {
    const list: Field[] = [
      {
        name: "country",
        label: t("Country"),
        type: "choice",
        required: true,
        options: (countries.data?.countries ?? []).map((c) => ({ value: c.code, label: c.name })),
        placeholder: t("Choose a country"),
      },
    ];
    if (selected && selected.regions.length > 0) {
      list.push({
        name: "region",
        label: t("Region"),
        type: "choice",
        options: selected.regions.map((r) => ({ value: r.code, label: r.name })),
        placeholder: t("Whole country"),
      });
    }
    list.push(
      { name: "start_date", label: t("From"), type: "date", required: true },
      { name: "end_date", label: t("To"), type: "date", required: true },
    );
    return list;
  };

  const manualFields = (): Field[] => [
    { name: "name", label: t("Name"), type: "text", required: true, maxLength: 120, placeholder: t("For example: Office day") },
    { name: "start_date", label: t("From"), type: "date", required: true },
    { name: "end_date", label: t("To"), type: "date", required: true },
    { name: "region", label: t("Company region (optional)"), type: "text", maxLength: 50 },
    { name: "enabled", label: t("Enabled"), type: "switch" },
  ];

  const addHoliday = async (values: Values) => {
    await api.post(`${timeOffApi}/holidays`, values);
    toast(t("Holiday created."));
    setManualKey((n) => n + 1);
    await client.invalidateQueries({ queryKey: ["time_off"] });
  };

  const runImport = async (values: Values) => {
    const result = await api.post<ImportReply>(`${timeOffApi}/holidays/import`, values);
    toast(t("Holidays imported: {created} new, {skipped} already there.", { created: result.created, skipped: result.skipped }));
    await client.invalidateQueries({ queryKey: ["time_off"] });
  };

  const remove = async () => {
    if (!asking) return;
    await api.del(`${timeOffApi}/holidays/${asking.id}`);
    toast(t("Holiday deleted."));
    await client.invalidateQueries({ queryKey: ["time_off"] });
    await client.invalidateQueries({ queryKey: ["time_off_holidays"] });
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Holidays")}
        sub={t("Company holidays are days without work. Pick a country to get its public holidays.")}
        back={{ to: "/time-off", label: t("Time off") }}
      />
      <Card title={t("Add a holiday")}>
        <Form
          key={manualKey}
          fields={manualFields()}
          values={{ enabled: true }}
          submitLabel={t("Add holiday")}
          onSubmit={addHoliday}
        />
      </Card>
      <Card title={t("Pick a country")}>
        <Stack>
          <ErrorBox error={countries.error} retry={() => void countries.refetch()} />
          {countries.isPending && <Loading />}
          {countries.data && (
            <Form
              key={country}
              fields={importFields()}
              values={importValues}
              submitLabel={t("Import holidays")}
              onChange={(values) => {
                setImportValues((old) => {
                  const next = { ...values };
                  if (String(next.country ?? "") !== String(old.country ?? "")) next.region = "";
                  return next;
                });
              }}
              onSubmit={runImport}
            />
          )}
          {country && start && end && end >= start && (
            <Stack>
              <h3>{t("Holidays in this range")}</h3>
              <ErrorBox error={preview.error} retry={() => void preview.refetch()} />
              {preview.isPending && <Loading />}
              {preview.data && preview.data.holidays.length === 0 && (
                <p className="muted">{t("No holidays in this range.")}</p>
              )}
              {preview.data && preview.data.holidays.length > 0 && (
                <div className="table-wrap">
                  <table className="cards">
                    <thead>
                      <tr>
                        <th scope="col">{t("Date")}</th>
                        <th scope="col">{t("Name")}</th>
                        <th scope="col">{t("Region")}</th>
                      </tr>
                    </thead>
                    <tbody>
                      {preview.data.holidays.map((h) => (
                        <tr key={`${h.date}-${h.name}`}>
                          <td data-label={t("Date")}><DateText value={h.date} /></td>
                          <td data-label={t("Name")}><Data>{h.name}</Data></td>
                          <td data-label={t("Region")}>{h.region ? <Data>{h.region}</Data> : <span className="muted">—</span>}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Stack>
          )}
        </Stack>
      </Card>
      <Card title={t("Company holidays")}>
        <DataTable<CompanyHoliday>
          id="time_off_holidays"
          load={(params) => api.get<Page<CompanyHoliday>>(`${timeOffApi}/holidays`, params)}
          filters={[
            { name: "start_date", label: t("From"), type: "date" },
            { name: "end_date", label: t("To"), type: "date" },
          ]}
          columns={[
            { id: "name", label: t("Name"), sort: true, render: (h) => <span data-raw="">{h.name}</span> },
            {
              id: "start_date",
              label: t("Dates"),
              sort: true,
              render: (h) => (
                <>
                  <DateText value={h.start_date} /> – <DateText value={h.end_date} />
                </>
              ),
            },
            { id: "region", label: t("Region"), render: (h) => (h.region ? <span data-raw="">{h.region}</span> : <span className="muted">—</span>) },
            {
              id: "enabled",
              label: t("Status"),
              render: (h) => <Badge tone={h.enabled ? "good" : "neutral"}>{h.enabled ? t("Enabled") : t("Disabled")}</Badge>,
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (h) => <Button small variant="danger" onClick={() => setAsking(h)}>{t("Delete")}</Button>,
            },
          ]}
          empty={{
            title: t("No company holidays yet"),
            text: t("Add a holiday above, or import the holidays of a country."),
          }}
        />
      </Card>
      <ConfirmDelete
        open={asking !== null}
        title={t("Delete holiday")}
        lost={t("The holiday is deleted and is no longer a day without work.")}
        onClose={() => setAsking(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
