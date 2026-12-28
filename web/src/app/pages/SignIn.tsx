import { useEffect, useRef, useState, type ReactNode } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Navigate, useNavigate, useSearchParams } from "react-router";
import { api, ApiError } from "../../kit/api.ts";
import { Form } from "../../kit/form.tsx";
import { t } from "../../kit/t.ts";
import { Card, ErrorBox, LinkButton, Loading } from "../../kit/ui.tsx";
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
        <p className="bare-version muted" data-raw="">{`Time Will Bill v${__APP_VERSION__}`}</p>
      </div>
    </main>
  );
}

/** Only an address inside this program. Same rule as `safe_next` in Rust: no other host, no
 * protocol-relative address, no backslash trick, no control characters (also percent-encoded). */
export const safeNext = (next: string | null) => {
  if (!next) return "/";
  const value = next.trim();
  if (!value.startsWith("/") || value.startsWith("//") || value.startsWith("/\\")) return "/";
  let decoded = value;
  try {
    decoded = decodeURIComponent(value.replace(/%(?![0-9A-Fa-f]{2})/g, "%25"));
  } catch {
    return "/";
  }
  for (const ch of decoded) {
    const code = ch.codePointAt(0) ?? 0;
    if (code < 32 || code === 127) return "/";
  }
  if (decoded.startsWith("//") || decoded.startsWith("/\\")) return "/";
  const beforeQuery = value.split(/[?#]/)[0] ?? value;
  if (beforeQuery.includes("://")) return "/";
  return value;
};

/** GET /api/v1/auth/providers, as the sso area gives it. */
interface Providers {
  auth_method: string;
  includes_local: boolean;
  includes_ldap: boolean;
  includes_oidc: boolean;
  includes_saml: boolean;
  requires_password_form: boolean;
  allows_passwordless_login: boolean;
  forgot_password_available: boolean;
  oidc_configured: boolean;
  ldap_enabled: boolean;
  saml_enabled: boolean;
}

/** A program without the sso area: the local password form. */
const LOCAL_ONLY: Providers = {
  auth_method: "local",
  includes_local: true,
  includes_ldap: false,
  includes_oidc: false,
  includes_saml: false,
  requires_password_form: true,
  allows_passwordless_login: false,
  forgot_password_available: true,
  oidc_configured: false,
  ldap_enabled: false,
  saml_enabled: false,
};

/** What went wrong at the sign-in service, in words for people. */
function ssoErrorText(code: string): string | null {
  switch (code) {
    case "sso_unreachable":
      return t("Could not reach the single sign-on provider. Try again, or use your password below.");
    case "sso_not_configured":
    case "saml_not_configured":
      return t("Single sign-on is not set up yet. Please contact your office administrator.");
    case "sso_disabled":
    case "saml_not_enabled":
      return t("Single sign-on is turned off. Use your user name and password below.");
    case "sso_state":
      return t("Sign-in took too long. Please try again.");
    case "sso_denied":
      return t("Sign-in was cancelled. Try again.");
    case "sso_failed":
    case "sso_token":
    case "saml_failed":
    case "inactive":
      return t("Sign-in did not work. Try again, or contact your office administrator.");
    default:
      return t("Sign-in did not work. Please try again.");
  }
}

export default function SignIn() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const [params] = useSearchParams();
  const [step, setStep] = useState<"password" | "code" | "forgot" | "sent">("password");
  const [login, setLogin] = useState({ username: "", password: "" });
  const [localForm, setLocalForm] = useState(false);
  // The one-time administrator link from `twb setup-link` carries its code behind "#".
  const [recovery] = useState(() => {
    const code = new URLSearchParams(location.hash.slice(1)).get("recovery") ?? "";
    if (code) history.replaceState(history.state, "", location.pathname + location.search);
    return code;
  });
  const [recovering, setRecovering] = useState(Boolean(recovery));
  const [recoveryError, setRecoveryError] = useState<string | null>(null);
  const recoveryStarted = useRef(false);
  useEffect(() => {
    // The link works once: send it once, also when React runs the effect twice in development.
    if (!recovery || recoveryStarted.current) return;
    recoveryStarted.current = true;
    (async () => {
      try {
        await api.postOpen("/api/v1/auth/recovery", { code: recovery });
        client.clear();
        await navigate("/", { replace: true });
      } catch (e) {
        setRecoveryError(
          e instanceof Error ? e.message : t("This sign-in link is not valid or has expired. Ask an administrator to make a new one on the computer that runs Time Will Bill."),
        );
        setRecovering(false);
      }
    })();
  }, [recovery, client, navigate]);
  const setup = useQuery({ queryKey: ["setup"], queryFn: () => api.get<{ needed: boolean }>("/api/v1/setup/state") });
  const ready = useOfficeLanguage();
  const providers = useQuery({
    queryKey: ["auth", "providers"],
    queryFn: () => api.get<Providers>("/api/v1/auth/providers"),
    retry: false,
  });
  if (!ready) return <Loading />;
  if (recovering) {
    return (
      <Bare title={t("Sign in")}>
        <Loading />
      </Bare>
    );
  }
  if (setup.data?.needed) return <Navigate to="/setup" replace />;

  const next = safeNext(params.get("next"));
  const errorCode = params.get("error");
  const info = providers.data ?? (providers.error ? LOCAL_ONLY : null);
  if (!info) {
    return (
      <Bare title={t("Sign in")}>
        <ErrorBox error={setup.error} retry={() => void setup.refetch()} />
        <Loading />
      </Bare>
    );
  }
  const errorText = recoveryError ?? (errorCode ? ssoErrorText(errorCode) : null);
  const showPassword = info.requires_password_form || info.allows_passwordless_login || localForm;
  const collectPassword = info.requires_password_form || localForm;
  const withNext = (path: string) => (next !== "/" ? `${path}?next=${encodeURIComponent(next)}` : path);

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
    await navigate(next, { replace: true });
  };

  return (
    <Bare title={step === "forgot" || step === "sent" ? t("Forgot your password?") : t("Sign in")}>
      <ErrorBox error={setup.error} retry={() => void setup.refetch()} />
      {errorText && (
        <div className="error-box" role="alert">
          <span>{errorText}</span>
        </div>
      )}
      <Card>
        {step === "password" && showPassword && (
          <Form
            noGuard
            key={collectPassword ? "password" : "username"}
            fields={[
              { name: "username", label: t("Username"), type: "text", required: true, autoComplete: "username" },
              ...(collectPassword
                ? ([{ name: "password", label: t("Password"), type: "password", required: true, autoComplete: "current-password" }] as const)
                : []),
            ]}
            submitLabel={t("Sign in")}
            onSubmit={async (values) => {
              const body = { username: String(values.username ?? ""), password: String(values.password ?? "") };
              setLogin(body);
              await signIn(body);
            }}
          >
            {info.includes_ldap && <p className="muted">{t("LDAP authentication is enabled")}</p>}
          </Form>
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
        {step === "password" && (info.includes_oidc || info.includes_saml) && (
          <div className="stack small">
            {showPassword && <p className="muted" role="separator">{t("Or continue with")}</p>}
            {info.includes_oidc && (
              <a className="btn" href={withNext("/login/oidc")}>
                {t("Sign in with OpenID Connect")}
              </a>
            )}
            {info.includes_saml && (
              <a className="btn" href={withNext("/auth/saml/login")}>
                {t("Sign in with SAML")}
              </a>
            )}
            {!showPassword && !localForm && (
              <button type="button" className="link-btn" onClick={() => setLocalForm(true)}>
                {t("Sign in with your password")}
              </button>
            )}
          </div>
        )}
        {step === "password" && info.allows_passwordless_login && (
          <p className="muted">{t("Only your user name is needed on this program.")}</p>
        )}
      </Card>
      {step === "password" && collectPassword && info.forgot_password_available && (
        <button type="button" className="link-btn" onClick={() => setStep("forgot")}>
          {t("Forgot your password?")}
        </button>
      )}
      {(step === "password" || step === "sent") && !info.requires_password_form && localForm && (
        <button type="button" className="link-btn" onClick={() => setLocalForm(false)}>
          {t("Back to single sign-on")}
        </button>
      )}
      {step === "sent" && (
        <button type="button" className="link-btn" onClick={() => setStep("password")}>
          {t("Back to sign in")}
        </button>
      )}
      {step === "forgot" && <LinkButton to="/sign-in">{t("Back to sign in")}</LinkButton>}
    </Bare>
  );
}
