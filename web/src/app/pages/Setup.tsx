// First start: office name, first administrator, currency and time zone.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate } from "react-router";
import { api, ApiError } from "../../kit/api.ts";
import { Form, type Field, type Values } from "../../kit/form.tsx";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, Loading } from "../../kit/ui.tsx";
import { useOfficeLanguage } from "../officeLanguage.ts";
import { Bare } from "./SignIn.tsx";

const list = (kind: "currency" | "timeZone") => Intl.supportedValuesOf(kind).map((v) => ({ value: v, label: v }));

export default function Setup() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const [step, setStep] = useState(0);
  const [values, setValues] = useState<Values>({ currency: "EUR", timezone: Intl.DateTimeFormat().resolvedOptions().timeZone });
  const [done, setDone] = useState(false);
  const [optional, setOptional] = useState(false);
  // The setup link carries the code behind "#", which no server gets. Take it and remove it from the address bar.
  const [linkCode] = useState(() => {
    const code = new URLSearchParams(location.hash.slice(1)).get("code") ?? "";
    if (code) history.replaceState(history.state, "", location.pathname);
    return code;
  });
  const [refused, setRefused] = useState(false);
  // The link pasted into a tab that shows this page already changes only the part after "#".
  useEffect(() => {
    const again = () => location.hash.startsWith("#code=") && location.reload();
    addEventListener("hashchange", again);
    return () => removeEventListener("hashchange", again);
  }, []);
  const state = useQuery({ queryKey: ["setup"], queryFn: () => api.get<{ needed: boolean; code_required?: boolean }>("/api/v1/setup/state") });
  const ready = useOfficeLanguage();
  if (!ready || state.isPending) return <Loading />;
  if (state.data && !state.data.needed && !done) return <Navigate to="/sign-in" replace />;

  const steps: { title: string; fields: Field[] }[] = [
    {
      title: t("Your office"),
      fields: [
        { name: "office_name", label: t("Office name"), type: "text", required: true, autoComplete: "organization" },
        // Opened without the setup link, or with an old one: the person enters the code of the link.
        ...(state.data?.code_required && (!linkCode || refused) ? [{ name: "code", label: t("Code at the end of the setup link"), type: "text" as const, required: true }] : []),
      ],
    },
    {
      title: t("First administrator"),
      fields: [
        { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "username" },
        { name: "password", label: t("Password"), type: "password", required: true, autoComplete: "new-password" },
        { name: "password_again", label: t("Password again"), type: "password", required: true, autoComplete: "new-password" },
      ],
    },
    {
      title: t("Money and time"),
      fields: [
        { name: "currency", label: t("Currency"), type: "choice", required: true, options: list("currency") },
        { name: "timezone", label: t("Time zone"), type: "choice", required: true, options: list("timeZone") },
      ],
    },
  ];
  const current = steps[step]!;

  const next = async (entered: Values) => {
    const all: Values = { ...values, ...entered };
    setValues(all);
    if (step === 1 && all.password !== all.password_again) {
      throw new ApiError(422, "", "", { password_again: t("The passwords are not the same.") });
    }
    if (step < 2) return setStep(step + 1);
    const { password_again: _, ...rest } = all;
    const body = { ...rest, code: rest.code || linkCode };
    setDone(true);
    try {
      await api.postOpen("/api/v1/setup", body);
    } catch (e) {
      setDone(false);
      const badCode = e instanceof ApiError && "code" in e.fields;
      if (badCode) setRefused(true);
      // Go back to the step of the field that the program refused.
      const at = badCode ? 0 : e instanceof ApiError ? steps.findIndex((s) => s.fields.some((f) => f.name in e.fields)) : -1;
      if (at >= 0) setStep(at);
      throw e;
    }
    await api.postOpen("/api/v1/auth/login", { username: all.username, password: all.password });
    // After the three steps: the other choices of the old wizard, which may be done later.
    setOptional(true);
  };

  const optionalFields: Field[] = [
    {
      name: "module_preset",
      label: t("What will you use Time Will Bill for?"),
      type: "choice",
      options: [
        { value: "everything", label: t("Show me everything") },
        { value: "office", label: t("A small office") },
        { value: "solo", label: t("Focus mode (just me)") },
        { value: "team", label: t("A team or agency") },
        { value: "compliance", label: t("We have compliance or audit needs") },
      ],
      help: t("Whole parts of the program are switched off for the modules you do not need. You can change this later."),
    },
    {
      name: "date_format",
      label: t("Date format"),
      type: "choice",
      options: ["YYYY-MM-DD", "MM/DD/YYYY", "DD/MM/YYYY", "DD.MM.YYYY"].map((v) => ({ value: v, label: v })),
    },
    {
      name: "time_format",
      label: t("Time format"),
      type: "choice",
      options: [
        { value: "24h", label: t("24-hour (14:30)") },
        { value: "12h", label: t("12-hour (2:30 PM)") },
      ],
    },
    { name: "rounding_minutes", label: t("Rounding interval in minutes"), type: "number", help: t("From 1 to 60 minutes.") },
    {
      name: "rounding_method",
      label: t("Rounding method"),
      type: "choice",
      options: [
        { value: "nearest", label: t("Nearest") },
        { value: "up", label: t("Round up") },
        { value: "down", label: t("Round down") },
        { value: "boundary", label: t("Start down, end up") },
      ],
    },
    { name: "idle_timeout_minutes", label: t("Idle check after minutes"), type: "number", help: t("From 1 to 480 minutes.") },
    { name: "company_address", label: t("Address"), type: "text" },
    { name: "company_phone", label: t("Office phone"), type: "text" },
    { name: "company_website", label: t("Office web site"), type: "text" },
  ];

  const saveOptional = async (entered: Values) => {
    const rounding = Math.floor(Number(entered.rounding_minutes));
    if (!(rounding >= 1 && rounding <= 60)) {
      throw new ApiError(422, "", "", { rounding_minutes: t("Enter a number from 1 to 60.") });
    }
    const idle = Math.floor(Number(entered.idle_timeout_minutes));
    if (!(idle >= 1 && idle <= 480)) {
      throw new ApiError(422, "", "", { idle_timeout_minutes: t("Enter a number from 1 to 480.") });
    }
    await api.post("/api/v1/admin/modules/preset", { preset: entered.module_preset });
    await api.put("/api/v1/settings/office", {
      date_format: entered.date_format,
      time_format: entered.time_format,
    });
    await api.put("/api/v1/settings/timers", {
      rounding_minutes: String(rounding),
      rounding_method: entered.rounding_method,
      idle_timeout_minutes: String(idle),
    });
    await api.put("/api/v1/settings/company", {
      company_address: entered.company_address ?? "",
      company_phone: entered.company_phone ?? "",
      company_website: entered.company_website ?? "",
    });
    client.clear();
    await navigate("/", { replace: true });
  };

  const later = async () => {
    client.clear();
    await navigate("/", { replace: true });
  };

  if (optional) {
    return (
      <Bare title={t("A few more choices")}>
        <p className="steps">{t("This step is optional. You can change all of it later in Settings.")}</p>
        <Card title={t("Your office")}>
          <Form
            noGuard
            fields={optionalFields}
            values={{
              module_preset: "everything",
              date_format: "YYYY-MM-DD",
              time_format: "24h",
              rounding_minutes: "1",
              rounding_method: "nearest",
              idle_timeout_minutes: "30",
              company_address: "",
              company_phone: "",
              company_website: "",
            }}
            submitLabel={t("Save and finish")}
            cancelLabel={t("Later")}
            onCancel={() => void later()}
            onSubmit={saveOptional}
          />
        </Card>
      </Bare>
    );
  }

  return (
    <Bare title={t("Set up your office")}>
      <p className="steps">{t("Step {step} of {steps}", { step: step + 1, steps: 3 })}</p>
      <ErrorBox error={state.error} retry={() => void state.refetch()} />
      <Card title={current.title}>
        <Form
          noGuard
          key={step}
          fields={current.fields}
          values={values}
          submitLabel={step < 2 ? t("Next") : t("Finish")}
          cancelLabel={t("Back")}
          onCancel={step > 0 ? () => setStep(step - 1) : undefined}
          onSubmit={next}
        />
      </Card>
    </Bare>
  );
}
