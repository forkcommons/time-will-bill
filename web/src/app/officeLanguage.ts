// The language of the open screens (sign-in, setup, reset password): the choice kept in this
// browser, else the default language of the office from /api/v1/info.
import { useEffect, useState } from "react";
import { api } from "../kit/api.ts";
import { loadLanguage } from "../kit/t.ts";
import { stored } from "./prefs.ts";

export function useOfficeLanguage(): boolean {
  const [ready, setReady] = useState(false);
  useEffect(() => {
    let alive = true;
    const finish = (code: string) => {
      void loadLanguage(code).finally(() => {
        if (alive) setReady(true);
      });
    };
    const local = stored("twb.language");
    if (local) {
      finish(local);
    } else {
      void api
        .get<{ default_locale?: string }>("/api/v1/info")
        .then((info) => finish(info.default_locale ?? "en"))
        .catch(() => finish("en"));
    }
    return () => {
      alive = false;
    };
  }, []);
  return ready;
}
