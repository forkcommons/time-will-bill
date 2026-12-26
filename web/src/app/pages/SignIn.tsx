import { useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate, useSearchParams } from "react-router";
import { api, ApiError } from "../../kit/api.ts";
import { Form } from "../../kit/form.tsx";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, Loading } from "../../kit/ui.tsx";
import { useOfficeLanguage } from "../officeLanguage.ts";

export function Bare({ title, children }: { title: string; children: ReactNode }) {
  return (
    <main className="bare">
      <div className="bare-box">
        <p className="brand">
          <img src="/mark.svg" alt="" width="40" height="40" />
          <span data-raw="">Time Will Bill</span>
        </p>
        <h1>{title}</h1>
        {children}
      </div>
    </main>
  );
}

/** Only an address inside this program. */
export const safeNext = (next: string | null) => (next && /^\/(?![/\\])/.test(next) ? next : "/");

export default function SignIn() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const [params] = useSearchParams();
  const [step, setStep] = useState<"password" | "code" | "forgot" | "sent">("password");
  const [login, setLogin] = useState({ username: "", password: "" });
  const setup = useQuery({ queryKey: ["setup"], queryFn: () => api.get<{ needed: boolean }>("/api/v1/setup/state") });
  const ready = useOfficeLanguage();
  if (!ready) return <Loading />;
  if (setup.data?.needed) return <Navigate to="/setup" replace />;

  const signIn = async (body: Record<string, unknown>) => {
    let reply: { second_step?: boolean } | null;
    try {
      reply = await api.postOpen("/api/v1/auth/login", body);
    } catch (e) {
      if (!(e instanceof ApiError && e.code === "second_step_required")) throw e;
      reply = { second_step: true };
    }
    if (reply?.second_step) return setStep("code");
    client.clear();
    await navigate(safeNext(params.get("next")), { replace: true });
  };

  return (
    <Bare title={step === "forgot" || step === "sent" ? t("Forgot your password?") : t("Sign in")}>
      <ErrorBox error={setup.error} retry={() => void setup.refetch()} />
      <Card>
        {step === "password" && (
          <Form
            noGuard
            key="password"
            fields={[
              { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "username" },
              { name: "password", label: t("Password"), type: "password", required: true, autoComplete: "current-password" },
            ]}
            submitLabel={t("Sign in")}
            onSubmit={async (values) => {
              setLogin(values as typeof login);
              await signIn(values);
            }}
          />
        )}
        {step === "code" && (
          <Form
            noGuard
            key="code"
            fields={[{ name: "code", label: t("Code from your sign-in app"), type: "text", required: true, autoComplete: "one-time-code" }]}
            submitLabel={t("Sign in")}
            cancelLabel={t("Back")}
            onCancel={() => setStep("password")}
            onSubmit={(values) => signIn({ ...login, ...values })}
          />
        )}
        {step === "forgot" && (
          <Form
            noGuard
            key="forgot"
            fields={[{ name: "identifier", label: t("Username or email address"), type: "text", required: true }]}
            submitLabel={t("Send reset link")}
            cancelLabel={t("Back")}
            onCancel={() => setStep("password")}
            onSubmit={async (values) => {
              await api.postOpen("/api/v1/auth/forgot", values);
              setStep("sent");
            }}
          />
        )}
        {step === "sent" && <p role="status">{t("If an account matches what you entered and email is configured, you'll receive a reset link shortly.")}</p>}
      </Card>
      {(step === "password" || step === "sent") && (
        <button type="button" className="link-btn" onClick={() => setStep(step === "sent" ? "password" : "forgot")}>
          {step === "sent" ? t("Back to sign in") : t("Forgot your password?")}
        </button>
      )}
    </Bare>
  );
}
