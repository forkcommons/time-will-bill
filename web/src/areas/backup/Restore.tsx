import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "react-router";
import {
  api,
  ApiError,
  Badge,
  Card,
  Form,
  Grid,
  LinkButton,
  PageHead,
  Stack,
  t,
  toFormData,
  useToast,
  type Values,
} from "../../kit";
import type { RestoreReply } from "./types/index.ts";

export default function RestorePage() {
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const onSubmit = async (values: Values) => {
    if (!values.confirm) {
      const message = t("Please confirm that you have a recent backup of the current database.");
      throw new ApiError(422, message, "", { confirm: message });
    }
    if (!values.backup_file) throw new ApiError(422, t("Please fill in this field."), "", { backup_file: t("Please fill in this field.") });
    const data = toFormData({ backup_file: values.backup_file });
    await api.post<RestoreReply>("/api/v1/backups/restore", data);
    await client.invalidateQueries({ queryKey: ["backups"] });
    toast(t("Restore completed successfully!"));
    await navigate("/backups");
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Restore Backup")}
        sub={t("Restore your database from a backup file")}
        back={{ to: "/backups", label: t("Backups") }}
        actions={<Badge tone="bad">{t("Danger Operation")}</Badge>}
      />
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
                name: "confirm",
                label: t("I understand that this will permanently replace all current data and I have a recent backup of the current database."),
                type: "switch",
              },
            ]}
            values={{ confirm: false }}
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
