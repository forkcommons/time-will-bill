// Kiosk sign-in (old /kiosk/login): a grid of active people, then the password.
import { useRef, useState, type FormEvent } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "react-router";
import { api, Button, Card, ErrorBox, Loading, t } from "../../kit";
import type { KioskLoginPeople } from "./types/index.ts";
import "./kiosk.css";

export default function KioskLogin() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const passwordRef = useRef<HTMLInputElement>(null);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const info = useQuery({
    queryKey: ["kiosk", "login-people"],
    queryFn: () => api.get<KioskLoginPeople>("/api/v1/kiosk/login/people"),
    retry: false,
  });

  const pick = (name: string) => {
    setUsername(name);
    setError(null);
    requestAnimationFrame(() => passwordRef.current?.focus());
  };

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await api.postOpen("/api/v1/kiosk/login", { username, password });
      client.clear();
      await navigate("/kiosk", { replace: true });
    } catch (e) {
      setError(e instanceof Error ? e.message : t("Something went wrong. Please try again."));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="bare">
      <div className="bare-box">
        <p className="brand">
          <img src="/mark.svg" alt="" width="40" height="40" />
          <span data-raw="">Time Will Bill</span>
        </p>
        <h1>{t("Kiosk sign-in")}</h1>
        <ErrorBox error={info.error} retry={() => void info.refetch()} />
        {info.isPending && <Loading />}
        {info.data && !info.data.enabled && (
          <Card>
            <p role="status">{t("Kiosk mode is not enabled. Please contact an administrator.")}</p>
          </Card>
        )}
        {info.data && info.data.enabled && info.data.sso_only && (
          <Card>
            <p role="status">{t("Kiosk login is not available with SSO-only authentication.")}</p>
          </Card>
        )}
        {info.data && info.data.enabled && !info.data.sso_only && (
          <Card>
            <p className="muted">{t("Select your username to continue")}</p>
            {info.data.people.length > 0 && (
              <div className="grid kiosk-people" role="group" aria-label={t("People")}>
                {info.data.people.map((person) => (
                  <button
                    key={person.id}
                    type="button"
                    className={`btn${username === person.username ? " primary" : ""}`}
                    aria-pressed={username === person.username}
                    onClick={() => pick(person.username)}
                  >
                    <span data-raw="">{person.username}</span>
                  </button>
                ))}
              </div>
            )}
            <form className="form" onSubmit={submit}>
              <div className="field">
                <label htmlFor="kiosk-username">{t("Username")}</label>
                <input
                  id="kiosk-username"
                  type="text"
                  autoComplete="username"
                  autoCapitalize="none"
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                  required
                />
              </div>
              {info.data.requires_password && (
                <div className="field">
                  <label htmlFor="kiosk-password">{t("Password")}</label>
                  <input
                    id="kiosk-password"
                    ref={passwordRef}
                    type="password"
                    autoComplete="current-password"
                    value={password}
                    onChange={(e) => setPassword(e.target.value)}
                  />
                </div>
              )}
              {error && (
                <div className="error-box" role="alert">
                  <span>{error}</span>
                </div>
              )}
              <div className="row end form-actions">
                <Button type="submit" variant="primary" disabled={busy || !username.trim()}>
                  {t("Sign in")}
                </Button>
              </div>
            </form>
          </Card>
        )}
        <Link className="link-btn" to="/sign-in">{t("Standard Login")}</Link>
      </div>
    </main>
  );
}
