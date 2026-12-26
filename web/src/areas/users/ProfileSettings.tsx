import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Card, ErrorBox, Form, LANGUAGES, LinkButton, Loading, PageHead, Stack, t, useToast, type Field, type Values } from "../../kit";
import type { ProfileSettings as Settings } from "./types/index.ts";

const zones = (): string[] => {
  const intl = Intl as unknown as { supportedValuesOf?: (key: string) => string[] };
  return intl.supportedValuesOf?.("timeZone") ?? ["UTC", "Europe/Amsterdam", "Europe/Rome", "America/New_York", "Asia/Tokyo"];
};

export default function ProfileSettings() {
  const client = useQueryClient();
  const toast = useToast();
  const settings = useQuery({ queryKey: ["settings", "profile"], queryFn: () => api.get<Settings>("/api/v1/settings/profile") });
  const saved = async (values: Values) => {
    await api.put("/api/v1/settings/profile", values);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["settings", "profile"] }),
      client.invalidateQueries({ queryKey: ["profile"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    toast(t("Settings saved successfully"));
  };
  const card = (title: string, fields: Field[], values: Values) => (
    <Card title={title}>
      <Form fields={fields} values={values} submitLabel={t("Save Settings")} onSubmit={saved} />
    </Card>
  );
  if (settings.isPending) return <Loading />;
  if (settings.error) return <ErrorBox error={settings.error} retry={() => void settings.refetch()} />;
  if (!settings.data) return null;
  const s = settings.data;
  const roundingMinutes = [
    { value: "1", label: t("No personal interval (use the office setting)") },
    ...[5, 10, 15, 30, 60].map((m) => ({ value: String(m), label: t("{count} minutes", { count: m }) })),
  ];
  const minimums = [
    { value: "0", label: t("No minimum") },
    ...[5, 10, 15, 30, 60].map((m) => ({ value: String(m), label: t("{count} minutes", { count: m }) })),
  ];
  const regional = { ...s, timezone: s.timezone_source === "auto" ? "auto" : (s.timezone ?? "") };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Profile and preferences")}
        sub={t("Manage your account settings and preferences")}
        actions={
          <>
            <LinkButton to="/profile">{t("My Profile")}</LinkButton>
            <LinkButton to="/change-password">{t("Change Password")}</LinkButton>
            <LinkButton to="/profile/2fa">{t("Two-factor authentication")}</LinkButton>
          </>
        }
      />
      {card(t("Profile Information"), [
        { name: "full_name", label: t("Full Name"), type: "text", autoComplete: "name" },
        { name: "email", label: t("Email Address"), type: "text", autoComplete: "email", help: t("Required for email notifications") },
        { name: "slack_user_id", label: t("Slack User ID"), type: "text", placeholder: "U1234567890", help: t("Optional. Link your Slack account for /in, /brb, /back, /out attendance commands. Your profile email is matched automatically when possible.") },
      ], s)}
      {card(t("Display Preferences"), [
        {
          name: "theme_preference",
          label: t("Theme"),
          type: "choice",
          placeholder: t("System Default"),
          options: [{ value: "light", label: t("Light") }, { value: "dark", label: t("Dark") }],
        },
        { name: "expand_time_entry_details", label: t('Expand "More details" when logging time'), type: "switch", help: t("Show notes, tags and billable by default on the manual time entry form.") },
        {
          name: "preferred_language",
          label: t("Language"),
          type: "choice",
          placeholder: t("System Default"),
          options: Object.entries(LANGUAGES).map(([code, label]) => ({ value: code, label })),
        },
      ], s)}
      {card(t("Notification Preferences"), [
        { name: "email_notifications", label: t("Enable Email Notifications"), type: "switch", help: t("Master switch for all email notifications") },
        { name: "notification_overdue_invoices", label: t("Overdue Invoice Notifications"), type: "switch" },
        { name: "notification_task_assigned", label: t("Task Assignment Notifications"), type: "switch" },
        { name: "notification_task_comments", label: t("Comment & Mention Notifications"), type: "switch" },
        { name: "notification_weekly_summary", label: t("Weekly Time Summary Email"), type: "switch" },
        { name: "notification_remind_to_log", label: t("Remind me to log time at end of day"), type: "switch" },
        { name: "reminder_to_log_time", label: t("Reminder time (your timezone)"), type: "time", showIf: (v) => Boolean(v.notification_remind_to_log) },
        { name: "notification_missed_clock_in", label: t("Email me if I forgot to start my workday"), type: "switch" },
        { name: "smart_notifications_enabled", label: t("Enable smart notifications on this device"), type: "switch" },
        { name: "smart_notify_no_tracking", label: t("Nudge when no time logged today (uses hour from app settings or override below)"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_long_timer", label: t("Alert when a timer runs longer than the configured threshold"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_daily_summary", label: t("End-of-day summary (logged hours today)"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_browser", label: t("Also use browser notifications when permission is granted"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_break_reminder", label: t("Remind me to take a break every N minutes while a timer is running"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_break_interval_minutes", label: t("Break interval (minutes)"), type: "number", showIf: (v) => Boolean(v.smart_notifications_enabled) && Boolean(v.smart_notify_break_reminder), help: t("Between 15 and 240 minutes.") },
        { name: "smart_notify_end_of_day", label: t("Remind me at end of day to wrap up"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_end_of_day_time", label: t("End of day time (your timezone)"), type: "time", showIf: (v) => Boolean(v.smart_notifications_enabled) && Boolean(v.smart_notify_end_of_day) },
        { name: "smart_notify_missed_clock_in", label: t("Remind me if I forgot to start my workday"), type: "switch", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_missed_clock_in_at", label: t("Missed workday reminder time (your timezone)"), type: "time", showIf: (v) => Boolean(v.smart_notifications_enabled) && Boolean(v.smart_notify_missed_clock_in) },
        { name: "smart_notify_no_tracking_after", label: t("No-tracking nudge hour (optional override)"), type: "time", showIf: (v) => Boolean(v.smart_notifications_enabled) },
        { name: "smart_notify_summary_at", label: t("Summary hour (optional override)"), type: "time", showIf: (v) => Boolean(v.smart_notifications_enabled) },
      ], s)}
      {card(t("Focus / Pomodoro Defaults"), [
        { name: "pomodoro_length", label: t("Focus length (minutes)"), type: "number", help: t("Default lengths used when starting a focus session from the Timer page.") },
        { name: "pomodoro_short_break", label: t("Short break (minutes)"), type: "number" },
        { name: "pomodoro_long_break", label: t("Long break (minutes)"), type: "number" },
        { name: "pomodoro_long_break_interval", label: t("Long break every N cycles"), type: "number" },
      ], s)}
      {card(t("Time Rounding Preferences"), [
        { name: "time_rounding_enabled", label: t("Enable Time Rounding"), type: "switch", help: t("Round time entries to configured intervals") },
        { name: "time_rounding_minutes", label: t("Rounding Interval"), type: "choice", options: roundingMinutes, help: t("Time entries will be rounded to this interval.") },
        {
          name: "time_rounding_method",
          label: t("Rounding Method"),
          type: "choice",
          options: [
            { value: "nearest", label: t("Nearest") },
            { value: "up", label: t("Round up") },
            { value: "down", label: t("Round down") },
            { value: "boundary", label: t("Start down, end up") },
          ],
          help: t("Boundary mode rounds start down and end up to interval markers."),
        },
        { name: "time_rounding_minimum_minutes", label: t("Minimum Entry Duration"), type: "choice", options: minimums, help: t("Short entries are raised to this billable minimum after rounding.") },
      ], s)}
      {card(t("Overtime Settings"), [
        {
          name: "overtime_calculation_mode",
          label: t("Calculate overtime by"),
          type: "choice",
          options: [{ value: "daily", label: t("Daily hours") }, { value: "weekly", label: t("Weekly hours") }],
          help: t("Choose whether overtime is calculated per day or per week, and set your standard hours accordingly."),
        },
        { name: "standard_hours_per_day", label: t("Standard Hours Per Day"), type: "number", showIf: (v) => v.overtime_calculation_mode !== "weekly", help: t("Typically 8 hours for a full-time job. Between 0.5 and 24.") },
        { name: "standard_hours_per_week", label: t("Standard Hours Per Week"), type: "number", showIf: (v) => v.overtime_calculation_mode === "weekly", help: t("e.g. 20 for a part-time week, 40 for full-time. Leave blank to use daily hours times five.") },
        { name: "overtime_include_weekends", label: t("Count weekend hours in overtime"), type: "switch", help: t("When unchecked, any hours worked on Saturday or Sunday are always counted as overtime.") },
        { name: "daily_hour_limit_override", label: t("Daily limit (hours)"), type: "number", help: t("Leave blank to use system defaults from Admin settings.") },
        { name: "weekly_hour_limit_override", label: t("Weekly limit (hours)"), type: "number", help: t("Leave blank to use system defaults from Admin settings.") },
        { name: "has_other_employers", label: t("I also work for another employer"), type: "switch", help: t("If you also work for another employer, declare it here for compliance with cumulative hour limits.") },
        { name: "other_employers_note", label: t("Note (optional)"), type: "textarea", placeholder: t("e.g. part-time at another company") },
      ], s)}
      {card(t("Attendance Compliance"), [
        {
          name: "compliance_jurisdiction_preset",
          label: t("Attendance rules preset"),
          type: "choice",
          placeholder: t("Use the office setting"),
          options: [
            { value: "custom", label: t("Custom") },
            { value: "belgium", label: t("Belgium (2027)") },
            { value: "eu_generic", label: t("EU generic") },
          ],
          help: t("Use your own attendance rules instead of the office rules."),
        },
        { name: "compliance_standard_daily_hours", label: t("Standard daily hours"), type: "number", help: t("Leave blank to use the office setting. Between 1 and 12.") },
        { name: "compliance_standard_weekly_hours", label: t("Standard weekly hours"), type: "number", help: t("Leave blank to use the office setting. Between 1 and 60.") },
      ], s)}
      {card(t("Regional Settings"), [
        {
          name: "timezone",
          label: t("Timezone"),
          type: "choice",
          placeholder: t("System Default"),
          options: [
            { value: "auto", label: t("Automatic (follow device)") },
            ...zones().map((z) => ({ value: z, label: z })),
          ],
          help: t("Automatic follows the timezone of your device — ideal when travelling."),
        },
        {
          name: "date_format",
          label: t("Date Format"),
          type: "choice",
          placeholder: t("Use system default"),
          options: [
            { value: "YYYY-MM-DD", label: "YYYY-MM-DD (2025-01-22)" },
            { value: "MM/DD/YYYY", label: "MM/DD/YYYY (01/22/2025)" },
            { value: "DD/MM/YYYY", label: "DD/MM/YYYY (22/01/2025)" },
            { value: "DD.MM.YYYY", label: "DD.MM.YYYY (22.01.2025)" },
          ],
        },
        {
          name: "time_format",
          label: t("Time Format"),
          type: "choice",
          placeholder: t("Use system default"),
          options: [
            { value: "24h", label: t("24-hour (14:30)") },
            { value: "12h", label: t("12-hour (2:30 PM)") },
          ],
        },
        {
          name: "week_start_day",
          label: t("Week Starts On"),
          type: "choice",
          options: [
            { value: "0", label: t("Sunday") },
            { value: "1", label: t("Monday") },
            { value: "6", label: t("Saturday") },
          ],
        },
        {
          name: "calendar_default_view",
          label: t("Calendar default view"),
          type: "choice",
          placeholder: t("Remember last view"),
          options: [
            { value: "day", label: t("Day") },
            { value: "week", label: t("Week") },
            { value: "month", label: t("Month") },
          ],
        },
      ], regional)}
    </Stack>
  );
}
