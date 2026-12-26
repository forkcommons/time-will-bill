import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  allowed,
  Badge,
  Card,
  Data,
  ErrorBox,
  Facts,
  Form,
  Loading,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
} from "../../kit";
import { usePrefs } from "../../app/prefs.ts";
import type { DebugI18nReply, LanguagesReply } from "./types/index.ts";

export default function Languages() {
  const me = useMe();
  const client = useQueryClient();
  const toast = useToast();
  const { language, setLanguage } = usePrefs();
  const canManage = allowed(me, { permission: "manage_settings" });

  const languages = useQuery({
    queryKey: ["languages"],
    queryFn: () => api.get<LanguagesReply>("/api/v1/languages"),
  });
  const office = useQuery({
    queryKey: ["settings", "languages"],
    queryFn: () => api.get<{ default_locale: string }>("/api/v1/settings/languages"),
    enabled: canManage,
  });
  const debug = useQuery({
    queryKey: ["debug", "i18n"],
    queryFn: () => api.get<DebugI18nReply>("/api/v1/debug/i18n"),
    enabled: me.user.is_admin,
  });

  const change = async (next: string) => {
    try {
      await api.post("/api/v1/language", { language: next });
      await client.invalidateQueries({ queryKey: ["languages"] });
      setLanguage(next);
      toast(t("Language updated successfully"));
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };

  const list = languages.data?.languages ?? [];
  const current = languages.data?.current_locale ?? (language || "en");
  return (
    <Stack gap="large">
      <PageHead
        title={t("Languages")}
        sub={t("Choose your language and the default language of the office")}
      />
      <ErrorBox error={languages.error} retry={() => void languages.refetch()} />
      {languages.isPending && <Loading />}
      {languages.data && (
        <Card title={t("Your language")}>
          <div className="form">
            <label className="field">
              <span>{t("Language")}</span>
              <select data-raw="" value={current} onChange={(e) => void change(e.target.value)}>
                {list.map((l) => (
                  <option key={l.code} value={l.code}>{l.name}</option>
                ))}
              </select>
            </label>
            <p className="muted">{t("The change takes effect at once. Your choice is kept for your account.")}</p>
          </div>
        </Card>
      )}
      {canManage && (
        <Card title={t("Default language of the office")}>
          {office.isPending && <Loading />}
          <ErrorBox error={office.error} retry={() => void office.refetch()} />
          {office.data && (
            <Form
              fields={[
                {
                  name: "default_locale",
                  label: t("Default language"),
                  type: "choice",
                  required: true,
                  options: list.map((l) => ({ value: l.code, label: l.name })),
                  help: t("People who did not choose a language see the program in this language."),
                },
              ]}
              values={office.data}
              submitLabel={t("Save")}
              onSubmit={async (values) => {
                await api.put("/api/v1/settings/languages", values);
                await Promise.all([
                  client.invalidateQueries({ queryKey: ["settings", "languages"] }),
                  client.invalidateQueries({ queryKey: ["languages"] }),
                  client.invalidateQueries({ queryKey: ["me"] }),
                ]);
                toast(t("Saved"));
              }}
            />
          )}
        </Card>
      )}
      {languages.data && (
        <Card title={t("All languages")}>
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Language")}</th>
                <th scope="col">{t("Code")}</th>
                <th scope="col">{t("Writing")}</th>
                <th scope="col">{t("Default")}</th>
              </tr>
            </thead>
            <tbody>
              {list.map((l) => (
                <tr key={l.code}>
                  <td data-label={t("Language")}><Data>{l.name}</Data></td>
                  <td data-label={t("Code")}><Data>{l.code}</Data></td>
                  <td data-label={t("Writing")}>{l.rtl ? t("Right to left") : t("Left to right")}</td>
                  <td data-label={t("Default")}>{l.default ? <Badge tone="info">{t("Default")}</Badge> : null}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </Card>
      )}
      {me.user.is_admin && debug.data && (
        <Card title={t("Language status")}>
          <Facts
            items={[
              [t("Language now"), <Data>{debug.data.current_locale}</Data>],
              [t("Default of the office"), <Data>{debug.data.default_locale}</Data>],
              [
                t("Your language"),
                debug.data.user_language ? <Data>{debug.data.user_language}</Data> : t("Office default"),
              ],
              [t("Writing"), debug.data.rtl ? t("Right to left") : t("Left to right")],
              [t("Translation files"), <Data>{debug.data.translation_files.join(", ")}</Data>],
              [t("Norwegian Bokmål"), debug.data.nb_uses_no ? t("Uses the Norwegian file") : t("Own file")],
            ]}
          />
        </Card>
      )}
    </Stack>
  );
}
