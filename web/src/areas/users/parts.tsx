// Pieces that the screens of this area share.
import { Badge, Data, t, type Tone } from "../../kit";
import type { PermissionRow, RoleBrief, RoleOption, RoleRow } from "./types/index.ts";

export const usersApi = "/api/v1/users";
export const rolesApi = "/api/v1/roles";

const statusTone: Record<string, Tone> = { online: "good", away: "warn", offline: "neutral" };
const statusText: Record<string, string> = {
  online: "Online",
  away: "Away",
  offline: "Offline",
};

export function StatusBadge({ status }: { status: string }) {
  return <Badge tone={statusTone[status] ?? "neutral"}>{t(statusText[status] ?? "Offline")}</Badge>;
}

export function RoleBadges({ roles }: { roles: (RoleBrief | RoleOption | RoleRow)[] }) {
  if (!roles.length) return <span className="muted">{t("No roles")}</span>;
  return (
    <span className="row">
      {roles.map((role) => (
        <Badge key={role.id} tone={role.is_system_role ? "info" : "neutral"}>
          <Data>{role.name}</Data>
        </Badge>
      ))}
    </span>
  );
}

export function ActiveBadge({ active }: { active: boolean }) {
  return <Badge tone={active ? "good" : "warn"}>{active ? t("Active") : t("Archived")}</Badge>;
}

export function groupPermissions(items: PermissionRow[]): [string, PermissionRow[]][] {
  const map = new Map<string, PermissionRow[]>();
  for (const item of items) {
    const list = map.get(item.category) ?? [];
    list.push(item);
    map.set(item.category, list);
  }
  return [...map.entries()].sort(([a], [b]) => a.localeCompare(b));
}

export function permissionName(item: PermissionRow) {
  return <Data>{item.name.replaceAll("_", " ")}</Data>;
}

/** The roles that this person may give to somebody. */
export function roleOptions(roles: RoleOption[]) {
  return roles.map((role) => ({ value: role.name, label: role.name }));
}
