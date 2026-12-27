import { lazy, Suspense, useCallback, useEffect, useRef, useState, type ComponentType } from "react";
import { MutationCache, QueryCache, QueryClient, QueryClientProvider, useQuery, useQueryClient } from "@tanstack/react-query";
import { createBrowserRouter, RouterProvider, type RouteObject } from "react-router";
import { api, ApiError, setSignedOutHandler, withParams } from "../kit/api.ts";
import { WidgetsContext, type AreaRoute } from "../kit/area.ts";
import { allowed, MeContext, useMe, type Me } from "../kit/me.ts";
import { ToastProvider } from "../kit/overlay.tsx";
import { loadLanguage } from "../kit/t.ts";
import { ErrorBox, Loading } from "../kit/ui.tsx";
import { publicRoutes, routes as areaRoutes, widgets } from "./areas.ts";
import { Frame } from "./Frame.tsx";
import { Broken, Home, NoPermission, NotFound, SettingsRoute, YourSettings } from "./pages/simple.tsx";
import { applyLook, applyTheme, newerServerTheme, PrefsContext, store, stored, type Theme } from "./prefs.ts";

const client = new QueryClient({
  queryCache: new QueryCache(),
  mutationCache: new MutationCache(),
  defaultOptions: {
    queries: {
      staleTime: 15_000,
      retry: (count, error) => count < 2 && !(error instanceof ApiError && error.status >= 400 && error.status < 500),
    },
  },
});

/** The signed-in part: loads the person, then shows the frame. */
function Shell() {
  const me = useQuery({ queryKey: ["me"], queryFn: () => api.get<Me>("/api/v1/me") });
  const look = useQuery({
    queryKey: ["look"],
    queryFn: () => api.get<{ theme_vars: { name: string; value: string }[] }>("/api/v1/settings/look"),
    enabled: me.data !== undefined,
    retry: false,
  });
  const settings = me.data?.settings;
  const prefs = usePrefsOfMe(settings?.language, settings?.theme, look.data?.theme_vars);
  if (me.error && !me.data) return <ErrorBox error={me.error} retry={() => void me.refetch()} />;
  if (!me.data || !prefs.ready) return <Loading />;
  return (
    <PrefsContext.Provider value={prefs}>
      <MeContext.Provider value={me.data}>
        <WidgetsContext.Provider value={widgets.filter((w) => allowed(me.data, w))}>
          {/* A new key draws every text again in the new language. */}
          <Frame key={prefs.language} />
        </WidgetsContext.Provider>
      </MeContext.Provider>
    </PrefsContext.Provider>
  );
}

function usePrefsOfMe(
  mine: string | undefined,
  myTheme: Theme | undefined,
  lookVars: { name: string; value: string }[] | undefined,
) {
  const client = useQueryClient();
  const [chosenTheme, setChosenTheme] = useState(() => stored("twb.theme") as Theme | null);
  const [chosenLanguage, setChosenLanguage] = useState(() => stored("twb.language"));
  const [loaded, setLoaded] = useState("");
  const theme = chosenTheme ?? myTheme ?? "system";
  const wanted = chosenLanguage ?? mine ?? "en";
  const applied = useRef<string[]>([]);

  // The chosen look: the CSS variables of `/api/v1/settings/look` on every screen.
  useEffect(() => {
    applied.current = applyLook(document.documentElement, lookVars ?? [], applied.current);
  }, [lookVars]);
  // The server value wins only when it changes (Look page, profile settings). A new choice of
  // this browser stays also while its save is on the way or fails offline.
  const seenServerTheme = useRef<Theme | null>(null);
  useEffect(() => {
    const next = newerServerTheme(seenServerTheme.current, myTheme);
    seenServerTheme.current = next.seen;
    if (next.adopt && myTheme) {
      store("twb.theme", myTheme);
      setChosenTheme(myTheme);
    }
  }, [myTheme]);

  useEffect(() => {
    applyTheme(theme);
    const system = matchMedia("(prefers-color-scheme: dark)");
    const change = () => applyTheme(theme);
    system.addEventListener("change", change);
    return () => system.removeEventListener("change", change);
  }, [theme]);
  useEffect(() => {
    void loadLanguage(wanted).finally(() => setLoaded(wanted));
  }, [wanted]);

  const save = useCallback(
    (body: Record<string, string>) => {
      void api
        .patch("/api/v1/me/settings", body)
        .catch(() => {})
        .finally(() => {
          void client.invalidateQueries({ queryKey: ["me"] });
          void client.invalidateQueries({ queryKey: ["look"] });
        });
    },
    [client],
  );
  const setTheme = useCallback(
    (next: Theme) => {
      store("twb.theme", next);
      setChosenTheme(next);
      save({ theme: next });
    },
    [save],
  );
  const setLanguage = useCallback(
    (next: string) => {
      store("twb.language", next);
      setChosenLanguage(next);
      save({ language: next });
    },
    [save],
  );
  return { theme, setTheme, language: loaded || wanted, setLanguage, ready: loaded !== "" };
}

function Guarded({ route, Screen }: { route: AreaRoute; Screen: ComponentType }) {
  const me = useMe();
  return allowed(me, route) ? <Screen /> : <NoPermission />;
}

const fromAreas: RouteObject[] = areaRoutes.map((route) => ({
  path: route.path,
  element: <Guarded route={route} Screen={lazy(route.load)} />,
}));


const SignIn = lazy(() => import("./pages/SignIn.tsx"));
const Setup = lazy(() => import("./pages/Setup.tsx"));
const ResetPassword = lazy(() => import("./pages/ResetPassword.tsx"));
const bare = (Screen: ComponentType) => (
  <Suspense fallback={<Loading />}>
    <Screen />
  </Suspense>
);

const fromPublic: RouteObject[] = publicRoutes.map((route) => ({
  path: route.path,
  element: bare(lazy(route.load)),
}));

// The page that shows every part of the kit: in development and in the build for the walk.
const kit: RouteObject[] = import.meta.env.DEV || import.meta.env.VITE_KIT ? [{ path: "/kit", element: bare(lazy(() => import("./pages/KitPage.tsx"))) }] : [];

const all: RouteObject[] = [
  ...fromPublic,
  { path: "/sign-in", element: bare(SignIn), errorElement: <Broken /> },
  { path: "/setup", element: bare(Setup), errorElement: <Broken /> },
  { path: "/reset-password/:token", element: bare(ResetPassword), errorElement: <Broken /> },
  ...kit,
  {
    path: "/",
    element: <Shell />,
    errorElement: <Broken />,
    children: [
      {
        errorElement: <Broken />,
        children: [
          ...fromAreas,
          ...(areaRoutes.some((r) => r.path === "/") ? [] : [{ index: true, element: <Home /> }]),
          { path: "/settings", element: <YourSettings /> },
          { path: "/settings/:id", element: <SettingsRoute /> },
          { path: "/no-permission", element: <NoPermission /> },
          { path: "*", element: <NotFound /> },
        ],
      },
    ],
  },
];

const router = createBrowserRouter(all);
setSignedOutHandler(() => {
  const { pathname, search } = router.state.location;
  if (pathname === "/sign-in" || pathname === "/setup") return;
  if (pathname.startsWith("/client-portal")) {
    if (pathname === "/client-portal/login") return;
    void router.navigate("/client-portal/login");
    return;
  }
  void router.navigate(withParams("/sign-in", { next: pathname + search }));
});

// The walk reads which pages there are.
Object.assign(window, {
  twbRoutes: [...areaRoutes.map((r) => r.sample ?? r.path), ...publicRoutes.map((r) => r.sample ?? r.path), "/", "/settings", "/no-permission", "/not-a-page", ...(kit.length ? ["/kit"] : [])],
});

export default function App() {
  return (
    <QueryClientProvider client={client}>
      <ToastProvider>
        <RouterProvider router={router} />
      </ToastProvider>
    </QueryClientProvider>
  );
}
