import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  Grid,
  LinkButton,
  PageHead,
  Stack,
  t,
  useToast,
  type Page,
} from "../../kit";
import type { BackupCreated, BackupFile, BackupListReply } from "./types/index.ts";

const backupsApi = "/api/v1/backups";

function startDownload(url: string) {
  const link = document.createElement("a");
  link.href = url;
  link.download = "";
  document.body.appendChild(link);
  link.click();
  link.remove();
}

export default function BackupsPage() {
  const client = useQueryClient();
  const toast = useToast();
  const [creating, setCreating] = useState(false);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const meta = useQuery({
    queryKey: ["backups", "meta"],
    queryFn: () => api.get<BackupListReply>(backupsApi, { per_page: 1 }),
  });
  const create = async () => {
    setCreating(true);
    try {
      const reply = await api.post<BackupCreated>(backupsApi);
      await client.invalidateQueries({ queryKey: ["backups"] });
      toast(t("Backup created successfully"));
      startDownload(reply.download_url);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setCreating(false);
    }
  };
  const restore = async () => {
    if (!restoring) return;
    await api.post(`${backupsApi}/${encodeURIComponent(restoring)}/restore`);
    await client.invalidateQueries({ queryKey: ["backups"] });
    toast(t("Restore completed successfully"));
    setRestoring(null);
  };
  const remove = async () => {
    if (!deleting) return;
    await api.del(`${backupsApi}/${encodeURIComponent(deleting)}`);
    await client.invalidateQueries({ queryKey: ["backups"] });
    toast(t("Backup deleted successfully"));
    setDeleting(null);
  };
  return (
    <Stack gap="large">
      <PageHead title={t("Backups")} sub={t("Create, download, and restore database backups")} />
      <Grid min={20}>
        <Card title={t("Create Backup")}>
          <Stack>
            <p>{t("Create a new backup of your database. It downloads right away, and a copy stays in the list below. Refresh the page to see it there.")}</p>
            <div>
              <Button variant="primary" disabled={creating} onClick={() => void create()}>
                {creating ? t("Creating...") : t("Create & Download Backup")}
              </Button>
            </div>
          </Stack>
        </Card>
        <Card title={t("Restore Backup")}>
          <Stack>
            <p>{t("Restore your database from a backup file. This will replace all current data.")}</p>
            <div>
              <LinkButton to="/backups/restore" variant="primary">{t("Go to Restore Page")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </Grid>
      <Card title={t("Existing Backups")}>
        <DataTable<BackupFile>
          id="backups"
          load={(params) => api.get<Page<BackupFile>>(backupsApi, params)}
          rowKey={(row) => row.filename}
          columns={[
            { id: "name", label: t("Filename"), sort: true, render: (row) => <Data>{row.filename}</Data> },
            { id: "created", label: t("Created"), sort: true, render: (row) => <DateText value={row.created} /> },
            { id: "size", label: t("Size"), sort: true, end: true, render: (row) => <Data>{`${row.size_mb} MB`}</Data> },
            {
              id: "actions",
              label: t("Actions"),
              render: (row) => (
                <span className="row">
                  <a
                    className="btn quiet small"
                    href={`${backupsApi}/${encodeURIComponent(row.filename)}/download`}
                    download
                  >
                    {t("Download")}
                  </a>
                  <Button small onClick={() => setRestoring(row.filename)}>{t("Restore")}</Button>
                  <Button small variant="danger" onClick={() => setDeleting(row.filename)}>{t("Delete")}</Button>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No backups found"),
            text: t("Create your first backup using the button above"),
          }}
        />
      </Card>
      <Card title={t("Important Information")}>
        <ul>
          <li><strong>{t("Backup Contents:")}</strong> {t("Database data, uploaded files, and application settings")}</li>
          <li>
            <strong>{t("Automatic Backups:")}</strong>{" "}
            {t("Configured in Backup Settings (retention: {days} days)", { days: meta.data?.retention_days ?? 30 })}
          </li>
          <li><strong>{t("Before Restore:")}</strong> {t("Always create a backup before restoring to prevent data loss")}</li>
          <li style={{ overflowWrap: "anywhere" }}>
            <strong>{t("Storage Location:")}</strong>{" "}
            {meta.data ? t("Backups are stored in {folder}", { folder: meta.data.backups_dir }) : "—"}
          </li>
        </ul>
      </Card>
      <ConfirmDelete
        open={restoring !== null}
        title={t("Confirm Restore")}
        lost={t("This will replace ALL current data! Restoring this backup will permanently overwrite your current database, including all time entries, projects, users, and settings. Make sure you have a recent backup before proceeding!")}
        label={t("Restore Database")}
        onClose={() => setRestoring(null)}
        onDelete={restore}
      />
      <ConfirmDelete
        open={deleting !== null}
        title={t("Confirm Deletion")}
        lost={t("Are you sure you want to delete this backup? This action cannot be undone.")}
        label={t("Delete Backup")}
        onClose={() => setDeleting(null)}
        onDelete={remove}
      />
    </Stack>
  );
}
