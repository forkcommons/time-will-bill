// The frame of every page: side menu, top bar, bottom bar on a phone, and the keys.
import { Suspense, useEffect, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Navigate, NavLink, Outlet, useLocation, useNavigate } from "react-router";
import { api } from "../kit/api.ts";
import { useWidgets } from "../kit/area.ts";
import { eventToKey, isTyping, ownKey, type ShortcutConfig } from "../kit/keys.ts";
import { closeLive, useLive } from "../kit/live.ts";
import { allowed, useMe } from "../kit/me.ts";
import { MENU_GROUPS, PHONE_BAR } from "../kit/menu.ts";
import { Menu, useToast, type MenuItem } from "../kit/overlay.tsx";
import { LANGUAGES, t } from "../kit/t.ts";
import { Avatar, cx, Loading } from "../kit/ui.tsx";
import { commands, menu, settingsPages } from "./areas.ts";
import { KeysHelp, Palette } from "./Palette.tsx";
import { store, stored, usePrefs, type Theme } from "./prefs.ts";
import { entryAllowed } from "./visible.ts";

const officeEntries = settingsPages
  .filter((p) => p.scope === "office")
  .map((p) => ({ id: p.id, group: "office" as const, label: p.title, to: `/settings/${p.id}`, permission: p.permission, module: p.module }));

function useEntries() {
  const me = useMe();
  return [...menu, ...officeEntries].filter((entry) => entryAllowed(me, entry));
}

function SideMenu({ onNavigate }: { onNavigate: () => void }) {
  const me = useMe();
  const entries = useEntries();
  const [closed, setClosed] = useState<string[]>(() => (stored("twb.groups") ?? "").split(",").filter(Boolean));
  const toggle = (id: string) => {
    const next = closed.includes(id) ? closed.filter((x) => x !== id) : [...closed, id];
    setClosed(next);
    store("twb.groups", next.join(","));
  };
  return (
    <nav aria-label={t("Main menu")}>
      {MENU_GROUPS.map((group) => {
        if (group.id === "more" && me.settings.ui_show_tools === false) return null;
        const order: readonly string[] = group.order;
        const rank = (id: string) => (order.indexOf(id) + 1 || order.length + 1);
        const mine = entries.filter((e) => e.group === group.id).sort((a, b) => rank(a.id) - rank(b.id) || a.id.localeCompare(b.id));
        if (!mine.length) return null;
        const open = !closed.includes(group.id);
        return (
          <div key={group.id} className="menu-group">
            <button type="button" aria-expanded={open} onClick={() => toggle(group.id)}>
              {t(group.label)}
              <span aria-hidden="true">{open ? "−" : "+"}</span>
            </button>
            {open && (
              <ul>
                {mine.map((entry) => (
                  <li key={entry.id}>
                    <NavLink to={entry.to} onClick={onNavigate}>{t(entry.label)}</NavLink>
                  </li>
                ))}
              </ul>
            )}
          </div>
        );
      })}
    </nav>
  );
}

function PersonMenu() {
  const me = useMe();
  const { theme, setTheme, language, setLanguage } = usePrefs();
  const client = useQueryClient();
  const navigate = useNavigate();
  const toast = useToast();
  const [page, setPage] = useState<"main" | "language">("main");
  const signOut = async () => {
    try {
      const reply = await api.post<{ redirect?: string | null } | null>("/api/v1/auth/logout");
      closeLive();
      client.clear();
      // The OIDC service ends its own session too, when one is configured.
      if (reply && typeof reply === "object" && reply.redirect) {
        location.assign(reply.redirect);
        return;
      }
      await navigate("/sign-in");
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    }
  };
  const themes: [Theme, string][] = [["light", t("Light")], ["dark", t("Dark")], ["system", t("Like the system")]];
  const items: MenuItem[] = [
    { label: t("Your settings"), to: "/settings" },
    { label: t("Keyboard shortcuts"), to: "/settings/keyboard-shortcuts" },
    ...themes.map(([id, label]) => ({ label, checked: theme === id, onSelect: () => setTheme(id) })),
    { label: t("Language: {name}", { name: LANGUAGES[language] ?? language }), onSelect: () => setPage("language") },
    { label: t("Sign out"), onSelect: () => void signOut() },
  ];
  return (
    <span className="row">
      <Menu
        className="person"
        label={t("Your account")}
        items={items}
        button={
          <>
            <Avatar name={me.user.name} src={me.user.avatar_url} size={30} />
            <span className="person-name" data-raw="">{me.user.name}</span>
          </>
        }
      />
      {page === "language" && (
        <label className="filter">
          <span className="sr-only">{t("Language")}</span>
          <select autoFocus value={language} data-raw="" onBlur={() => setPage("main")} onChange={(e) => { setPage("main"); setLanguage(e.target.value); }}>
            {Object.entries(LANGUAGES).map(([code, name]) => <option key={code} value={code}>{name}</option>)}
          </select>
        </label>
      )}
    </span>
  );
}

const NAV_KEYS: [string, string, string][] = [
  ["nav_dashboard", "dashboard", "g d"],
  ["nav_projects", "projects", "g p"],
  ["nav_tasks", "tasks", "g t"],
  ["nav_reports", "reports", "g r"],
  ["nav_invoices", "invoices", "g i"],
];

/** Keys pressed one after the other ("g p") and Ctrl keys, with this person's own keys. */
function useKeys(actions: { palette: () => void; help: () => void; fold: () => void; dark: () => void }, overrides: Record<string, string>) {
  const toast = useToast();
  const me = useMe();
  const entries = useEntries();
  const navigate = useNavigate();
  const latest = useRef({ actions, overrides, entries });
  useEffect(() => {
    latest.current = { actions, overrides, entries };
  });
  useEffect(() => {
    let buffer = "";
    let timer = 0;
    const onKey = (e: globalThis.KeyboardEvent) => {
      const { actions: act, overrides: own, entries: shown } = latest.current;
      const combo = eventToKey(e);
      const paletteKeys = [ownKey(own, "global_command_palette", "ctrl+k"), ownKey(own, "global_search", "ctrl+/")];
      if (paletteKeys.includes(combo)) {
        e.preventDefault();
        buffer = "";
        return act.palette();
      }
      if (isTyping(e.target)) return;
      if (combo === ownKey(own, "global_sidebar", "ctrl+b")) {
        e.preventDefault();
        return act.fold();
      }
      if (combo === ownKey(own, "appearance_dark_mode", "ctrl+d")) {
        e.preventDefault();
        return act.dark();
      }
      const helpKey = ownKey(own, "help_shortcuts_panel", "shift+/");
      if (combo === "?" || combo === "shift+?" || combo === helpKey || (helpKey === "shift+/" && e.shiftKey && e.key === "/")) {
        e.preventDefault();
        return act.help();
      }
      if (e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key.length !== 1) return;
      const key = e.key.toLowerCase();
      buffer = buffer ? `${buffer} ${key}` : key;
      clearTimeout(timer);
      timer = window.setTimeout(() => (buffer = ""), 1000);
      const command = commands.find((c) => c.keys !== undefined && ownKey(own, c.id, c.keys) === buffer && allowed(me, c));
      if (command) {
        buffer = "";
        if (command.to) void navigate(command.to);
        else void Promise.resolve(command.run?.()).catch((e: Error) => toast(e.message, { tone: "bad" }));
        return;
      }
      for (const [id, menuId, fallback] of NAV_KEYS) {
        if (ownKey(own, id, fallback) !== buffer) continue;
        const entry = shown.find((x) => x.id === menuId);
        if (entry) {
          buffer = "";
          void navigate(entry.to);
          return;
        }
      }
    };
    addEventListener("keydown", onKey);
    return () => removeEventListener("keydown", onKey);
  }, [me, navigate, toast]);
}

export function Frame() {
  const me = useMe();
  const entries = useEntries();
  const location = useLocation();
  const client = useQueryClient();
  const [folded, setFolded] = useState(() => stored("twb.folded") === "1");
  const [drawer, setDrawer] = useState(false);
  const [palette, setPalette] = useState(false);
  const [help, setHelp] = useState(false);
  const [online, setOnline] = useState(() => typeof navigator === "undefined" || navigator.onLine);
  const main = useRef<HTMLElement>(null);
  const timers = useWidgets("topbar-timer");
  const notices = useWidgets("topbar-notices");
  const shortcutQuery = useQuery({
    queryKey: ["shortcuts"],
    queryFn: () => api.get<ShortcutConfig>("/api/v1/settings/keyboard-shortcuts"),
    staleTime: 60_000,
    retry: false,
  });
  const infoQuery = useQuery({
    queryKey: ["info"],
    queryFn: () => api.get<{ app_version?: string }>("/api/v1/info"),
    staleTime: 300_000,
    retry: false,
  });
  const appVersion = infoQuery.data?.app_version || __APP_VERSION__;
  const overrides = shortcutQuery.data?.overrides ?? {};
  const otherTimers = timers.filter((w) => w.id !== "frame.timer");
  const ownTimer = timers.find((w) => w.id === "frame.timer");
  const shownTimers = otherTimers.length ? otherTimers : ownTimer ? [ownTimer] : [];

  const toast = useToast();
  // The server sends "reload" when this screen missed live messages: load what it shows again.
  useLive("reload", () => {
    void client.invalidateQueries();
  });
  // A newly earned badge is announced on every screen (old: "Badge earned: <name>").
  useLive("badge.awarded", (event) => {
    const badge = event.data as { name?: string | null } | null;
    const name = badge?.name?.trim();
    toast(name ? t("Badge earned: {name}", { name }) : t("Badge earned"), { tone: "good" });
  });

  useEffect(() => {
    const up = () => setOnline(true);
    const down = () => setOnline(false);
    addEventListener("online", up);
    addEventListener("offline", down);
    return () => {
      removeEventListener("online", up);
      removeEventListener("offline", down);
    };
  }, []);

  const fold = () => {
    if (matchMedia("(max-width: 56rem)").matches) return setDrawer((d) => !d);
    setFolded((f) => {
      store("twb.folded", f ? "0" : "1");
      return !f;
    });
  };
  const { setTheme } = usePrefs();
  const dark = () => setTheme(document.documentElement.dataset.theme === "dark" ? "light" : "dark");
  useKeys({ palette: () => setPalette(true), help: () => setHelp(true), fold, dark }, overrides);

  // A new page gets the focus, so that the keyboard and screen readers start there.
  const last = useRef(location.pathname);
  useEffect(() => {
    if (last.current === location.pathname) return;
    last.current = location.pathname;
    setDrawer(false);
    main.current?.focus();
    window.scrollTo(0, 0);
  }, [location.pathname]);

  // A person who must change the password first can open no other page.
  if (me.user.password_change_required === true && location.pathname !== "/change-password") {
    return <Navigate to="/change-password" replace />;
  }
  // An administrator who must set up the second step first can open only that page.
  if (me.user.two_factor_setup_required === true && location.pathname !== "/profile/2fa") {
    return <Navigate to="/profile/2fa" replace />;
  }
  const phone = PHONE_BAR.flatMap((id) => entries.filter((e) => e.id === id));
  return (
    <div className={cx("frame", folded && "folded", drawer && "drawer")}>
      <a className="skip" href="#main" onClick={(e) => { e.preventDefault(); main.current?.focus(); }}>{t("Skip to content")}</a>
      <aside className="rail">
        <Link to="/" className="brand">
          <img src="/mark.svg" alt="" width="30" height="30" />
          <span data-raw="">{me.settings.office_name || "Time Will Bill"}</span>
        </Link>
        <SideMenu onNavigate={() => setDrawer(false)} />
        <Link to="/about" className="rail-version" onClick={() => setDrawer(false)} data-raw="">
          {`v${appVersion}`}
        </Link>
      </aside>
      {drawer && <button type="button" className="shade" aria-label={t("Close the menu")} onClick={() => setDrawer(false)} />}
      <div className="page">
        <header className="topbar">
          <button type="button" className="icon-btn" aria-label={t("Show or hide the menu")} onClick={fold}>☰</button>
          <button type="button" className="searchbox" title={t("Search")} onClick={() => setPalette(true)}>
            <span className="search-label">{t("Search")}</span>
            <span className="search-icon" aria-hidden="true">🔍</span>
            <kbd>Ctrl+K</kbd>
          </button>
          <span className="grow" />
          <Suspense fallback={null}>
            {shownTimers.map((w) => <w.component key={w.id} />)}
            {notices.map((w) => <w.component key={w.id} />)}
          </Suspense>
          <button type="button" className="icon-btn help-btn" aria-label={t("Keys")} onClick={() => setHelp(true)}>?</button>
          <PersonMenu />
        </header>
        {!online && <div className="offline-bar" role="status">{t("You're offline. Some features may be limited.")}</div>}
        <main id="main" ref={main} tabIndex={-1}>
          <Suspense fallback={<Loading />}>
            <Outlet />
          </Suspense>
        </main>
      </div>
      <nav className="bottom-bar" aria-label={t("Quick menu")}>
        {phone.map((entry) => <NavLink key={entry.id} to={entry.to}>{t(entry.label)}</NavLink>)}
        <button type="button" aria-expanded={drawer} onClick={() => setDrawer(!drawer)}>{t("Menu")}</button>
      </nav>
      <Palette open={palette} onClose={() => setPalette(false)} />
      <KeysHelp open={help} onClose={() => setHelp(false)} overrides={overrides} />
    </div>
  );
}
