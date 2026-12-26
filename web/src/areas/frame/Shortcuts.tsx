// Your own shortcut keys. Click a key, press the new combination, Save.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, Dialog, ErrorBox, Loading, PageHead, Stack, t, useToast } from "../../kit";
import { eventToKey, formatKeyDisplay, type ShortcutConfig, type ShortcutRow } from "./keys.ts";

const PATH = "/api/v1/settings/keyboard-shortcuts";

export default function Shortcuts() {
  const client = useQueryClient();
  const toast = useToast();
  const query = useQuery({ queryKey: ["shortcuts"], queryFn: () => api.get<ShortcutConfig>(PATH) });
  const [rows, setRows] = useState<ShortcutRow[]>([]);
  const [recording, setRecording] = useState<string | null>(null);
  const [confirmReset, setConfirmReset] = useState(false);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (query.data) setRows(query.data.shortcuts);
  }, [query.data]);

  useEffect(() => {
    if (!recording) return;
    const id = recording;
    const stop = () => setRecording(null);
    const onKey = (e: KeyboardEvent) => {
      if (["Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
      e.preventDefault();
      e.stopPropagation();
      const next = eventToKey(e);
      setRows((all) => all.map((s) => (s.id === id ? { ...s, current_key: next } : s)));
      stop();
    };
    addEventListener("keydown", onKey, true);
    const timer = window.setTimeout(stop, 10_000);
    return () => {
      removeEventListener("keydown", onKey, true);
      window.clearTimeout(timer);
    };
  }, [recording]);

  const revert = (id: string) =>
    setRows((all) => all.map((s) => (s.id === id ? { ...s, current_key: s.default_key } : s)));

  const save = async () => {
    const overrides: Record<string, string> = {};
    for (const s of rows) if (s.current_key && s.current_key !== s.default_key) overrides[s.id] = s.current_key;
    setBusy(true);
    try {
      const next = await api.post<ShortcutConfig>(PATH, { overrides });
      setRows(next.shortcuts);
      client.setQueryData(["shortcuts"], next);
      toast(t("Shortcuts saved."));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };

  const reset = async () => {
    setBusy(true);
    try {
      const next = await api.post<ShortcutConfig>(`${PATH}/reset`, {});
      setRows(next.shortcuts);
      setConfirmReset(false);
      client.setQueryData(["shortcuts"], next);
      toast(t("Shortcuts reset to defaults."));
    } catch (e) {
      toast((e as Error).message, { tone: "bad" });
    } finally {
      setBusy(false);
    }
  };

  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;

  const groups = new Map<string, ShortcutRow[]>();
  for (const s of rows) {
    const list = groups.get(s.category) ?? [];
    list.push(s);
    groups.set(s.category, list);
  }

  return (
    <Stack gap="large">
      <PageHead
        title={t("Keyboard shortcuts")}
        sub={t("Choose the keys you press for common actions.")}
        back={{ to: "/settings", label: t("Your settings") }}
        actions={
          <>
            <Button onClick={() => setConfirmReset(true)} disabled={busy}>{t("Reset")}</Button>
            <Button variant="primary" onClick={() => void save()} disabled={busy || !rows.length}>{t("Save")}</Button>
          </>
        }
      />
      <p className="muted">{t("Click a key, then press the combination you want. A key that is used twice in the same place is refused.")}</p>
      {[...groups.entries()].map(([category, list]) => (
        <Card key={category} title={t(category)}>
          <Stack gap="small">
            {list.map((s) => {
              const custom = s.current_key !== s.default_key;
              return (
                <div key={s.id} className="shortcut-row">
                  <div className="grow">
                    <strong>{t(s.name)}</strong>
                    <div className="muted">{t(s.description)}</div>
                  </div>
                  <div className="row">
                    <Button
                      small
                      title={t("Click then press a key combination")}
                      onClick={() => setRecording(s.id)}
                    >
                      <span className="sr-only">{t("Change shortcut for {name}", { name: t(s.name) })} </span>
                      <kbd>{recording === s.id ? t("Press keys…") : formatKeyDisplay(s.current_key) || t("Click to record")}</kbd>
                    </Button>
                    {custom && (
                      <Button small variant="quiet" onClick={() => revert(s.id)}>{t("Revert")}</Button>
                    )}
                  </div>
                </div>
              );
            })}
          </Stack>
        </Card>
      ))}
      <Dialog
        open={confirmReset}
        title={t("Reset to defaults")}
        onClose={() => setConfirmReset(false)}
        actions={
          <>
            <Button onClick={() => setConfirmReset(false)}>{t("Cancel")}</Button>
            <Button variant="danger" disabled={busy} onClick={() => void reset()}>{t("Reset")}</Button>
          </>
        }
      >
        <p>{t("This will reset all keyboard shortcuts to their default values.")}</p>
      </Dialog>
    </Stack>
  );
}
