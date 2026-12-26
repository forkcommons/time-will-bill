import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  ApiError,
  Badge,
  Card,
  Data,
  Form,
  Grid,
  LinkButton,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import type { RestoreReply } from "./types/index.ts";

export default function RestorePage() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [mismatch, setMismatch] = useState<{ message: string; willNotWork: string[] } | null>(null);
  const [done, setDone] = useState<RestoreReply | null>(null);
  const onSubmit = async (values: Values) => {
    if (!values.confirm) {
      const message = t("Please confirm that you have a recent backup of the current database.");
      throw new ApiError(422, message, "", { confirm: message });
    }
    if (!values.backup_file) throw new ApiError(422, t("Please fill in this field."), "", { backup_file: t("Please fill in this field.") });
    const form = new FormData();
    form.append("backup_file", values.backup_file as File);
    if (values.secret_key instanceof File) form.append("secret_key", values.secret_key);
    if (values.without_key) form.append("without_key", "1");
    let reply: RestoreReply;
    try {
      reply = await api.post<RestoreReply>("/api/v1/backups/restore", form);
    } catch (error) {
      if (error instanceof ApiError && error.code === "secret_key_mismatch") {
        const data = error.data as { will_not_work?: string[] } | null;
        setMismatch({ message: error.message, willNotWork: data?.will_not_work ?? [] });
        return;
      }
      throw error;
    }
    setMismatch(null);
    await client.invalidateQueries({ queryKey: ["backups"] });
    if (reply.restore_code || reply.enter_again.length > 0) {
      setDone(reply);
      return;
    }
    toast(t("Restore completed successfully!"));
    await navigate("/backups");
  };
  if (done) {
    return (
      <Stack gap="large">
        <PageHead title={t("Restore Backup")} sub={t("The backup is back in this data folder")} back={{ to: "/backups", label: t("Backups") }} />
        <Card title={t("Restore completed")}>
          <Stack>
            <p>{t("The old secret.key was not used. The second step of sign-in and the stored keys of services need your help now.")}</p>
            {done.restore_code && (
              <Stack gap="small">
                <strong>{t("One-time code for people with a second step of sign-in")}</strong>
                <p className="richtext"><Data>{done.restore_code}</Data></p>
                <p>
                  {t("Give this code to each person who has the second step. They sign in with their password and this code, then set up the second step again.")}
                </p>
              </Stack>
            )}
            {done.enter_again.length > 0 && (
              <Stack gap="small">
                <strong>{t("Enter these again")}</strong>
                <ul>
                  {done.enter_again.map((item) => <li key={item}>{item}</li>)}
                </ul>
              </Stack>
            )}
            <div>
              <LinkButton to="/backups" variant="primary">{t("Go to Backups")}</LinkButton>
            </div>
          </Stack>
        </Card>
      </Stack>
    );
  }
  return (
    <Stack gap="large">
      <PageHead
        title={t("Restore Backup")}
        sub={t("Restore your database from a backup file")}
        back={{ to: "/backups", label: t("Backups") }}
        actions={<Badge tone="bad">{t("Danger Operation")}</Badge>}
      />
      {mismatch && (
        <Card title={t("This backup was made with another secret key")}>
          <Stack>
            <p>{mismatch.message}</p>
            {mismatch.willNotWork.length > 0 && (
              <ul>
                {mismatch.willNotWork.map((item) => <li key={item}>{item}</li>)}
              </ul>
            )}
            <p>
              {t("Give the old secret.key file below, or switch on \"Go on without the old secret.key file\" and send the form again.")}
            </p>
          </Stack>
        </Card>
      )}
      <Card title={t("Critical Warning")}>
        <ul>
          <li><strong>{t("This will replace ALL current data in your database!")}</strong></li>
          <li>{t("All current time entries, projects, users, and settings will be overwritten")}</li>
          <li>{t("Make sure you have a current backup before proceeding")}</li>
          <li>{t("This action cannot be undone once completed")}</li>
        </ul>
      </Card>
      <Grid min={20}>
        <Card title={t("Upload Backup File")}>
          <Form
            fields={[
              {
                name: "backup_file",
                label: t("Select Backup Archive (.zip)"),
                type: "file",
                accept: ".zip",
                required: true,
                help: t("ZIP archive only (created by backup function)"),
              },
              {
                name: "secret_key",
                label: t("Old secret.key file"),
                type: "file",
                help: t("Only when the backup was made on another computer. A backup does not hold secret.key, so keep it in another place too."),
              },
              {
                name: "without_key",
                label: t("Go on without the old secret.key file"),
                type: "switch",
                help: t("People with a second step of sign-in must set it up again with a one-time code; stored keys of services must be entered again."),
              },
              {
                name: "confirm",
                label: t("I understand that this will permanently replace all current data and I have a recent backup of the current database."),
                type: "switch",
              },
            ]}
            values={{ confirm: false, without_key: false }}
            submitLabel={t("Restore Database")}
            cancelLabel={t("Cancel")}
            onCancel={() => void navigate("/backups")}
            onSubmit={onSubmit}
          />
        </Card>
        <Stack>
          <Card title={t("Pre-Restore Checklist")}>
            <ul>
              <li>{t("Create a backup of current data")}</li>
              <li>{t("Verify backup file integrity")}</li>
              <li>{t("Ensure no users are actively working")}</li>
              <li>{t("Stop all running timers")}</li>
              <li>{t("Note current system state")}</li>
            </ul>
          </Card>
          <Card title={t("What Gets Restored")}>
            <ul>
              <li>{t("Complete database")}</li>
              <li>{t("All users & permissions")}</li>
              <li>{t("All time entries")}</li>
              <li>{t("Projects & tasks")}</li>
              <li>{t("Invoices & expenses")}</li>
              <li>{t("System settings")}</li>
              <li>{t("Uploaded files")}</li>
            </ul>
          </Card>
          <Card title={t("After Restore")}>
            <ul>
              <li>{t("Log in again with your credentials")}</li>
              <li>{t("Verify data integrity")}</li>
              <li>{t("Review system settings")}</li>
              <li>{t("Check user permissions")}</li>
              <li>{t("Test critical functions")}</li>
            </ul>
            <div>
              <LinkButton to="/" small>{t("Go to Dashboard")}</LinkButton>
            </div>
          </Card>
        </Stack>
      </Grid>
    </Stack>
  );
}
