// Time Will Bill service worker: shows the browser push messages that the program sends.
// The message is the JSON text of the push ({kind, title, message, type, action}).
self.addEventListener("install", () => {
  self.skipWaiting();
});

self.addEventListener("activate", (event) => {
  event.waitUntil(self.clients.claim());
});

self.addEventListener("push", (event) => {
  let data = {};
  try {
    data = event.data ? event.data.json() : {};
  } catch {
    data = { title: "Time Will Bill", message: event.data ? event.data.text() : "" };
  }
  const title = data.title || "Time Will Bill";
  const action = data.action;
  const url = typeof action === "string" ? action : (action && action.url) || "/";
  const options = {
    body: data.message || "",
    tag: "twb-" + (data.kind || "note"),
    data: { url, kind: data.kind || "note" },
  };
  event.waitUntil(self.registration.showNotification(title, options));
});

self.addEventListener("notificationclick", (event) => {
  event.notification.close();
  const info = event.notification.data || {};
  const url = typeof info.url === "string" && info.url.startsWith("/") ? info.url : "/";
  event.waitUntil(
    (async () => {
      const windows = await self.clients.matchAll({ type: "window", includeUncontrolled: true });
      for (const client of windows) {
        try {
          const here = new URL(client.url);
          if (here.origin === self.location.origin) {
            await client.focus();
            if ("navigate" in client) {
              try {
                await client.navigate(url);
              } catch {
                // The window may be on another page that does not allow it.
              }
            }
            return;
          }
        } catch {
          // A window that cannot be read is left alone.
        }
      }
      await self.clients.openWindow(url);
    })(),
  );
});
