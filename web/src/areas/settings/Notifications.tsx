import { msg, SettingsPage, type SettingsPageDef } from "../../kit";
import { notificationFields } from "./pages.ts";

const page: SettingsPageDef = {
  id: "notifications",
  title: msg("Notifications"),
  intro: msg("Choose which mails the program sends you."),
  scope: "you",
  path: "/api/v1/settings/notifications",
  fields: notificationFields,
};

export default function Notifications() {
  return <SettingsPage page={page} />;
}
