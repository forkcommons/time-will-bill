import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSees,
  api,
  ApiError,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DataTable,
  DateText,
  Form,
  Grid,
  LinkButton,
  PageHead,
  Stack,
  t,
  useMe,
  useToast,
  type Page,
  type Values,
} from "../../kit";
import type { BackupCreated, BackupFile, BackupListReply, RestoreReply } from "./types/index.ts";

const backupsApi = "/api/v1/backups";

function startDownload(url: string, name = "") {
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  document.body.appendChild(link);
  link.click();
  link.remove();
}

export default function BackupsPage() {
  const sees = useSees();
  const client = useQueryClient();
  const toast = useToast();
  const me = useMe();
  const [creating, setCreating] = useState(false);
  const [restoring, setRestoring] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const [restoreKeyProblem, setRestoreKeyProblem] = useState<string | null>(null);
  const [restoreNotice, setRestoreNotice] = useState<RestoreReply | null>(null);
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
      if (sees.prices && sees.costs) startDownload(reply.download_url);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setCreating(false);
    }
  };
  const restore = async (withoutKey = false) => {
    if (!restoring) return;
    try {
      const reply = await api.post<RestoreReply>(
        `${backupsApi}/${encodeURIComponent(restoring)}/restore`,
        withoutKey ? { without_key: true } : {},
      );
      await client.invalidateQueries({ queryKey: ["backups"] });
      setRestoring(null);
      setRestoreKeyProblem(null);
      if (reply.restore_code || reply.enter_again.length > 0) {
        setRestoreNotice(reply);
      } else {
        toast(t("Restore completed successfully"));
      }
    } catch (error) {
      if (error instanceof ApiError && error.code === "secret_key_mismatch") {
        setRestoreKeyProblem(error.message);
        return;
      }
      throw error;
    }
  };
  const finishKeyDownload = (reply: { filename: string; content_base64: string }) => {
    const binary = atob(reply.content_base64);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i += 1) bytes[i] = binary.charCodeAt(i);
    const url = URL.createObjectURL(new Blob([bytes], { type: "application/octet-stream" }));
    startDownload(url, reply.filename);
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    toast(t("secret.key downloaded. Keep it in another place."));
  };
  const downloadKey = async (values: Values) => {
    const reply = await api.post<{ filename: string; content_base64: string }>(`${backupsApi}/secret-key`, {
      password: String(values.password ?? ""),
    });
    finishKeyDownload(reply);
  };
  const downloadKeyAfterFreshSignIn = async () => {
    try {
      const reply = await api.post<{ filename: string; content_base64: string }>(`${backupsApi}/secret-key`, {});
      finishKeyDownload(reply);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    }
  };
  const hasLocalPassword = me.user.has_password === true && (me.user.auth_provider ?? "local") === "local";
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
                  {sees.prices && sees.costs && (
                  <a
                    className="btn quiet small"
                    href={`${backupsApi}/${encodeURIComponent(row.filename)}/download`}
                    download
                  >
                    {t("Download")}
                  </a>
                  )}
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
      {restoreNotice && (
        <Card title={t("Restore completed")}>
          <Stack>
            {restoreNotice.restore_code && (
              <>
                <strong>{t("One-time code for people with a second step of sign-in")}</strong>
                <p className="richtext"><Data>{restoreNotice.restore_code}</Data></p>
                <p>{t("They sign in with their password and this code, then set up the second step again.")}</p>
              </>
            )}
            {restoreNotice.enter_again.length > 0 && (
              <>
                <strong>{t("Enter these again")}</strong>
                <ul>
                  {restoreNotice.enter_again.map((item) => <li key={item}>{item}</li>)}
                </ul>
              </>
            )}
          </Stack>
        </Card>
      )}
      {restoreKeyProblem && (
        <Card title={t("This backup was made with another secret key")}>
          <Stack>
            <p>{restoreKeyProblem}</p>
            <p>{t("Give the old secret.key file on the Restore page, or go on without it.")}</p>
            <div className="row">
              <LinkButton to="/backups/restore" variant="primary">{t("Go to Restore Page")}</LinkButton>
              <Button onClick={() => void restore(true)}>{t("Go on without the old secret.key file")}</Button>
            </div>
          </Stack>
        </Card>
      )}
      <Card title={t("Keep the secret key")}>
        <Stack>
          <p>
            {t("A backup does not hold the secret.key file. Keep a copy of secret.key in another place too. Without it, a restore on another computer needs every person with a second step of sign-in to set it up again, and stored keys of services must be entered again.")}
          </p>
          {hasLocalPassword ? (
            <Form
              fields={[
                {
                  name: "password",
                  label: t("Your password"),
                  type: "password",
                  required: true,
                  autoComplete: "current-password",
                  help: t("Type your password again to download secret.key."),
                },
              ]}
              values={{}}
              submitLabel={t("Download secret.key")}
              onSubmit={downloadKey}
            />
          ) : (
            <Stack>
              <p>
                {t("Your office signs in with company sign-in. Sign out and sign in again, then download secret.key within five minutes.")}
              </p>
              <div>
                <Button onClick={() => void downloadKeyAfterFreshSignIn()}>{t("Download secret.key")}</Button>
              </div>
            </Stack>
          )}
        </Stack>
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
        onClose={() => { setRestoring(null); setRestoreKeyProblem(null); }}
        onDelete={() => restore(false)}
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
