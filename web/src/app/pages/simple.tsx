// Not found, no permission, something broke, the start page and "Your settings".
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useParams, useRouteError } from "react-router";
import { api } from "../../kit/api.ts";
import { useWidgets } from "../../kit/area.ts";
import { allowed, useMe } from "../../kit/me.ts";
import { useToast } from "../../kit/overlay.tsx";
import { SettingsPage } from "../../kit/settings.tsx";
import { LANGUAGES, t } from "../../kit/t.ts";
import { Button, Card, EmptyState, Grid, LinkButton, PageHead, Stack } from "../../kit/ui.tsx";
import { settingsPages } from "../areas.ts";
import { usePrefs, type Theme } from "../prefs.ts";

export function NotFound() {
  return (
    <EmptyState page title={t("Page not found")} text={t("The address may be old, or the page was removed.")}>
      <LinkButton to="/" variant="primary">{t("Go to the start page")}</LinkButton>
    </EmptyState>
  );
}

export function NoPermission() {
  return (
    <EmptyState page title={t("No permission")} text={t("You may not open this page. Ask your office administrator if you need it.")}>
      <LinkButton to="/" variant="primary">{t("Go to the start page")}</LinkButton>
    </EmptyState>
  );
}

export function Broken() {
  console.error(useRouteError());
  return (
    <EmptyState page title={t("Something went wrong")} text={t("Reload the page. If it happens again, tell your office administrator.")}>
      <Button variant="primary" onClick={() => location.reload()}>{t("Reload")}</Button>
    </EmptyState>
  );
}

export function Home() {
  const me = useMe();
  const widgets = useWidgets("dashboard");
  return (
    <>
      <PageHead title={t("Hello, {name}", { name: me.user.name })} />
      {widgets.length ? (
        <Grid min={20}>{widgets.map((w) => <w.component key={w.id} />)}</Grid>
      ) : (
        <EmptyState title={t("Nothing here yet")} text={t("Choose a page in the menu.")} />
      )}
    </>
  );
}

export function YourSettings() {
  const me = useMe();
  const { theme, setTheme, language, setLanguage } = usePrefs();
  const pages = settingsPages.filter((p) => p.scope === "you" && allowed(me, p));
  return (
    <>
      <PageHead title={t("Your settings")} />
      <Stack>
        <Card title={t("Look and language")}>
          <div className="form">
            <label className="field">
              <span>{t("Light or dark")}</span>
              <select value={theme} onChange={(e) => setTheme(e.target.value as Theme)}>
                <option value="system">{t("Like the system")}</option>
                <option value="light">{t("Light")}</option>
                <option value="dark">{t("Dark")}</option>
              </select>
            </label>
            <label className="field">
              <span>{t("Language")}</span>
              <select value={language} data-raw="" onChange={(e) => setLanguage(e.target.value)}>
                {Object.entries(LANGUAGES).map(([code, name]) => <option key={code} value={code}>{name}</option>)}
              </select>
            </label>
          </div>
        </Card>
        {pages.length > 0 && (
          <Card title={t("More settings")}>
            <ul>{pages.map((p) => <li key={p.id}><Link to={`/settings/${p.id}`}>{t(p.title)}</Link></li>)}</ul>
          </Card>
        )}
        <MenuSwitchesCard />
        <Card title={t("Keys")}>
          <Link to="/settings/keyboard-shortcuts">{t("Keyboard shortcuts")}</Link>
        </Card>
      </Stack>
    </>
  );
}

interface Switch {
  key: string;
  label: string;
  value: boolean;
}

/** The menu switches (`ui_show_*`) that the areas declare, for this person alone. */
function MenuSwitchesCard() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({
    queryKey: ["menu-switches"],
    queryFn: () => api.get<{ switches: Switch[] }>("/api/v1/settings/menu"),
  });
  const save = async (key: string, value: boolean) => {
    try {
      await api.put("/api/v1/settings/menu", { [key]: value });
      await Promise.all([
        client.invalidateQueries({ queryKey: ["menu-switches"] }),
        client.invalidateQueries({ queryKey: ["me"] }),
      ]);
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const switches = query.data?.switches ?? [];
  if (!switches.length) return null;
  return (
    <Card title={t("Menu")}>
      <Stack gap="small">
        {switches.map((s) => (
          <label key={s.key} className="check switch">
            <input type="checkbox" role="switch" checked={s.value} onChange={(e) => void save(s.key, e.target.checked)} />
            <span>{t(s.label)}</span>
          </label>
        ))}
      </Stack>
    </Card>
  );
}

export function SettingsRoute() {
  const me = useMe();
  const { id } = useParams();
  const page = settingsPages.find((p) => p.id === id);
  if (!page) return <NotFound />;
  return allowed(me, page) ? <SettingsPage key={page.id} page={page} /> : <NoPermission />;
}
