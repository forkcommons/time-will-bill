// First start: office name, first administrator, currency and time zone.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate } from "react-router";
import { api, ApiError } from "../../kit/api.ts";
import { Form, type Field, type Values } from "../../kit/form.tsx";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, Loading } from "../../kit/ui.tsx";
import { Bare } from "./SignIn.tsx";

const list = (kind: "currency" | "timeZone") => Intl.supportedValuesOf(kind).map((v) => ({ value: v, label: v }));

export default function Setup() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const [step, setStep] = useState(0);
  const [values, setValues] = useState<Values>({ currency: "EUR", timezone: Intl.DateTimeFormat().resolvedOptions().timeZone });
  const [done, setDone] = useState(false);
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
  if (state.isPending) return <Loading />;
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
    client.clear();
    await navigate("/", { replace: true });
  };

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
