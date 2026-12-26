import { msg, t } from "../../kit/t.ts";
import type { Area } from "../../kit/area.ts";

export const routes: Area["routes"] = [
  { path: "/backups", permission: "manage_backups", load: () => import("./Backups.tsx") },
  { path: "/backups/restore", permission: "manage_backups", load: () => import("./Restore.tsx") },
];

export const menu: Area["menu"] = [
  { id: "backups", group: "office", label: msg("Backups"), to: "/backups", permission: "manage_backups" },
];

export const commands: Area["commands"] = [];

export const settingsPages: Area["settingsPages"] = [
  {
    id: "backup_settings",
    title: msg("Backup Settings"),
    intro: msg("When backups run, how long they stay, and where they are kept"),
    scope: "office",
    path: "/api/v1/settings/backup_settings",
    permission: "manage_settings",
    fields: () => [
      {
        name: "backup_retention_days",
        label: t("Backup Retention (Days)"),
        type: "number",
        required: true,
        help: t("Backups older than this many days are removed by the daily job."),
      },
      {
        name: "backup_time",
        label: t("Backup Time (HH:MM)"),
        type: "text",
        placeholder: "02:00",
        help: t("The office time when the daily backup runs, for example 02:00"),
      },
      {
        name: "backup_folder",
        label: t("Backup Folder"),
        type: "text",
        help: t("Leave empty to keep backups in the backups folder of the data folder. A relative path starts in the data folder; you may also give a full path."),
      },
    ],
  },
];
