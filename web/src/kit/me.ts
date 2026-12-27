// Who is signed in: GET /api/v1/me.
import { createContext, useContext } from "react";
import type { FormatSettings } from "./format.ts";

export interface Settings extends FormatSettings {
  /** Menu switches (`ui_show_*`) and other person settings that the program sends. */
  [key: string]: unknown;
  office_name?: string;
  language?: string;
  theme?: "light" | "dark" | "system";
}

export interface Me {
  user: {
    id: number;
    username: string;
    name: string;
    is_admin: boolean;
    avatar_url?: string | null;
    password_change_required?: boolean;
    two_factor_setup_required?: boolean;
    has_password?: boolean;
    auth_provider?: string;
  };
  permissions: string[];
  modules: string[];
  settings: Settings;
}

/** A permission name, a list of which one is enough, or "admin". */
export type Perm = string | string[];

export interface Access {
  permission?: Perm;
  module?: string;
}

export function allowed(me: Me, { permission, module }: Access): boolean {
  if (module && !me.modules.includes(module)) return false;
  if (!permission) return true;
  const names = [permission].flat();
  if (names.includes("admin")) return me.user.is_admin;
  return names.some((name) => me.permissions.includes(name));
}

export const MeContext = createContext<Me | null>(null);

export function useMe(): Me {
  const me = useContext(MeContext);
  if (!me) throw new Error("useMe needs a signed-in person");
  return me;
}

export const useSettings = (): Settings => useContext(MeContext)?.settings ?? {};

/** What money this person may see. A file with that money inside is refused without the right, so
 * a screen offers its download only when this says yes. The permissions count, also for an admin. */
export function useSees(): { prices: boolean; costs: boolean } {
  const me = useContext(MeContext);
  // Without a person or a list of permissions nothing is known here: the program decides.
  const has = (name: string) => !me || me.permissions.includes(name);
  return { prices: has("see_prices"), costs: has("see_costs") };
}

export function useCan(): (access: Access | string) => boolean {
  const me = useMe();
  return (access) => allowed(me, typeof access === "string" ? { permission: access } : access);
}
