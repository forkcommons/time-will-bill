import { Card, PageHead, Stack, Button, t, useToast } from "../../kit";

export default function ClearCache() {
  const toast = useToast();
  const clearAll = async () => {
    try {
      if ("caches" in window) {
        const keys = await caches.keys();
        await Promise.all(keys.map((key) => caches.delete(key)));
      }
      toast(t("Cached files were cleared"));
    } catch (problem) {
      toast((problem as Error).message, { tone: "bad" });
    }
  };
  const registrations = async () => ("serviceWorker" in navigator ? navigator.serviceWorker.getRegistrations() : []);
  const unregister = async () => {
    try {
      const all = await registrations();
      await Promise.all(all.map((r) => r.unregister()));
      toast(t("The service worker is removed"));
    } catch (problem) {
      toast((problem as Error).message, { tone: "bad" });
    }
  };
  const update = async () => {
    try {
      const all = await registrations();
      await Promise.all(all.map((r) => r.update()));
      toast(t("The service worker was asked to update"));
    } catch (problem) {
      toast((problem as Error).message, { tone: "bad" });
    }
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Clear Cache")} sub={t("Clear the saved files and the service worker of this browser.")} />
      <Card title={t("Clear All Caches")}>
        <Stack>
          <p className="muted">{t("Removes the files that this browser saved for the program. Your data stays in the program.")}</p>
          <div><Button variant="danger" onClick={() => void clearAll()}>{t("Clear All Caches")}</Button></div>
        </Stack>
      </Card>
      <Card title={t("ServiceWorker Actions")}>
        <Stack>
          <p className="muted">{t("The service worker makes the program work without a connection. Remove it or ask it to load a newer copy.")}</p>
          <div className="row">
            <Button onClick={() => void unregister()}>{t("Unregister ServiceWorker")}</Button>
            <Button onClick={() => void update()}>{t("Update ServiceWorker")}</Button>
          </div>
        </Stack>
      </Card>
    </Stack>
  );
}
