// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { BackupFile } from "./types/index.ts";

const instantAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString().slice(0, 19) + "Z";

export function mock(): MockRoute[] {
  let backups: BackupFile[] = [
    {
      name: "timewillbill_backup_20260304_020000.zip", filename: "timewillbill_backup_20260304_020000.zip",
      path: "/data/backups/timewillbill_backup_20260304_020000.zip", size: 1_572_864, size_mb: "1.50", created: instantAgo(60 * 8),
    },
    {
      name: "timewillbill_backup_20260303_020000.zip", filename: "timewillbill_backup_20260303_020000.zip",
      path: "/data/backups/timewillbill_backup_20260303_020000.zip", size: 1_468_006, size_mb: "1.40", created: instantAgo(60 * 32),
    },
  ];
  const settings = { backup_retention_days: 30, backup_time: "02:00", backup_folder: "" };
  const list = (query: URLSearchParams) => {
    const q = (query.get("q") ?? "").toLowerCase();
    const sort = query.get("sort") ?? "-created";
    const rows = backups.filter((b) => !q || b.filename.toLowerCase().includes(q));
    const key = sort.replace(/^-/, "") as keyof BackupFile;
    rows.sort((a, b) => (a[key] < b[key] ? -1 : a[key] > b[key] ? 1 : 0) * (sort.startsWith("-") ? -1 : 1));
    const page = Math.max(1, Number(query.get("page")) || 1);
    const perPage = Math.min(100, Math.max(1, Number(query.get("per_page")) || 25));
    return {
      backups: rows,
      items: rows.slice((page - 1) * perPage, page * perPage),
      total: rows.length,
      page,
      per_page: perPage,
      backups_dir: "/data/backups",
      retention_days: settings.backup_retention_days,
    };
  };
  const find = (filename: string | undefined) => backups.find((b) => b.filename === filename);
  const missing = () => problem(404, "Backup file not found");
  return [
    ["GET", "/api/v1/settings/backup_settings", () => ok(settings)],
    ["PUT", "/api/v1/settings/backup_settings", ({ body }) => {
      const input = body as Partial<typeof settings>;
      if (input.backup_retention_days !== undefined) settings.backup_retention_days = Number(input.backup_retention_days);
      if (typeof input.backup_time === "string") settings.backup_time = input.backup_time;
      if (typeof input.backup_folder === "string") settings.backup_folder = input.backup_folder;
      return ok(settings);
    }],
    ["GET", "/api/v1/backups", ({ query }) => ok(list(query))],
    ["POST", "/api/v1/backups", () => {
      const stamp = "20260304_100000";
      let filename = `timewillbill_backup_${stamp}.zip`;
      let n = 2;
      while (backups.some((b) => b.filename === filename)) filename = `timewillbill_backup_${stamp}_${n++}.zip`;
      const file: BackupFile = {
        name: filename, filename, path: `/data/backups/${filename}`, size: 1_600_000, size_mb: "1.53", created: instantAgo(0),
      };
      backups = [file, ...backups];
      return ok({
        success: true, message: "Backup created successfully", backup_path: file.path, backup_size: file.size,
        backup_name: filename, filepath: file.path, file_size: file.size, filename,
        download_url: `/api/v1/backups/${filename}/download`, backup: file,
      }, 201);
    }],
    ["POST", "/api/v1/backups/json", () => {
      const filename = "backup_20260304_100000.json";
      return ok({
        success: true, message: "Backup created successfully", export_id: null, filename,
        filepath: `/data/backups/${filename}`, file_size: 2048, record_count: 12,
        download_url: `/api/v1/backups/${filename}/download`,
      }, 201);
    }],
    ["POST", "/api/v1/backups/restore", () => ok({
      success: true, message: "Backup restored successfully", import_id: null,
      statistics: { message: "Backup restored successfully" },
      restore_code: null, enter_again: [],
    })],
    ["POST", "/api/v1/backups/secret-key", ({ body }) => {
      const sent = (body as { password?: string } | null)?.password;
      if (sent !== undefined && !String(sent)) return problem(400, "The password is not right.", { fields: { password: "The password is not right." } });
      const bytes = new Uint8Array(32).map((_, i) => (i + 1) % 256);
      let binary = "";
      bytes.forEach((b) => { binary += String.fromCharCode(b); });
      return ok({ filename: "secret.key", content_base64: btoa(binary) });
    }],
    ["POST", "/api/v1/backups/:filename/restore", ({ params }) => {
      if (!find(params.filename)) return missing();
      return ok({
        success: true, message: "Backup restored successfully", import_id: null,
        statistics: { message: "Backup restored successfully" },
        restore_code: null, enter_again: [],
      });
    }],
    ["DELETE", "/api/v1/backups/:filename", ({ params }) => {
      if (!find(params.filename)) return missing();
      backups = backups.filter((b) => b.filename !== params.filename);
      return ok({ success: true, message: `Backup "${params.filename}" deleted successfully` });
    }],
    ["GET", "/api/v1/backups/:filename/download", ({ params }) => {
      if (!find(params.filename)) return missing();
      return ok({});
    }],
  ];
}
