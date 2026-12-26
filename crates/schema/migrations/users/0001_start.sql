CREATE TABLE permissions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    category TEXT NOT NULL,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_permissions_category ON permissions (category);
CREATE UNIQUE INDEX ix_permissions_name ON permissions (name);

CREATE TABLE roles (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    is_system_role INTEGER NOT NULL DEFAULT 0 CHECK (is_system_role IN (0,1)), -- bool
    hidden_module_ids TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_roles_name ON roles (name);

CREATE TABLE users (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    email TEXT,
    full_name TEXT,
    role TEXT NOT NULL DEFAULT 'user',
    created_at TEXT NOT NULL, -- instant
    last_login TEXT, -- instant
    last_seen_at TEXT, -- instant
    anonymized_at TEXT, -- instant
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    theme_preference TEXT,
    preferred_language TEXT,
    dismissed_release_version TEXT,
    oidc_sub TEXT,
    oidc_issuer TEXT,
    external_subject TEXT,
    external_issuer TEXT,
    scim_external_id TEXT UNIQUE,
    auth_provider TEXT NOT NULL DEFAULT 'local',
    avatar_filename TEXT,
    password_hash TEXT,
    password_change_required INTEGER NOT NULL DEFAULT 0 CHECK (password_change_required IN (0,1)), -- bool
    two_factor_enabled INTEGER NOT NULL DEFAULT 0 CHECK (two_factor_enabled IN (0,1)), -- bool
    two_factor_secret TEXT,
    two_factor_confirmed_at TEXT, -- instant
    email_notifications INTEGER NOT NULL DEFAULT 1 CHECK (email_notifications IN (0,1)), -- bool
    notification_overdue_invoices INTEGER NOT NULL DEFAULT 1 CHECK (notification_overdue_invoices IN (0,1)), -- bool
    notification_task_assigned INTEGER NOT NULL DEFAULT 1 CHECK (notification_task_assigned IN (0,1)), -- bool
    notification_task_comments INTEGER NOT NULL DEFAULT 1 CHECK (notification_task_comments IN (0,1)), -- bool
    notification_weekly_summary INTEGER NOT NULL DEFAULT 0 CHECK (notification_weekly_summary IN (0,1)), -- bool
    notification_remind_to_log INTEGER NOT NULL DEFAULT 0 CHECK (notification_remind_to_log IN (0,1)), -- bool
    reminder_to_log_time TEXT,
    smart_notifications_enabled INTEGER NOT NULL DEFAULT 0 CHECK (smart_notifications_enabled IN (0,1)), -- bool
    smart_notify_no_tracking INTEGER NOT NULL DEFAULT 1 CHECK (smart_notify_no_tracking IN (0,1)), -- bool
    smart_notify_long_timer INTEGER NOT NULL DEFAULT 1 CHECK (smart_notify_long_timer IN (0,1)), -- bool
    smart_notify_daily_summary INTEGER NOT NULL DEFAULT 1 CHECK (smart_notify_daily_summary IN (0,1)), -- bool
    smart_notify_browser INTEGER NOT NULL DEFAULT 0 CHECK (smart_notify_browser IN (0,1)), -- bool
    smart_notify_no_tracking_after TEXT,
    smart_notify_summary_at TEXT,
    smart_notify_break_reminder INTEGER NOT NULL DEFAULT 0 CHECK (smart_notify_break_reminder IN (0,1)), -- bool
    smart_notify_break_interval_minutes INTEGER NOT NULL DEFAULT 60,
    smart_notify_end_of_day INTEGER NOT NULL DEFAULT 0 CHECK (smart_notify_end_of_day IN (0,1)), -- bool
    smart_notify_end_of_day_time TEXT,
    smart_notify_missed_clock_in INTEGER NOT NULL DEFAULT 0 CHECK (smart_notify_missed_clock_in IN (0,1)), -- bool
    smart_notify_missed_clock_in_at TEXT,
    notification_missed_clock_in INTEGER NOT NULL DEFAULT 0 CHECK (notification_missed_clock_in IN (0,1)), -- bool
    timezone TEXT,
    timezone_source TEXT NOT NULL DEFAULT 'auto',
    date_format TEXT,
    time_format TEXT,
    week_start_day INTEGER NOT NULL DEFAULT 1,
    expand_time_entry_details INTEGER NOT NULL DEFAULT 0 CHECK (expand_time_entry_details IN (0,1)), -- bool
    time_rounding_enabled INTEGER NOT NULL DEFAULT 1 CHECK (time_rounding_enabled IN (0,1)), -- bool
    time_rounding_minutes INTEGER NOT NULL DEFAULT 1,
    pomodoro_length INTEGER NOT NULL DEFAULT 25,
    pomodoro_short_break INTEGER NOT NULL DEFAULT 5,
    pomodoro_long_break INTEGER NOT NULL DEFAULT 15,
    pomodoro_long_break_interval INTEGER NOT NULL DEFAULT 4,
    time_rounding_method TEXT NOT NULL DEFAULT 'nearest',
    time_rounding_minimum_minutes INTEGER NOT NULL DEFAULT 0,
    standard_hours_per_day INTEGER NOT NULL DEFAULT 80000, -- dec4
    overtime_include_weekends INTEGER NOT NULL DEFAULT 1 CHECK (overtime_include_weekends IN (0,1)), -- bool
    overtime_calculation_mode TEXT NOT NULL DEFAULT 'daily',
    standard_hours_per_week INTEGER, -- dec4
    daily_hour_limit_override INTEGER, -- dec4
    weekly_hour_limit_override INTEGER, -- dec4
    has_other_employers INTEGER NOT NULL DEFAULT 0 CHECK (has_other_employers IN (0,1)), -- bool
    other_employers_note TEXT,
    other_employers_declared_at TEXT, -- instant
    compliance_jurisdiction_preset TEXT,
    compliance_standard_daily_hours INTEGER, -- dec4
    compliance_standard_weekly_hours INTEGER, -- dec4
    client_portal_enabled INTEGER NOT NULL DEFAULT 0 CHECK (client_portal_enabled IN (0,1)), -- bool
    client_id INTEGER REFERENCES clients(id) ON DELETE SET NULL,
    portal_only INTEGER NOT NULL DEFAULT 0 CHECK (portal_only IN (0,1)), -- bool
    calendar_color_events TEXT,
    calendar_color_tasks TEXT,
    calendar_color_time_entries TEXT,
    calendar_default_view TEXT,
    keyboard_shortcuts_overrides TEXT, -- json
    dashboard_widget_ids TEXT, -- json
    dashboard_widget_order TEXT, -- json
    dashboard_grid TEXT, -- json
    ui_show_calendar INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_calendar IN (0,1)), -- bool
    ui_show_project_templates INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_project_templates IN (0,1)), -- bool
    ui_show_gantt_chart INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_gantt_chart IN (0,1)), -- bool
    ui_show_kanban_board INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_kanban_board IN (0,1)), -- bool
    ui_show_weekly_goals INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_weekly_goals IN (0,1)), -- bool
    ui_show_issues INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_issues IN (0,1)), -- bool
    ui_show_quotes INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_quotes IN (0,1)), -- bool
    ui_show_reports INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_reports IN (0,1)), -- bool
    ui_show_report_builder INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_report_builder IN (0,1)), -- bool
    ui_show_scheduled_reports INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_scheduled_reports IN (0,1)), -- bool
    ui_show_invoice_approvals INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_invoice_approvals IN (0,1)), -- bool
    ui_show_payment_gateways INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_payment_gateways IN (0,1)), -- bool
    ui_show_recurring_invoices INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_recurring_invoices IN (0,1)), -- bool
    ui_show_payments INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_payments IN (0,1)), -- bool
    ui_show_mileage INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_mileage IN (0,1)), -- bool
    ui_show_per_diem INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_per_diem IN (0,1)), -- bool
    ui_show_budget_alerts INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_budget_alerts IN (0,1)), -- bool
    ui_show_inventory INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_inventory IN (0,1)), -- bool
    ui_show_analytics INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_analytics IN (0,1)), -- bool
    ui_show_tools INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_tools IN (0,1)), -- bool
    ui_show_integrations INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_integrations IN (0,1)), -- bool
    ui_show_import_export INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_import_export IN (0,1)), -- bool
    ui_show_saved_filters INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_saved_filters IN (0,1)), -- bool
    ui_show_contacts INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_contacts IN (0,1)), -- bool
    ui_show_deals INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_deals IN (0,1)), -- bool
    ui_show_leads INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_leads IN (0,1)), -- bool
    ui_show_invoices INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_invoices IN (0,1)), -- bool
    ui_show_expenses INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_expenses IN (0,1)), -- bool
    ui_show_time_entry_templates INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_time_entry_templates IN (0,1)), -- bool
    ui_show_workflows INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_workflows IN (0,1)), -- bool
    ui_show_time_approvals INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_time_approvals IN (0,1)), -- bool
    ui_show_activity_feed INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_activity_feed IN (0,1)), -- bool
    ui_show_recurring_tasks INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_recurring_tasks IN (0,1)), -- bool
    ui_show_team_chat INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_team_chat IN (0,1)), -- bool
    ui_show_client_portal INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_client_portal IN (0,1)), -- bool
    ui_show_kiosk INTEGER NOT NULL DEFAULT 1 CHECK (ui_show_kiosk IN (0,1)), -- bool
    support_stats_reports_generated INTEGER NOT NULL DEFAULT 0,
    github_username TEXT,
    slack_user_id TEXT UNIQUE,
    theme_name TEXT DEFAULT 'default',
    theme_accent_color TEXT,
    theme_sidebar_style TEXT DEFAULT 'default',
    theme_font_size TEXT DEFAULT 'base',
    theme_border_radius TEXT DEFAULT 'default',
    UNIQUE (oidc_issuer, oidc_sub)
) STRICT;
CREATE INDEX ix_users_client_id ON users (client_id);
CREATE INDEX ix_users_email ON users (email);
CREATE UNIQUE INDEX ix_users_external_issuer_subject ON users (external_issuer, external_subject);
CREATE UNIQUE INDEX ix_users_scim_external_id ON users (scim_external_id);
CREATE UNIQUE INDEX ix_users_slack_user_id ON users (slack_user_id);
CREATE UNIQUE INDEX ix_users_username ON users (username);

CREATE TABLE deleted_usernames (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    username TEXT NOT NULL UNIQUE,
    deleted_at TEXT NOT NULL, -- instant
    deleted_by_user_id INTEGER REFERENCES users(id) ON DELETE SET NULL
) STRICT;
CREATE UNIQUE INDEX ix_deleted_usernames_username ON deleted_usernames (username);

CREATE TABLE oauth_applications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id TEXT NOT NULL UNIQUE,
    client_secret_hash TEXT,
    name TEXT NOT NULL,
    description TEXT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    redirect_uris TEXT NOT NULL, -- json
    allowed_scopes TEXT NOT NULL DEFAULT '',
    grant_types TEXT NOT NULL, -- json
    is_confidential INTEGER NOT NULL DEFAULT 1 CHECK (is_confidential IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_oauth_applications_client_id ON oauth_applications (client_id);
CREATE INDEX ix_oauth_applications_owner_user_id ON oauth_applications (owner_user_id);

CREATE TABLE role_permissions (
    role_id INTEGER NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    permission_id INTEGER NOT NULL REFERENCES permissions(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    PRIMARY KEY (role_id, permission_id)
) STRICT;

CREATE TABLE user_roles (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    role_id INTEGER NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    assigned_at TEXT NOT NULL, -- instant
    PRIMARY KEY (user_id, role_id)
) STRICT;

CREATE TABLE user_smart_notification_dismissals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    local_date TEXT NOT NULL,
    kind TEXT NOT NULL,
    dismissed_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, local_date, kind)
) STRICT;
CREATE INDEX ix_user_smart_notification_dismissals_user_id ON user_smart_notification_dismissals (user_id);

CREATE TABLE oauth_access_tokens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token_hash TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    application_id INTEGER NOT NULL REFERENCES oauth_applications(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    scopes TEXT NOT NULL DEFAULT '',
    expires_at TEXT NOT NULL, -- instant
    revoked_at TEXT, -- instant
    refresh_token_hash TEXT UNIQUE,
    refresh_expires_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    last_used_at TEXT, -- instant
    usage_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX ix_oauth_access_tokens_application_id ON oauth_access_tokens (application_id);
CREATE UNIQUE INDEX ix_oauth_access_tokens_refresh_token_hash ON oauth_access_tokens (refresh_token_hash);
CREATE UNIQUE INDEX ix_oauth_access_tokens_token_hash ON oauth_access_tokens (token_hash);
CREATE INDEX ix_oauth_access_tokens_user_id ON oauth_access_tokens (user_id);
