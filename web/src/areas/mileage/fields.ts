import { api, t, type Field, type Option } from "../../kit";
import { currencyOptions, mileageApi, perDiemApi, vehicleTypes } from "./parts.tsx";
import type { Choices } from "./types/index.ts";

/** Loads the active projects or clients of the office; the server names stay data. */
function choiceField(base: string, kind: "projects" | "clients", name: string, label: string): Field {
  return {
    name,
    label,
    type: "search",
    load: async (query: string): Promise<Option[]> => {
      const choices = await api.get<Choices>(`${base}/choices`);
      const list = kind === "projects" ? choices.projects : choices.clients;
      const text = query.trim().toLowerCase();
      return list
        .filter((c) => !text || c.name.toLowerCase().includes(text))
        .map((c) => ({ value: c.id, label: c.name }));
    },
  };
}

export const projectField = (base: string = mileageApi): Field =>
  choiceField(base, "projects", "project_id", t("Project"));

export const clientField = (base: string = mileageApi): Field =>
  choiceField(base, "clients", "client_id", t("Client"));

export const currencyField = (): Field => ({
  name: "currency_code",
  label: t("Currency"),
  type: "choice",
  options: currencyOptions(),
});

export function mileageFields(withCreateExpense: boolean): Field[] {
  const fields: Field[] = [
    { name: "trip_date", label: t("Trip Date"), type: "date", required: true },
    currencyField(),
    {
      name: "purpose",
      label: t("Purpose"),
      type: "text",
      required: true,
      placeholder: t("e.g., Client meeting, Site visit"),
    },
    {
      name: "description",
      label: t("Description"),
      type: "textarea",
      placeholder: t("Additional details..."),
    },
    {
      name: "start_location",
      label: t("Start Location"),
      type: "text",
      required: true,
      placeholder: t("e.g., Office, Home"),
    },
    {
      name: "end_location",
      label: t("End Location"),
      type: "text",
      required: true,
      placeholder: t("e.g., Client site, Airport"),
    },
    {
      name: "distance_km",
      label: t("Distance (km)"),
      type: "number",
      required: true,
      placeholder: "0.00",
    },
    {
      name: "rate_per_km",
      label: t("Rate per km"),
      type: "number",
      required: true,
      placeholder: "0.30",
      help: t("Standard rate: 0.30 per km"),
    },
    {
      name: "start_odometer",
      label: t("Start Odometer"),
      type: "number",
      placeholder: t("e.g., 12345"),
    },
    {
      name: "end_odometer",
      label: t("End Odometer"),
      type: "number",
      placeholder: t("e.g., 12400"),
    },
    {
      name: "is_round_trip",
      label: t("Round Trip"),
      type: "switch",
      help: t("Double the distance for return journey"),
    },
    {
      name: "vehicle_type",
      label: t("Vehicle Type"),
      type: "choice",
      options: vehicleTypes(),
      placeholder: t("Select Type"),
    },
    {
      name: "vehicle_description",
      label: t("Vehicle Make/Model"),
      type: "text",
      placeholder: t("e.g., VW Golf"),
    },
    {
      name: "license_plate",
      label: t("License Plate"),
      type: "text",
      placeholder: t("e.g., ABC-123"),
    },
    projectField(),
    clientField(),
    {
      name: "notes",
      label: t("Notes"),
      type: "textarea",
      placeholder: t("Additional notes..."),
    },
  ];
  if (withCreateExpense) {
    fields.push({
      name: "create_expense",
      label: t("Create linked expense entry"),
      type: "switch",
      help: t("Automatically create an expense record for this mileage"),
    });
  }
  return fields;
}

export function perDiemFields(mode: "create" | "edit"): Field[] {
  const fields: Field[] = [
    {
      name: "trip_purpose",
      label: t("Trip Purpose"),
      type: "text",
      required: true,
      placeholder: t("e.g., Business trip to Berlin"),
    },
    { name: "start_date", label: t("Start Date"), type: "date", required: true },
    { name: "end_date", label: t("End Date"), type: "date", required: true },
    {
      name: "country",
      label: t("Country"),
      type: "text",
      required: true,
      placeholder: t("e.g., DE, US, GB"),
      maxLength: 2,
    },
    {
      name: "city",
      label: t("City"),
      type: "text",
      placeholder: t("e.g., Berlin"),
    },
  ];
  if (mode === "create") {
    fields.push({
      name: "auto_calculate_days",
      label: t("Auto-calculate days from dates"),
      type: "switch",
    });
  }
  fields.push(
    { name: "departure_time", label: t("Departure Time"), type: "time" },
    { name: "return_time", label: t("Return Time"), type: "time" },
    { name: "full_days", label: t("Full Days"), type: "number", placeholder: "0" },
    { name: "half_days", label: t("Half Days"), type: "number", placeholder: "0" },
    { name: "breakfast_provided", label: t("Breakfasts Provided"), type: "number", placeholder: "0" },
    { name: "lunch_provided", label: t("Lunches Provided"), type: "number", placeholder: "0" },
    { name: "dinner_provided", label: t("Dinners Provided"), type: "number", placeholder: "0" },
    projectField(perDiemApi),
    clientField(perDiemApi),
    {
      name: "notes",
      label: t("Notes"),
      type: "textarea",
      placeholder: t("Additional notes..."),
    },
  );
  if (mode === "create") {
    fields.push({
      name: "create_expense",
      label: t("Create linked expense entry"),
      type: "switch",
      help: t("Automatically create an expense record for this per diem"),
    });
  }
  return fields;
}

export const rateFields = (): Field[] => [
  {
    name: "country",
    label: t("Country Code"),
    type: "text",
    required: true,
    placeholder: t("e.g., DE, US, GB"),
    maxLength: 2,
  },
  {
    name: "city",
    label: t("City"),
    type: "text",
    placeholder: t("e.g., Berlin"),
  },
  {
    name: "full_day_rate",
    label: t("Full Day Rate"),
    type: "number",
    required: true,
    placeholder: "0.00",
  },
  {
    name: "half_day_rate",
    label: t("Half Day Rate"),
    type: "number",
    required: true,
    placeholder: "0.00",
  },
  {
    name: "currency_code",
    label: t("Currency"),
    type: "choice",
    options: currencyOptions(),
  },
  {
    name: "breakfast_rate",
    label: t("Breakfast Deduction"),
    type: "number",
    placeholder: "0.00",
  },
  {
    name: "lunch_rate",
    label: t("Lunch Deduction"),
    type: "number",
    placeholder: "0.00",
  },
  {
    name: "dinner_rate",
    label: t("Dinner Deduction"),
    type: "number",
    placeholder: "0.00",
  },
  {
    name: "incidental_rate",
    label: t("Incidental Rate"),
    type: "number",
    placeholder: "0.00",
  },
  {
    name: "effective_from",
    label: t("Effective From"),
    type: "date",
    required: true,
  },
  {
    name: "effective_to",
    label: t("Effective To (optional)"),
    type: "date",
  },
  {
    name: "is_active",
    label: t("Active"),
    type: "switch",
  },
  {
    name: "notes",
    label: t("Notes"),
    type: "textarea",
    placeholder: t("Additional notes about this rate..."),
  },
];
