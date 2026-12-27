//! The provider registry of the links area: who exists, what each needs, the OAuth flow, token
//! renewal and the connection test.
//!
//! The old program spread this over `app/integrations/*.py`, `app/services/integration_service.py`
//! and `app/routes/integrations.py`. Calls to outside services follow the public docs kept in
//! `tools/services/`; tests point them at a stand-in server.

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::http::{self, Reply};
use twb_core::{App, Error, Instant, Reader, Result, Tx};

use crate::store::{self, Credentials, Integration, NewCredentials};

#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfigOption {
    pub value: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfigField {
    pub name: String,
    pub kind: String,
    pub label: String,
    pub description: String,
    pub help: String,
    pub placeholder: Option<String>,
    pub default: Value,
    pub required: bool,
    pub options: Vec<ConfigOption>,
    pub section: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfigSection {
    pub title: String,
    pub description: String,
    pub fields: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfigSchema {
    pub fields: Vec<ConfigField>,
    pub required: Vec<String>,
    pub sections: Vec<ConfigSection>,
    pub sync_settings: Value,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProviderSummary {
    pub provider: String,
    pub display_name: String,
    pub description: String,
    pub icon: String,
    pub is_global: bool,
    /// oauth | api_key | personal_token | bot_token | file_export | config | trello
    pub auth_kind: String,
    pub has_setup_wizard: bool,
}

#[derive(Debug, Clone, Serialize, TS, Default)]
pub struct SyncResult {
    pub success: bool,
    pub message: String,
    pub synced_count: i64,
    pub synced_items: Option<i64>,
    pub errors: Vec<String>,
    pub filename: Option<String>,
    pub path: Option<String>,
    pub imported: Option<i64>,
    pub skipped: Option<i64>,
}

impl SyncResult {
    pub fn synced_count(&self) -> i64 {
        self.synced_items.unwrap_or(self.synced_count)
    }

    pub fn ok(message: impl Into<String>, count: i64) -> SyncResult {
        SyncResult {
            success: true,
            message: message.into(),
            synced_count: count,
            synced_items: Some(count),
            ..SyncResult::default()
        }
    }

    pub fn failed(message: impl Into<String>) -> SyncResult {
        SyncResult {
            success: false,
            message: message.into(),
            ..SyncResult::default()
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TestResult {
    pub success: bool,
    pub message: String,
}

impl TestResult {
    pub fn ok(message: impl Into<String>) -> TestResult {
        TestResult {
            success: true,
            message: message.into(),
        }
    }
    pub fn failed(message: impl Into<String>) -> TestResult {
        TestResult {
            success: false,
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Tokens {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at: Option<Instant>,
    pub token_type: String,
    pub scope: Option<String>,
    pub extra_data: Value,
    pub realm_id: Option<String>,
    pub tenant_id: Option<String>,
}

// ---------------------------------------------------------------------------- provider list

pub const PROVIDERS: &[(&str, &str, &str, &str, &str, &str)] = &[
    (
        "quickbooks",
        "QuickBooks Online",
        "Sync invoices, expenses, and payments with QuickBooks",
        "quickbooks",
        "oauth",
        "true",
    ),
    (
        "xero",
        "Xero",
        "Sync invoices, expenses, and payments with Xero",
        "xero",
        "oauth",
        "true",
    ),
    (
        "sage",
        "Sage Business Cloud",
        "Sync invoices, contacts, and payments with Sage",
        "sage",
        "oauth",
        "true",
    ),
    (
        "datev",
        "DATEV",
        "Export invoices as DATEV EXTF Buchungsstapel CSV",
        "datev",
        "file_export",
        "true",
    ),
    (
        "dexxter",
        "Dexxter",
        "Export sales invoices as PDF (+ optional UBL) for upload into Dexxter",
        "dexxter",
        "file_export",
        "true",
    ),
    (
        "gusto",
        "Gusto",
        "Push time entries as payroll hours to Gusto",
        "gusto",
        "oauth",
        "true",
    ),
    (
        "adp",
        "ADP Workforce Now",
        "Push payroll batches to ADP Workforce Now",
        "adp",
        "oauth",
        "true",
    ),
    (
        "slack",
        "Slack",
        "Send notifications and sync with Slack",
        "slack",
        "oauth",
        "true",
    ),
    (
        "slack_connector",
        "Slack notifications",
        "Notify a Slack channel on timer events and run /tt slash commands",
        "slack",
        "bot_token",
        "false",
    ),
    (
        "jira",
        "Jira",
        "Sync issues and track time in Jira",
        "jira",
        "oauth",
        "true",
    ),
    (
        "asana",
        "Asana",
        "Sync tasks and projects with Asana",
        "asana",
        "oauth",
        "true",
    ),
    (
        "trello",
        "Trello",
        "Sync boards and cards with Trello",
        "trello",
        "trello",
        "true",
    ),
    (
        "github",
        "GitHub",
        "Sync issues and track time from GitHub",
        "github",
        "oauth",
        "true",
    ),
    (
        "github_connector",
        "GitHub issues",
        "Auto-create tasks from GitHub issues and run a timer on assignment",
        "github",
        "personal_token",
        "false",
    ),
    (
        "gitlab",
        "GitLab",
        "Sync issues and track time from GitLab",
        "gitlab",
        "oauth",
        "true",
    ),
    (
        "gmail",
        "Gmail",
        "Sync Gmail threads into CRM (clients, leads, deals)",
        "gmail",
        "oauth",
        "true",
    ),
    (
        "outlook_email",
        "Outlook Email",
        "Sync Outlook / Microsoft 365 mail into CRM",
        "outlook",
        "oauth",
        "true",
    ),
    (
        "linear",
        "Linear",
        "Import Linear issues as tasks",
        "tasks",
        "api_key",
        "true",
    ),
    (
        "microsoft_teams",
        "Microsoft Teams",
        "Send notifications and sync with Microsoft Teams",
        "microsoft-teams",
        "oauth",
        "true",
    ),
    (
        "activitywatch",
        "ActivityWatch",
        "Import window and web activity from ActivityWatch (aw-server) as automatic time entries",
        "desktop",
        "config",
        "false",
    ),
];

pub fn summary(provider: &str) -> Option<ProviderSummary> {
    PROVIDERS
        .iter()
        .find(|p| p.0 == provider)
        .map(|p| ProviderSummary {
            provider: p.0.to_owned(),
            display_name: p.1.to_owned(),
            description: p.2.to_owned(),
            icon: p.3.to_owned(),
            // One list of per-user providers, shared with the connect, callback and manage doors.
            is_global: !crate::store::is_per_user(p.0),
            auth_kind: p.4.to_owned(),
            has_setup_wizard: has_setup_wizard(p.0),
        })
}

/// The web address of the program, for URLs that other services call back.
pub async fn app_base(app: &App) -> String {
    let value: String = app
        .read(|r| Ok(r.setting::<String>("app_base_url").unwrap_or_default()))
        .await
        .unwrap_or_default();
    let trimmed = value.trim().trim_end_matches('/').to_owned();
    if trimmed.is_empty() {
        "http://localhost".to_owned()
    } else {
        trimmed
    }
}

pub fn display_name(provider: &str) -> String {
    summary(provider)
        .map(|p| p.display_name)
        .unwrap_or_else(|| provider.replace('_', " "))
}

pub fn has_setup_wizard(provider: &str) -> bool {
    matches!(
        provider,
        "jira"
            | "gitlab"
            | "quickbooks"
            | "xero"
            | "github"
            | "asana"
            | "trello"
            | "linear"
            | "microsoft_teams"
            | "outlook_calendar"
            | "datev"
            | "dexxter"
            | "adp"
            | "gusto"
            | "sage"
            | "gmail"
            | "outlook_email"
    )
}

pub fn all_summaries() -> Vec<ProviderSummary> {
    PROVIDERS
        .iter()
        .map(|p| summary(p.0).expect("listed"))
        .collect()
}

// ---------------------------------------------------------------------------- schema helpers

fn opt(value: &str, label: &str) -> ConfigOption {
    ConfigOption {
        value: value.to_owned(),
        label: label.to_owned(),
    }
}

struct Builder {
    fields: Vec<ConfigField>,
    sections: Vec<ConfigSection>,
    required: Vec<String>,
}

impl Builder {
    fn new() -> Builder {
        Builder {
            fields: Vec::new(),
            sections: Vec::new(),
            required: Vec::new(),
        }
    }

    fn section(&mut self, title: &str, description: &str) {
        self.sections.push(ConfigSection {
            title: title.to_owned(),
            description: description.to_owned(),
            fields: Vec::new(),
        });
    }

    fn field(&mut self, field: ConfigField) {
        let section = self
            .sections
            .last()
            .map(|s| s.title.clone())
            .unwrap_or_else(|| "Settings".to_owned());
        if let Some(last) = self.sections.last_mut() {
            last.fields.push(field.name.clone());
        }
        if field.required {
            self.required.push(field.name.clone());
        }
        self.fields.push(ConfigField { section, ..field });
    }

    fn text(&mut self, name: &str, label: &str, description: &str, help: &str) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "text".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: help.to_owned(),
            placeholder: None,
            default: Value::Null,
            required: false,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn required_text(&mut self, name: &str, label: &str, description: &str, help: &str) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "text".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: help.to_owned(),
            placeholder: None,
            default: Value::Null,
            required: true,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn url(&mut self, name: &str, label: &str, description: &str, help: &str, required: bool) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "url".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: help.to_owned(),
            placeholder: Some("https://example.com".to_owned()),
            default: Value::Null,
            required,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn password(&mut self, name: &str, label: &str, description: &str, help: &str, required: bool) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "password".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: help.to_owned(),
            placeholder: None,
            default: Value::Null,
            required,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn boolean(&mut self, name: &str, label: &str, description: &str, default: bool) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "boolean".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: String::new(),
            placeholder: None,
            default: Value::Bool(default),
            required: false,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn number(
        &mut self,
        name: &str,
        label: &str,
        description: &str,
        default: Option<i64>,
        required: bool,
    ) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "number".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: String::new(),
            placeholder: None,
            default: default.map(Value::from).unwrap_or(Value::Null),
            required,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn select(
        &mut self,
        name: &str,
        label: &str,
        description: &str,
        options: Vec<ConfigOption>,
        default: &str,
    ) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "select".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: String::new(),
            placeholder: None,
            default: Value::String(default.to_owned()),
            required: false,
            options,
            section: String::new(),
        });
    }

    fn array(
        &mut self,
        name: &str,
        label: &str,
        description: &str,
        options: Vec<ConfigOption>,
        default: Vec<&str>,
    ) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "array".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: String::new(),
            placeholder: None,
            default: json!(default),
            required: false,
            options,
            section: String::new(),
        });
    }

    fn json(&mut self, name: &str, label: &str, description: &str, help: &str, placeholder: &str) {
        self.field(ConfigField {
            name: name.to_owned(),
            kind: "json".to_owned(),
            label: label.to_owned(),
            description: description.to_owned(),
            help: help.to_owned(),
            placeholder: Some(placeholder.to_owned()),
            default: Value::Null,
            required: false,
            options: Vec::new(),
            section: String::new(),
        });
    }

    fn build(self, sync_settings: Value, steps: Vec<&str>) -> ConfigSchema {
        ConfigSchema {
            fields: self.fields,
            required: self.required,
            sections: self.sections,
            sync_settings,
            steps: steps.into_iter().map(str::to_owned).collect(),
        }
    }
}

fn sync_direction_options(provider: &str) -> Vec<ConfigOption> {
    vec![
        opt(
            &format!("{provider}_to_timetracker"),
            &format!("{provider} → Time Will Bill (Import only)"),
        ),
        opt(
            &format!("timetracker_to_{provider}"),
            &format!("Time Will Bill → {provider} (Export only)"),
        ),
        opt("bidirectional", "Bidirectional (Two-way sync)"),
    ]
}

fn interval_options(with_weekly: bool) -> Vec<ConfigOption> {
    let mut v = vec![
        opt("manual", "Manual only"),
        opt("hourly", "Every hour"),
        opt("daily", "Daily"),
    ];
    if with_weekly {
        v.push(opt("weekly", "Weekly"));
    }
    v
}

fn sync_items_options(items: &[(&str, &str)]) -> Vec<ConfigOption> {
    items.iter().map(|(v, l)| opt(v, l)).collect()
}

/// The configuration form of one provider, as the old `get_config_schema` gave it.
pub fn config_schema(provider: &str) -> ConfigSchema {
    let mut b = Builder::new();
    let sync = match provider {
        "quickbooks" => {
            b.section(
                "Connection Settings",
                "Configure your QuickBooks connection",
            );
            b.required_text("realm_id", "Company ID (Realm ID)", "QuickBooks company ID (realm ID)", "Find your company ID in QuickBooks after connecting. It's automatically set during OAuth.");
            b.boolean(
                "use_sandbox",
                "Use Sandbox",
                "Use QuickBooks sandbox environment for testing",
                true,
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between QuickBooks and Time Will Bill",
                sync_direction_options("quickbooks"),
                "timetracker_to_quickbooks",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("invoices", "Invoices"),
                    ("expenses", "Expenses"),
                    ("payments", "Payments"),
                    ("customers", "Customers"),
                ]),
                vec!["invoices", "expenses"],
            );
            b.boolean(
                "sync_invoices",
                "Sync Invoices",
                "Enable invoice synchronization",
                true,
            );
            b.boolean(
                "sync_expenses",
                "Sync Expenses",
                "Enable expense synchronization",
                true,
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when invoices or expenses are created/updated",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.section("Data Mapping", "Map Time Will Bill data to QuickBooks");
            b.text(
                "default_expense_account_id",
                "Default Expense Account ID",
                "QuickBooks account ID to use for expenses when no mapping is configured",
                "Find account IDs in QuickBooks Chart of Accounts",
            );
            b.json(
                "customer_mappings",
                "Customer Mappings",
                "JSON mapping of Time Will Bill client IDs to QuickBooks customer IDs",
                "Map your Time Will Bill clients to QuickBooks customers.",
                "{\"1\": \"qb_customer_id_123\"}",
            );
            b.json(
                "item_mappings",
                "Item Mappings",
                "JSON mapping of Time Will Bill invoice items to QuickBooks items",
                "Map your Time Will Bill services/products to QuickBooks items",
                "{\"service_1\": \"qb_item_id_123\"}",
            );
            b.json(
                "account_mappings",
                "Account Mappings",
                "JSON mapping of Time Will Bill expense categories to QuickBooks account IDs",
                "Map your Time Will Bill expense categories to QuickBooks accounts",
                "{\"expense_category_1\": \"qb_account_id_123\"}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_quickbooks", "sync_items": ["invoices", "expenses", "time_entries"], "sync_time_entries": false, "sync_approved_periods_only": true})
        }
        "xero" => {
            b.section("Connection Settings", "Configure your Xero connection");
            b.required_text("tenant_id", "Tenant ID", "Xero organisation tenant ID", "Find your tenant ID in Xero after connecting. It's automatically set during OAuth.");
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Xero and Time Will Bill",
                sync_direction_options("xero"),
                "timetracker_to_xero",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("invoices", "Invoices"),
                    ("expenses", "Expenses"),
                    ("payments", "Payments"),
                    ("contacts", "Contacts"),
                ]),
                vec!["invoices", "expenses"],
            );
            b.boolean(
                "sync_invoices",
                "Sync Invoices",
                "Enable invoice synchronization",
                true,
            );
            b.boolean(
                "sync_expenses",
                "Sync Expenses",
                "Enable expense synchronization",
                true,
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when invoices or expenses are created/updated",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.section("Data Mapping", "Map Time Will Bill data to Xero");
            b.text(
                "default_expense_account_code",
                "Default Expense Account Code",
                "Xero account code to use for expenses when no mapping is configured",
                "Find account codes in Xero Chart of Accounts",
            );
            b.json(
                "contact_mappings",
                "Contact Mappings",
                "JSON mapping of Time Will Bill client IDs to Xero Contact IDs",
                "Map your Time Will Bill clients to Xero contacts.",
                "{\"1\": \"contact-uuid-123\"}",
            );
            b.json(
                "item_mappings",
                "Item Mappings",
                "JSON mapping of Time Will Bill invoice items to Xero item codes",
                "Map your Time Will Bill services/products to Xero items",
                "{\"service_1\": \"item_code_123\"}",
            );
            b.json(
                "account_mappings",
                "Account Mappings",
                "JSON mapping of Time Will Bill expense categories to Xero account codes",
                "Map your Time Will Bill expense categories to Xero accounts",
                "{\"expense_category_1\": \"account_code_200\"}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_xero", "sync_items": ["invoices", "expenses"]})
        }
        "sage" => {
            b.section("Sync Settings", "Configure what and how to sync");
            b.boolean(
                "sync_invoices",
                "Push Invoices",
                "Push invoices to Sage as sales invoices",
                true,
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync on a schedule",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_sage", "sync_items": ["invoices"]})
        }
        "datev" => {
            b.section("Firm data", "DATEV consultant and client numbers");
            b.required_text(
                "consultant_number",
                "Consultant number (Berater-Nr)",
                "DATEV consultant number",
                "",
            );
            b.required_text(
                "client_number",
                "Client number (Mandanten-Nr)",
                "DATEV client number",
                "",
            );
            b.section("Accounts", "Chart of accounts");
            b.text(
                "account_revenue",
                "Revenue account",
                "Revenue account number",
                "Default: 8400",
            );
            b.text(
                "account_receivable",
                "Receivables account",
                "Receivables account number",
                "Default: 10000",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_datev", "sync_items": ["invoices"]})
        }
        "dexxter" => {
            b.section(
                "Export options",
                "Configure what Sync Now packs into the Dexxter ZIP",
            );
            b.boolean(
                "include_ubl",
                "Include UBL XML",
                "Add Peppol BIS UBL XML alongside each PDF when possible",
                true,
            );
            b.boolean(
                "include_previously_exported",
                "Include previously exported",
                "Re-export invoices already marked as exported to Dexxter",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_dexxter", "sync_items": ["invoices"]})
        }
        "gusto" => {
            b.section("Company", "The Gusto company to push hours to");
            b.required_text("company_uuid", "Company UUID", "Gusto company UUID", "");
            b.text(
                "api_version",
                "API version",
                "X-Gusto-API-Version header",
                "Leave empty to use the current version.",
            );
            b.json(
                "employee_mapping",
                "Employee mapping",
                "JSON map from Time Will Bill user id to Gusto employee_uuid and job_uuid",
                "{\"1\":{\"employee_uuid\":\"employee-uuid\",\"job_uuid\":\"job-uuid\"}}",
                "{\"1\":{\"employee_uuid\":\"uuid\",\"job_uuid\":\"uuid\"}}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_gusto", "sync_items": ["time_entries"]})
        }
        "adp" => {
            b.section("Payroll group", "ADP payroll group code");
            b.text(
                "payroll_group_code",
                "Payroll group code",
                "ADP payroll group code",
                "Default: DEFAULT",
            );
            b.text(
                "payroll_processing_job_id",
                "Payroll processing job ID",
                "ADP payrollProcessingJobID of the open pay data batch",
                "e.g. SID220",
            );
            b.json(
                "employee_mapping",
                "Employee mapping",
                "JSON map from Time Will Bill user id to ADP associate_oid and payroll_file_number",
                "{\"1\":{\"associate_oid\":\"OID\",\"payroll_file_number\":\"003001\"}}",
                "{\"1\":{\"associate_oid\":\"OID\",\"payroll_file_number\":\"003001\"}}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_adp", "sync_items": ["time_entries"]})
        }
        "slack" => {
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Slack and Time Will Bill",
                sync_direction_options("slack"),
                "slack_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("channels", "Channels"),
                    ("users", "Users"),
                    ("messages", "Messages (as tasks)"),
                ]),
                vec!["channels", "users"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from Slack",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.section("Notification Settings", "Configure Slack notifications");
            b.text(
                "notification_channel",
                "Notification Channel",
                "Default channel for notifications",
                "Channel ID or name where Time Will Bill notifications will be sent",
            );
            b.boolean(
                "notify_on_time_entry",
                "Notify on Time Entry",
                "Send Slack notifications when time entries are created",
                false,
            );
            b.boolean(
                "notify_on_task_complete",
                "Notify on Task Complete",
                "Send Slack notifications when tasks are completed",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "slack_to_timetracker", "sync_items": ["channels", "users"]})
        }
        "slack_connector" => {
            b.section(
                "Slack app",
                "Bot token and signing secret of your Slack app",
            );
            b.password("bot_token", "Bot token", "Slack bot token (xoxb-...)", "Create a Slack app, add the bot to the channel and paste its Bot User OAuth Token.", false);
            b.password(
                "signing_secret",
                "Signing secret",
                "Slack app signing secret",
                "Used to verify incoming slash commands and events.",
                false,
            );
            b.text(
                "channel_id",
                "Channel ID",
                "Channel where notifications are posted",
                "Channel ID, e.g. C01234567",
            );
            b.boolean(
                "notify_on_start",
                "Notify on timer start",
                "Post a message when a timer starts",
                false,
            );
            b.boolean(
                "notify_on_stop",
                "Notify on timer stop",
                "Post a message when a timer stops",
                false,
            );
            b.boolean(
                "daily_summary",
                "Daily summary",
                "Post a daily summary at the chosen time",
                false,
            );
            b.text(
                "daily_summary_time",
                "Daily summary time",
                "Time of day for the daily summary (HH:MM)",
                "Default: 18:00",
            );
            b.text(
                "linked_slack_user_id",
                "Linked Slack user ID",
                "Only this Slack user may run /tt commands",
                "Leave empty to accept any Slack user.",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "slack_to_timetracker", "sync_items": []})
        }
        "jira" => {
            b.section("Connection Settings", "Configure your Jira connection");
            b.url(
                "jira_url",
                "Jira URL",
                "Your Jira instance URL",
                "Enter your Jira Cloud or Server URL",
                true,
            );
            b.text("jql", "JQL Query", "Filter which issues to sync from Jira", "Jira Query Language query to filter issues to sync. Leave empty to sync all assigned issues.");
            b.password("webhook_secret", "Webhook Secret", "Optional secret for verifying webhook requests (Jira Cloud: set in webhook config)", "When set, incoming webhooks must include a valid signature (HMAC-SHA256 of body). Leave empty to accept all webhooks.", false);
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Jira and Time Will Bill",
                sync_direction_options("jira"),
                "jira_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("issues", "Issues (Tasks)"),
                    ("projects", "Projects"),
                    ("time_entries", "Time Entries"),
                ]),
                vec!["issues"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from Jira",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(true),
                "manual",
            );
            b.boolean(
                "create_projects",
                "Create Projects",
                "Automatically create projects in Time Will Bill from Jira projects",
                true,
            );
            b.section(
                "Data Mapping",
                "Customize how data translates between Jira and Time Will Bill",
            );
            b.json(
                "status_mapping",
                "Status Mapping",
                "Map Jira statuses to Time Will Bill statuses (JSON format)",
                "Customize how Jira issue statuses map to Time Will Bill task statuses",
                "{\"To Do\": \"todo\", \"In Progress\": \"in_progress\", \"Done\": \"completed\"}",
            );
            b.json(
                "field_mapping",
                "Field Mapping",
                "Map Jira fields to Time Will Bill fields (JSON format)",
                "Customize how Jira issue fields map to Time Will Bill task fields",
                "{\"summary\": \"name\", \"description\": \"description\"}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "jira_to_timetracker", "sync_items": ["issues"]})
        }
        "asana" => {
            b.section("Workspace Settings", "Configure your Asana workspace");
            b.required_text(
                "workspace_gid",
                "Workspace GID",
                "Asana workspace GID to sync with",
                "Find your workspace GID in Asana workspace settings or API",
            );
            b.text(
                "project_gids",
                "Project GIDs",
                "Optional: Limit sync to specific projects",
                "Comma-separated list of specific project GIDs to sync",
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Asana and Time Will Bill",
                sync_direction_options("asana"),
                "asana_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("projects", "Projects"),
                    ("tasks", "Tasks"),
                    ("subtasks", "Subtasks"),
                ]),
                vec!["projects", "tasks"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when changes are detected",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.boolean(
                "sync_completed",
                "Sync Completed Tasks",
                "Include completed tasks in sync",
                false,
            );
            b.section(
                "Data Mapping",
                "Customize how data translates between Asana and Time Will Bill",
            );
            b.json(
                "status_mapping",
                "Status Mapping",
                "Map Asana task completion status to Time Will Bill statuses (JSON format)",
                "Customize how Asana task statuses map to Time Will Bill task statuses",
                "{\"completed\": \"completed\", \"incomplete\": \"todo\"}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "asana_to_timetracker", "sync_items": ["projects", "tasks"]})
        }
        "trello" => {
            b.section("Board Settings", "Configure which Trello boards to sync");
            b.text("board_ids", "Board IDs", "Comma-separated list of Trello board IDs to sync (leave empty to sync all)", "Find board IDs in Trello board URLs or API. Leave empty to sync all accessible boards.");
            b.boolean(
                "sync_archived",
                "Sync Archived Items",
                "Include archived boards and cards in sync",
                false,
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Trello and Time Will Bill",
                vec![
                    opt(
                        "trello_to_timetracker",
                        "Trello → Time Will Bill (Import only)",
                    ),
                    opt(
                        "timetracker_to_trello",
                        "Time Will Bill → Trello (Export only)",
                    ),
                    opt("bidirectional", "Bidirectional (Two-way sync)"),
                ],
                "trello_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("boards", "Boards (Projects)"),
                    ("cards", "Cards (Tasks)"),
                    ("lists", "Lists"),
                ]),
                vec!["boards", "cards"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from Trello",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.section(
                "Data Mapping",
                "Customize how data translates between Trello and Time Will Bill",
            );
            b.json(
                "list_status_mapping",
                "List to Status Mapping",
                "Map Trello list names to Time Will Bill task statuses (JSON format)",
                "Customize how Trello list names map to Time Will Bill task statuses",
                "{\"To Do\": \"todo\", \"In Progress\": \"in_progress\", \"Done\": \"completed\"}",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "trello_to_timetracker", "sync_items": ["boards", "cards"]})
        }
        "github" => {
            b.section(
                "Repository Settings",
                "Configure which GitHub repositories to sync",
            );
            b.text("repositories", "Repositories", "Comma-separated list of repositories (owner/repo). Leave empty to sync all accessible repositories.", "");
            b.boolean(
                "create_projects",
                "Create Projects",
                "Automatically create projects in Time Will Bill from GitHub repositories",
                true,
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between GitHub and Time Will Bill",
                sync_direction_options("github"),
                "github_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("issues", "Issues"),
                    ("pull_requests", "Pull Requests"),
                    ("projects", "Projects (Repositories)"),
                ]),
                vec!["issues"],
            );
            b.array(
                "issue_states",
                "Issue States to Sync",
                "Which issue states to include in sync",
                sync_items_options(&[("open", "Open Issues"), ("closed", "Closed Issues")]),
                vec!["open"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from GitHub",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(true),
                "manual",
            );
            b.section("Webhook Settings", "Configure webhook security");
            b.password(
                "webhook_secret",
                "Webhook Secret",
                "Secret token for verifying webhook signatures",
                "Configure this in your GitHub repository webhook settings.",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "github_to_timetracker", "sync_items": ["issues"]})
        }
        "github_connector" => {
            b.section("GitHub access", "Personal access token and repository");
            b.password(
                "github_token",
                "GitHub token",
                "Personal access token",
                "A fine-grained or classic token with access to the repository.",
                false,
            );
            b.password(
                "webhook_secret",
                "Webhook secret",
                "Secret for verifying webhook deliveries",
                "Add the same secret in the repository webhook settings.",
                false,
            );
            b.text(
                "repo_owner",
                "Repository owner",
                "GitHub user or organisation",
                "",
            );
            b.text("repo_name", "Repository name", "Name of the repository", "");
            b.number(
                "default_project_id",
                "Default project",
                "Project for tasks made from issues",
                None,
                false,
            );
            b.text(
                "label_filter",
                "Label filter",
                "Only import issues with this label",
                "Optional label name, case-insensitive.",
            );
            b.boolean(
                "auto_start_timer",
                "Start timer on assignment",
                "Start a timer when an issue is assigned to a linked GitHub user",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "github_to_timetracker", "sync_items": ["issues"]})
        }
        "gitlab" => {
            b.section(
                "Repository Settings",
                "Configure which GitLab projects to sync",
            );
            b.text("repository_ids", "Repository IDs", "Comma-separated list of GitLab project IDs to sync (leave empty to sync all accessible projects)", "Find project IDs in GitLab project settings or API.");
            b.boolean(
                "create_projects",
                "Create Projects",
                "Automatically create projects in Time Will Bill from GitLab projects",
                true,
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between GitLab and Time Will Bill",
                sync_direction_options("gitlab"),
                "gitlab_to_timetracker",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("issues", "Issues"),
                    ("merge_requests", "Merge Requests"),
                    ("projects", "Projects"),
                ]),
                vec!["issues"],
            );
            b.array(
                "issue_states",
                "Issue States to Sync",
                "Which issue states to include in sync",
                sync_items_options(&[
                    ("opened", "Open Issues"),
                    ("closed", "Closed Issues"),
                    ("all", "All Issues"),
                ]),
                vec!["opened"],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from GitLab",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(true),
                "manual",
            );
            b.section("Webhook Settings", "Configure webhook security");
            b.password(
                "webhook_secret",
                "Webhook Secret",
                "Security token for webhook verification",
                "Configure this in your GitLab project webhook settings.",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "gitlab_to_timetracker", "sync_items": ["issues"]})
        }
        "gmail" | "outlook_email" => {
            b.section("Mail sync", "Read recent threads into the CRM");
            b.boolean("auto_sync", "Auto Sync", "Poll mail on a schedule", false);
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "provider_to_timetracker", "sync_items": ["threads"]})
        }
        "linear" => {
            b.section("Sync Configuration", "Import Linear issues as tasks");
            b.text(
                "linear_team_keys",
                "Team keys (optional)",
                "Comma-separated Linear team keys to import (empty = all teams)",
                "",
            );
            b.boolean(
                "auto_sync",
                "Automatic sync",
                "Automatically sync on a schedule",
                true,
            );
            json!({"enabled": true, "auto_sync": true, "sync_interval": "manual", "sync_direction": "linear_to_timetracker", "sync_items": ["issues"]})
        }
        "microsoft_teams" => {
            b.section(
                "Channel Settings",
                "Configure Teams channel for notifications",
            );
            b.text(
                "default_channel_id",
                "Default Channel ID",
                "Default Teams channel ID for notifications",
                "Find channel ID in Teams channel settings or API",
            );
            b.section("Sync Settings", "Configure what and how to sync");
            b.select(
                "sync_direction",
                "Sync Direction",
                "Choose how data flows between Microsoft Teams and Time Will Bill",
                sync_direction_options("microsoft_teams"),
                "timetracker_to_microsoft_teams",
            );
            b.array(
                "sync_items",
                "Items to Sync",
                "Select which items to synchronize",
                sync_items_options(&[
                    ("channels", "Channels"),
                    ("teams", "Teams"),
                    ("messages", "Messages (as tasks)"),
                ]),
                vec![],
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync when webhooks are received from Teams",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to automatically sync data",
                interval_options(false),
                "manual",
            );
            b.section(
                "Notification Settings",
                "Configure when to send Teams notifications",
            );
            b.boolean(
                "notify_on_time_entry_start",
                "Notify on Time Entry Start",
                "Send Teams notification when a time entry starts",
                false,
            );
            b.boolean(
                "notify_on_time_entry_complete",
                "Notify on Time Entry Complete",
                "Send Teams notification when a time entry is completed",
                false,
            );
            b.boolean(
                "notify_on_task_complete",
                "Notify on Task Complete",
                "Send Teams notification when a task is completed",
                false,
            );
            b.boolean(
                "notify_on_invoice_sent",
                "Notify on Invoice Sent",
                "Send Teams notification when an invoice is sent",
                true,
            );
            b.boolean(
                "notify_on_project_create",
                "Notify on Project Create",
                "Send Teams notification when a project is created",
                false,
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "timetracker_to_microsoft_teams", "sync_items": []})
        }
        "activitywatch" => {
            b.section("Connection", "Connect to your ActivityWatch aw-server");
            b.url(
                "server_url",
                "ActivityWatch Server URL",
                "Base URL of aw-server (no trailing slash). Must be reachable from this server.",
                "aw-server must be running. Use http://localhost:5600 if on the same machine.",
                true,
            );
            b.section("Import Settings", "What to import and where");
            b.number(
                "default_project_id",
                "Default Project",
                "Project to assign imported events to (optional)",
                None,
                false,
            );
            b.number(
                "lookback_days",
                "Lookback Days",
                "Days in the past to import (1-90)",
                Some(7),
                false,
            );
            b.text("bucket_ids", "Bucket IDs", "Comma-separated or JSON array; leave empty for all window and web buckets", "e.g. aw-watcher-window_hostname. Empty = use all aw-watcher-window_* and aw-watcher-web_*.");
            b.number(
                "min_duration_seconds",
                "Minimum Duration (seconds)",
                "Skip events shorter than this",
                Some(30),
                false,
            );
            b.number(
                "merge_gap_seconds",
                "Merge Gap (seconds)",
                "Merge consecutive same-app events within this gap",
                Some(120),
                false,
            );
            b.boolean(
                "review_mode",
                "Review Mode",
                "Queue imports for approval instead of creating time entries immediately",
                false,
            );
            b.boolean(
                "default_billable",
                "Default Billable",
                "Billable flag when no rule matches",
                false,
            );
            b.boolean(
                "auto_sync",
                "Auto Sync",
                "Automatically sync on a schedule",
                false,
            );
            b.select(
                "sync_interval",
                "Sync Schedule",
                "How often to sync",
                interval_options(false),
                "manual",
            );
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "provider_to_timetracker", "sync_items": ["time_entries"]})
        }
        _ => {
            b.section("Settings", "");
            json!({"enabled": true, "auto_sync": false, "sync_interval": "manual", "sync_direction": "provider_to_timetracker", "sync_items": []})
        }
    };
    let steps = match provider {
        "jira" => vec![
            "OAuth Setup",
            "Connection Test",
            "Sync Config",
            "Advanced",
            "Review",
        ],
        "gitlab" => vec![
            "Instance",
            "OAuth",
            "Repositories",
            "Sync Settings",
            "Review",
        ],
        "quickbooks" => vec!["OAuth", "Company", "Sync Config", "Mappings", "Review"],
        "xero" => vec!["OAuth", "Tenant", "Sync Config", "Mappings", "Review"],
        "github" => vec!["OAuth", "Repositories", "Sync Config", "Webhooks", "Review"],
        "asana" => vec!["OAuth", "Workspace", "Projects", "Sync Config", "Review"],
        "trello" => vec!["API Keys", "Connection Test", "Review"],
        "linear" => vec!["API Key", "Sync Config", "Test & Finish"],
        "microsoft_teams" => vec!["Tenant ID", "OAuth", "Review"],
        "datev" => vec!["Firm data", "Accounts"],
        "dexxter" => vec!["Export options", "How to upload"],
        "adp" => vec!["OAuth", "Payroll group"],
        "gusto" => vec!["OAuth", "Company"],
        "sage" => vec!["OAuth", "Sync options"],
        _ => vec!["Settings", "Review"],
    };
    b.build(sync, steps)
}

// ---------------------------------------------------------------------------- HTTP helpers

pub fn form_body(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (k, v) in pairs {
        serializer.append_pair(k, v);
    }
    serializer.finish().into_bytes()
}

pub fn basic_auth(user: &str, secret: &str) -> String {
    use base64::Engine;
    format!(
        "Basic {}",
        base64::engine::general_purpose::STANDARD.encode(format!("{user}:{secret}"))
    )
}

/// Sends a request with the retries of the old `integration_http`: 429, 500, 502, 503 and 504 are
/// tried again up to three times; `Retry-After` is obeyed when it is short.
pub async fn send(app: &App, request: http::Request) -> Result<Reply> {
    let mut attempt = 0u32;
    loop {
        let reply = app.send(request.clone()).await?;
        if matches!(reply.status, 429 | 500 | 502 | 503 | 504) && attempt < 3 {
            let retry_after = reply
                .headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("retry-after"))
                .and_then(|(_, v)| v.trim().parse::<u64>().ok());
            let wait_ms = retry_after
                .map(|s| s.saturating_mul(1000))
                .unwrap_or(200 * (1u64 << attempt))
                .min(2000);
            tokio::time::sleep(std::time::Duration::from_millis(wait_ms)).await;
            attempt += 1;
            continue;
        }
        return Ok(reply);
    }
}

pub async fn post_form(
    app: &App,
    url: &str,
    pairs: &[(&str, &str)],
    headers: &[(&str, &str)],
) -> Result<Reply> {
    let mut req =
        http::Request::post(url).body("application/x-www-form-urlencoded", form_body(pairs));
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    send(app, req).await
}

pub fn json_text(value: &Value, key: &str) -> Option<String> {
    match value.get(key)? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn expires_at(now: Instant, value: Option<&Value>) -> Option<Instant> {
    let seconds = match value {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(3600),
        Some(Value::String(s)) => s.parse::<i64>().unwrap_or(3600),
        _ => 3600,
    };
    Some(now.add_seconds(seconds.max(0)))
}

fn error_message(reply: &Reply, provider: &str) -> String {
    let data: Value = reply.json().unwrap_or(Value::Null);
    if let Some(desc) = json_text(&data, "error_description") {
        return desc;
    }
    if let Some(err) = json_text(&data, "error") {
        return err;
    }
    format!("{} returned HTTP {}", provider, reply.status)
}

fn cfg_str(integration: &Integration, key: &str) -> String {
    integration
        .config
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned()
}

// ---------------------------------------------------------------------------- authorization URLs

pub fn authorization_url(
    r: &Reader,
    provider: &str,
    integration: &Integration,
    redirect_uri: &str,
    state: &str,
) -> Result<String> {
    let (client_id, _) = store::settings_credentials(r, provider)?;
    let missing = |name: &str| Error::invalid(format!("{name} not configured"));
    let q = |pairs: &[(&str, &str)]| -> String {
        let mut s = url::form_urlencoded::Serializer::new(String::new());
        for (k, v) in pairs {
            s.append_pair(k, v);
        }
        s.finish()
    };
    match provider {
        "quickbooks" => {
            if client_id.is_empty() {
                return Err(missing("QUICKBOOKS_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                (
                    "scope",
                    "com.intuit.quickbooks.accounting com.intuit.quickbooks.payment",
                ),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                ("access_type", "offline"),
                ("state", state),
            ]);
            Ok(format!(
                "https://appcenter.intuit.com/connect/oauth2?{query}"
            ))
        }
        "xero" => {
            if client_id.is_empty() {
                return Err(missing("XERO_CLIENT_ID"));
            }
            let scope = "accounting.invoices accounting.payments accounting.contacts accounting.settings projects offline_access";
            let query = q(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("scope", scope),
                ("state", state),
            ]);
            Ok(format!(
                "https://login.xero.com/identity/connect/authorize?{query}"
            ))
        }
        "sage" => {
            if client_id.is_empty() {
                return Err(missing("SAGE_CLIENT_ID"));
            }
            let query = q(&[
                ("response_type", "code"),
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("scope", "full_access"),
                ("state", state),
                ("filter", "apiv3.1"),
            ]);
            Ok(format!(
                "https://www.sageone.com/oauth2/auth/central?{query}"
            ))
        }
        "gusto" => {
            if client_id.is_empty() {
                return Err(missing("GUSTO_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                ("state", state),
            ]);
            Ok(format!("https://api.gusto.com/oauth/authorize?{query}"))
        }
        "adp" => {
            if client_id.is_empty() {
                return Err(missing("ADP_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("response_type", "code"),
                ("redirect_uri", redirect_uri),
                ("scope", "openid"),
                ("state", state),
            ]);
            Ok(format!(
                "https://accounts.adp.com/auth/oauth/v2/authorize?{query}"
            ))
        }
        "slack" => {
            if client_id.is_empty() {
                return Err(missing("SLACK_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                (
                    "scope",
                    "chat:write,chat:write.public,users:read,channels:read,groups:read",
                ),
                ("state", state),
            ]);
            Ok(format!("https://slack.com/oauth/v2/authorize?{query}"))
        }
        "jira" => {
            if client_id.is_empty() {
                return Err(missing("JIRA_CLIENT_ID"));
            }
            let base = {
                let raw = cfg_str(integration, "jira_url");
                if raw.is_empty() {
                    "https://your-domain.atlassian.net".to_owned()
                } else {
                    raw
                }
            };
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                ("scope", "read:jira-work write:jira-work offline_access"),
                ("state", state),
            ]);
            Ok(format!(
                "{}/plugins/servlet/oauth/authorize?{query}",
                base.trim_end_matches('/')
            ))
        }
        "asana" => {
            if client_id.is_empty() {
                return Err(missing("ASANA_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                ("state", state),
            ]);
            Ok(format!("https://app.asana.com/-/oauth_authorize?{query}"))
        }
        "trello" => {
            if client_id.is_empty() {
                return Err(missing("TRELLO_API_KEY"));
            }
            let query = q(&[
                ("key", &client_id),
                ("name", "Time Will Bill Integration"),
                ("response_type", "token"),
                ("scope", "read,write"),
                ("expiration", "never"),
                ("redirect_uri", redirect_uri),
            ]);
            Ok(format!("https://trello.com/1/OAuthAuthorizeToken?{query}"))
        }
        "github" => {
            if client_id.is_empty() {
                return Err(missing("GITHUB_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("scope", "repo issues:read issues:write user:email"),
                ("state", state),
            ]);
            Ok(format!("https://github.com/login/oauth/authorize?{query}"))
        }
        "gitlab" => {
            if client_id.is_empty() {
                return Err(missing("GITLAB_CLIENT_ID"));
            }
            let base = gitlab_base(r, integration);
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                ("scope", "api read_user read_repository write_repository"),
                ("state", state),
            ]);
            Ok(format!("{base}/oauth/authorize?{query}"))
        }
        "gmail" => {
            if client_id.is_empty() {
                return Err(missing("GMAIL_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("redirect_uri", redirect_uri),
                ("response_type", "code"),
                (
                    "scope",
                    "https://www.googleapis.com/auth/gmail.readonly https://www.googleapis.com/auth/userinfo.email",
                ),
                ("access_type", "offline"),
                ("prompt", "consent"),
                ("state", state),
            ]);
            Ok(format!(
                "https://accounts.google.com/o/oauth2/v2/auth?{query}"
            ))
        }
        "outlook_email" => {
            if client_id.is_empty() {
                return Err(missing("OUTLOOK_EMAIL_CLIENT_ID"));
            }
            let query = q(&[
                ("client_id", &client_id),
                ("response_type", "code"),
                ("redirect_uri", redirect_uri),
                ("response_mode", "query"),
                ("scope", "offline_access User.Read Mail.Read"),
                ("state", state),
            ]);
            Ok(format!(
                "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?{query}"
            ))
        }
        "microsoft_teams" => {
            if client_id.is_empty() {
                return Err(missing("MICROSOFT_TEAMS_CLIENT_ID"));
            }
            let tenant = {
                let s: String = r.setting("microsoft_teams_tenant_id").unwrap_or_default();
                let t = s.trim().to_owned();
                if t.is_empty() { "common".to_owned() } else { t }
            };
            let query = q(&[
                ("client_id", &client_id),
                ("response_type", "code"),
                ("redirect_uri", redirect_uri),
                ("response_mode", "query"),
                (
                    "scope",
                    "ChannelMessage.Send Chat.ReadWrite offline_access User.Read",
                ),
                ("state", state),
                ("prompt", "consent"),
            ]);
            Ok(format!(
                "https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize?{query}"
            ))
        }
        _ => Err(Error::invalid(format!(
            "{provider} does not use OAuth sign-in"
        ))),
    }
}

pub fn gitlab_base(r: &Reader, integration: &Integration) -> String {
    let from_cfg = cfg_str(integration, "instance_url");
    if !from_cfg.trim().is_empty() {
        return from_cfg.trim_end_matches('/').to_owned();
    }
    let from_setting: String = r.setting("gitlab_instance_url").unwrap_or_default();
    let t = from_setting.trim().trim_end_matches('/').to_owned();
    if t.is_empty() {
        "https://gitlab.com".to_owned()
    } else {
        t
    }
}

// ---------------------------------------------------------------------------- token exchange

pub async fn exchange_code(
    app: &App,
    provider: &str,
    integration: &Integration,
    code: &str,
    redirect_uri: &str,
) -> Result<Tokens> {
    let r = app
        .read({
            let provider = provider.to_owned();
            move |r| store::settings_credentials(r, &provider)
        })
        .await?;
    let (client_id, client_secret) = (r.0, r.1);
    let now = app.now();
    let json_headers = [("accept", "application/json")];
    match provider {
        "quickbooks" => {
            if client_id.is_empty() || client_secret.is_empty() {
                return Err(Error::invalid(
                    "QuickBooks OAuth credentials not configured",
                ));
            }
            let auth = basic_auth(&client_id, &client_secret);
            let reply = post_form(
                app,
                "https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer",
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &[("authorization", &auth), ("accept", "application/json")],
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "quickbooks_token_failed",
                    error_message(&reply, "QuickBooks"),
                ));
            }
            let data: Value = reply.json()?;
            let access = json_text(&data, "access_token").ok_or_else(|| {
                Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "quickbooks_token_failed",
                    "QuickBooks did not send an access token.",
                )
            })?;
            let realm_id = json_text(&data, "realmId");
            let mut company_info = Value::Null;
            if let Some(realm) = &realm_id
                && let Ok(company) = api_json(
                    app,
                    "GET",
                    &format!(
                        "{}/v3/company/{realm}/companyinfo/{realm}",
                        quickbooks_base(integration)
                    ),
                    &access,
                    None,
                    Some(("realmId", realm.as_str())),
                )
                .await
            {
                company_info = company.get("CompanyInfo").cloned().unwrap_or(Value::Null);
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: "Bearer".to_owned(),
                scope: None,
                extra_data: json!({
                    "company_name": company_info.get("CompanyName").and_then(Value::as_str).unwrap_or(""),
                    "company_id": realm_id,
                }),
                realm_id,
                tenant_id: None,
            })
        }
        "xero" => {
            if client_id.is_empty() || client_secret.is_empty() {
                return Err(Error::invalid("Xero OAuth credentials not configured"));
            }
            let auth = basic_auth(&client_id, &client_secret);
            let reply = post_form(
                app,
                "https://identity.xero.com/connect/token",
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &[("authorization", &auth)],
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "xero_token_failed",
                    error_message(&reply, "Xero"),
                ));
            }
            let data: Value = reply.json()?;
            let access = json_text(&data, "access_token").ok_or_else(|| {
                Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "xero_token_failed",
                    "Xero did not send an access token.",
                )
            })?;
            let mut tenant_id = None;
            let mut tenant_info = json!({});
            let req = http::Request::get("https://api.xero.com/connections")
                .header("authorization", format!("Bearer {access}"));
            if let Ok(reply) = send(app, req).await
                && reply.ok()
                && let Ok(Value::Array(list)) = reply.json::<Value>()
                && let Some(first) = list.first()
            {
                tenant_id = json_text(first, "tenantId");
                tenant_info = json!({
                    "tenantId": tenant_id,
                    "tenantName": json_text(first, "tenantName").unwrap_or_default(),
                });
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: tenant_info,
                realm_id: None,
                tenant_id,
            })
        }
        "sage" => {
            let reply = post_form(
                app,
                "https://oauth.accounting.sage.com/token",
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "sage_token_failed",
                    error_message(&reply, "Sage"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: None,
                extra_data: json!({}),
                realm_id: None,
                tenant_id: None,
            })
        }
        "gusto" => {
            let reply = post_form(
                app,
                "https://api.gusto.com/oauth/token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("redirect_uri", redirect_uri),
                    ("code", code),
                    ("grant_type", "authorization_code"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "gusto_token_failed",
                    error_message(&reply, "Gusto"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(
                    now,
                    Some(&data.get("expires_in").cloned().unwrap_or(json!(7200))),
                ),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: None,
                extra_data: json!({
                    "company_uuid": json_text(&data, "company_uuid").or_else(|| integration.config.get("company_uuid").and_then(Value::as_str).map(str::to_owned))
                }),
                realm_id: None,
                tenant_id: None,
            })
        }
        "adp" => {
            let reply = post_form(
                app,
                "https://accounts.adp.com/auth/oauth/v2/token",
                &[
                    ("grant_type", "authorization_code"),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "adp_token_failed",
                    error_message(&reply, "ADP"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(
                    now,
                    Some(&data.get("expires_in").cloned().unwrap_or(json!(3600))),
                ),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: None,
                extra_data: json!({}),
                realm_id: None,
                tenant_id: None,
            })
        }
        "slack" => {
            let reply = post_form(
                app,
                "https://slack.com/api/oauth.v2.access",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &json_headers,
            )
            .await?;
            let data: Value = reply.json()?;
            if data.get("ok").and_then(Value::as_bool) != Some(true) {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "slack_token_failed",
                    format!(
                        "Slack API error: {}",
                        json_text(&data, "error").unwrap_or_else(|| "Unknown error".to_owned())
                    ),
                ));
            }
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: "Bearer".to_owned(),
                scope: json_text(&data, "scope"),
                extra_data: json!({
                    "team_id": data.get("team").and_then(|t| t.get("id")).cloned().unwrap_or(Value::Null),
                    "team_name": data.get("team").and_then(|t| t.get("name")).cloned().unwrap_or(Value::Null),
                    "authed_user": data.get("authed_user").cloned().unwrap_or(Value::Null),
                }),
                realm_id: None,
                tenant_id: None,
            })
        }
        "jira" => {
            let base = {
                let raw = cfg_str(integration, "jira_url");
                if raw.trim().is_empty() {
                    "https://your-domain.atlassian.net".to_owned()
                } else {
                    raw.trim().trim_end_matches('/').to_owned()
                }
            };
            let reply = post_form(
                app,
                &format!("{base}/plugins/servlet/oauth/token"),
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "jira_token_failed",
                    error_message(&reply, "Jira"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: json!({"cloud_id": json_text(&data, "cloud_id"), "site_url": base}),
                realm_id: None,
                tenant_id: None,
            })
        }
        "asana" => {
            let reply = post_form(
                app,
                "https://app.asana.com/api/1.0/oauth_token",
                &[
                    ("grant_type", "authorization_code"),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "asana_token_failed",
                    error_message(&reply, "Asana"),
                ));
            }
            let data: Value = reply.json()?;
            let access = json_text(&data, "access_token").unwrap_or_default();
            let mut user_info = json!({});
            if let Ok(reply) = app
                .send(
                    http::Request::get("https://app.asana.com/api/1.0/users/me")
                        .header("authorization", format!("Bearer {access}"))
                        .header("accept", "application/json"),
                )
                .await
                && reply.ok()
                && let Ok(Value::Object(map)) = reply.json::<Value>()
                && let Some(d) = map.get("data")
            {
                user_info = json!({
                    "gid": d.get("gid"),
                    "name": d.get("name"),
                    "email": d.get("email"),
                });
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: "Bearer".to_owned(),
                scope: None,
                extra_data: user_info,
                realm_id: None,
                tenant_id: None,
            })
        }
        "trello" => {
            let token = code.to_owned();
            let mut user_info = json!({});
            if let Ok(reply) = app
                .send(
                    http::Request::get(format!(
                        "https://api.trello.com/1/members/me?key={}&token={}",
                        url_encode(&client_id),
                        url_encode(&token)
                    ))
                    .header("accept", "application/json"),
                )
                .await
                && reply.ok()
                && let Ok(data) = reply.json::<Value>()
            {
                user_info = json!({
                    "id": data.get("id"),
                    "username": data.get("username"),
                    "fullName": data.get("fullName"),
                    "email": data.get("email"),
                });
            }
            Ok(Tokens {
                access_token: token,
                refresh_token: None,
                expires_at: None,
                token_type: "Bearer".to_owned(),
                scope: Some("read,write".to_owned()),
                extra_data: user_info,
                realm_id: None,
                tenant_id: None,
            })
        }
        "github" => {
            let reply = post_form(
                app,
                "https://github.com/login/oauth/access_token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "github_token_failed",
                    error_message(&reply, "GitHub"),
                ));
            }
            let data: Value = reply.json()?;
            if let Some(err) = json_text(&data, "error") {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "github_token_failed",
                    format!(
                        "GitHub OAuth error: {}",
                        json_text(&data, "error_description").unwrap_or(err)
                    ),
                ));
            }
            let access = json_text(&data, "access_token").unwrap_or_default();
            let mut extra = json!({});
            if let Ok(reply) = app
                .send(
                    http::Request::get("https://api.github.com/user")
                        .header("authorization", format!("token {access}"))
                        .header("accept", "application/vnd.github.v3+json"),
                )
                .await
                && reply.ok()
                && let Ok(u) = reply.json::<Value>()
            {
                extra = json!({
                    "user_login": u.get("login"),
                    "user_name": u.get("name"),
                    "user_email": u.get("email"),
                });
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: extra,
                realm_id: None,
                tenant_id: None,
            })
        }
        "gitlab" => {
            let base = gitlab_base_in(app, integration).await?;
            let reply = post_form(
                app,
                &format!("{base}/oauth/token"),
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("grant_type", "authorization_code"),
                    ("redirect_uri", redirect_uri),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "gitlab_token_failed",
                    error_message(&reply, "GitLab"),
                ));
            }
            let data: Value = reply.json()?;
            let access = json_text(&data, "access_token").unwrap_or_default();
            let mut user_info = json!({});
            if let Ok(reply) = app
                .send(
                    http::Request::get(format!("{base}/api/v4/user"))
                        .header("authorization", format!("Bearer {access}")),
                )
                .await
                && reply.ok()
                && let Ok(u) = reply.json::<Value>()
            {
                user_info = json!({
                    "id": u.get("id"),
                    "username": u.get("username"),
                    "name": u.get("name"),
                    "email": u.get("email"),
                });
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(now, data.get("expires_in")),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: user_info,
                realm_id: None,
                tenant_id: None,
            })
        }
        "gmail" => {
            let reply = post_form(
                app,
                "https://oauth2.googleapis.com/token",
                &[
                    ("code", code),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("redirect_uri", redirect_uri),
                    ("grant_type", "authorization_code"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "gmail_token_failed",
                    error_message(&reply, "Google"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(
                    now,
                    Some(&data.get("expires_in").cloned().unwrap_or(json!(3600))),
                ),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: json!({}),
                realm_id: None,
                tenant_id: None,
            })
        }
        "outlook_email" => {
            let reply = post_form(
                app,
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("grant_type", "authorization_code"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "outlook_email_token_failed",
                    error_message(&reply, "Microsoft"),
                ));
            }
            let data: Value = reply.json()?;
            Ok(Tokens {
                access_token: json_text(&data, "access_token").unwrap_or_default(),
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(
                    now,
                    Some(&data.get("expires_in").cloned().unwrap_or(json!(3600))),
                ),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: json!({}),
                realm_id: None,
                tenant_id: None,
            })
        }
        "microsoft_teams" => {
            let tenant = teams_tenant(app, integration).await?;
            let scopes = "ChannelMessage.Send Chat.ReadWrite offline_access User.Read";
            let reply = post_form(
                app,
                &format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("code", code),
                    ("redirect_uri", redirect_uri),
                    ("grant_type", "authorization_code"),
                    ("scope", scopes),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "teams_token_failed",
                    error_message(&reply, "Microsoft"),
                ));
            }
            let data: Value = reply.json()?;
            let access = json_text(&data, "access_token").unwrap_or_default();
            let mut user_info = json!({});
            if let Ok(reply) = app
                .send(
                    http::Request::get("https://graph.microsoft.com/v1.0/me")
                        .header("authorization", format!("Bearer {access}")),
                )
                .await
                && reply.ok()
                && let Ok(u) = reply.json::<Value>()
            {
                user_info = json!({
                    "id": u.get("id"),
                    "displayName": u.get("displayName"),
                    "mail": u.get("mail"),
                });
            }
            Ok(Tokens {
                access_token: access,
                refresh_token: json_text(&data, "refresh_token"),
                expires_at: expires_at(
                    now,
                    Some(&data.get("expires_in").cloned().unwrap_or(json!(3600))),
                ),
                token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
                scope: json_text(&data, "scope"),
                extra_data: user_info,
                realm_id: None,
                tenant_id: None,
            })
        }
        _ => Err(Error::invalid(format!(
            "{provider} does not use OAuth sign-in"
        ))),
    }
}

pub fn url_encode(text: &str) -> String {
    let mut s = url::form_urlencoded::Serializer::new(String::new());
    s.append_pair("v", text)
        .finish()
        .trim_start_matches("v=")
        .to_owned()
}

async fn gitlab_base_in(app: &App, integration: &Integration) -> Result<String> {
    let from_cfg = cfg_str(integration, "instance_url");
    if !from_cfg.trim().is_empty() {
        return Ok(from_cfg.trim().trim_end_matches('/').to_owned());
    }
    let from_setting: String = app
        .read(|r| {
            Ok(r.setting::<String>("gitlab_instance_url")
                .unwrap_or_default())
        })
        .await?;
    let t = from_setting.trim().trim_end_matches('/').to_owned();
    Ok(if t.is_empty() {
        "https://gitlab.com".to_owned()
    } else {
        t
    })
}

async fn teams_tenant(app: &App, integration: &Integration) -> Result<String> {
    let from_cfg = cfg_str(integration, "tenant_id");
    let t = from_cfg.trim().to_owned();
    if !t.is_empty() {
        return Ok(t);
    }
    let s: String = app
        .read(|r| {
            Ok(r.setting::<String>("microsoft_teams_tenant_id")
                .unwrap_or_default())
        })
        .await?;
    let s = s.trim().to_owned();
    Ok(if s.is_empty() { "common".to_owned() } else { s })
}

// ---------------------------------------------------------------------------- token refresh

pub async fn refresh_tokens(
    app: &App,
    provider: &str,
    integration: &Integration,
    refresh_token: &str,
) -> Result<Tokens> {
    let (client_id, client_secret) = app
        .read({
            let provider = provider.to_owned();
            move |r| store::settings_credentials(r, &provider)
        })
        .await?;
    let now = app.now();
    let json_headers = [("accept", "application/json")];
    let ok_tokens = |data: Value, default_expires: i64| -> Tokens {
        Tokens {
            access_token: json_text(&data, "access_token").unwrap_or_default(),
            refresh_token: json_text(&data, "refresh_token"),
            expires_at: expires_at(
                now,
                Some(
                    &data
                        .get("expires_in")
                        .cloned()
                        .unwrap_or(json!(default_expires)),
                ),
            ),
            token_type: json_text(&data, "token_type").unwrap_or_else(|| "Bearer".to_owned()),
            scope: json_text(&data, "scope"),
            extra_data: json!({}),
            realm_id: None,
            tenant_id: None,
        }
    };
    match provider {
        "quickbooks" | "xero" => {
            let (url, scope_less) = if provider == "quickbooks" {
                (
                    "https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer",
                    true,
                )
            } else {
                ("https://identity.xero.com/connect/token", true)
            };
            let _ = scope_less;
            let auth = basic_auth(&client_id, &client_secret);
            let reply = post_form(
                app,
                url,
                &[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                ],
                &[("authorization", &auth), ("accept", "application/json")],
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, provider),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "sage" => {
            let reply = post_form(
                app,
                "https://oauth.accounting.sage.com/token",
                &[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "Sage"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "gusto" => {
            let reply = post_form(
                app,
                "https://api.gusto.com/oauth/token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("refresh_token", refresh_token),
                    ("grant_type", "refresh_token"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "Gusto"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 7200);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "adp" => {
            let reply = post_form(
                app,
                "https://accounts.adp.com/auth/oauth/v2/token",
                &[
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "ADP"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "slack" => {
            let reply = post_form(
                app,
                "https://slack.com/api/oauth.v2.access",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh_token),
                ],
                &json_headers,
            )
            .await?;
            let data: Value = reply.json()?;
            if data.get("ok").and_then(Value::as_bool) != Some(true) {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    format!(
                        "Slack API error: {}",
                        json_text(&data, "error").unwrap_or_else(|| "Unknown error".to_owned())
                    ),
                ));
            }
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "jira" | "asana" | "gitlab" => {
            let base = match provider {
                "jira" => {
                    let raw = cfg_str(integration, "jira_url");
                    if raw.trim().is_empty() {
                        "https://your-domain.atlassian.net".to_owned()
                    } else {
                        raw.trim().trim_end_matches('/').to_owned()
                    }
                }
                "asana" => "https://app.asana.com/api/1.0".to_owned(),
                _ => gitlab_base_in(app, integration).await?,
            };
            let url = match provider {
                "jira" => format!("{base}/plugins/servlet/oauth/token"),
                "asana" => format!("{base}/oauth_token"),
                _ => format!("{base}/oauth/token"),
            };
            let reply = post_form(
                app,
                &url,
                &[
                    ("grant_type", "refresh_token"),
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("refresh_token", refresh_token),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, provider),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "trello" | "github" => Ok(Tokens {
            access_token: String::new(),
            refresh_token: Some(refresh_token.to_owned()),
            expires_at: None,
            token_type: "Bearer".to_owned(),
            scope: None,
            extra_data: json!({}),
            realm_id: None,
            tenant_id: None,
        }),
        "gmail" => {
            let reply = post_form(
                app,
                "https://oauth2.googleapis.com/token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("refresh_token", refresh_token),
                    ("grant_type", "refresh_token"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "Google"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "outlook_email" => {
            let reply = post_form(
                app,
                "https://login.microsoftonline.com/common/oauth2/v2.0/token",
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("refresh_token", refresh_token),
                    ("grant_type", "refresh_token"),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "Microsoft"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        "microsoft_teams" => {
            let tenant = teams_tenant(app, integration).await?;
            let scopes = "ChannelMessage.Send Chat.ReadWrite offline_access User.Read";
            let reply = post_form(
                app,
                &format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
                &[
                    ("client_id", &client_id),
                    ("client_secret", &client_secret),
                    ("refresh_token", refresh_token),
                    ("grant_type", "refresh_token"),
                    ("scope", scopes),
                ],
                &json_headers,
            )
            .await?;
            if !reply.ok() {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::BAD_GATEWAY,
                    "token_refresh_failed",
                    error_message(&reply, "Microsoft"),
                ));
            }
            let data: Value = reply.json()?;
            let mut t = ok_tokens(data, 3600);
            if t.refresh_token.is_none() {
                t.refresh_token = Some(refresh_token.to_owned());
            }
            Ok(t)
        }
        _ => Err(Error::invalid(format!("{provider} cannot refresh tokens"))),
    }
}

/// The current access token of an integration, renewing it first when it is about to expire.
pub async fn access_token(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> Result<String> {
    let Some(c) = creds else {
        return Err(Error::conflict(
            "No access token available. Please connect the integration again.",
        ));
    };
    let now = app.now();
    if c.needs_refresh(now)
        && let Some(refresh) = &c.refresh_token
    {
        let provider = integration.provider.clone();
        let refreshed = refresh_tokens(app, &provider, integration, refresh).await?;
        let access = if refreshed.access_token.is_empty() {
            c.access_token.clone().unwrap_or_default()
        } else {
            refreshed.access_token.clone()
        };
        let new_refresh = refreshed
            .refresh_token
            .clone()
            .or_else(|| c.refresh_token.clone());
        let id = integration.id;
        let expires = refreshed.expires_at;
        let token_type = refreshed.token_type.clone();
        let scope = refreshed.scope.clone().or_else(|| c.scope.clone());
        let extra = if refreshed
            .extra_data
            .as_object()
            .map(|m| !m.is_empty())
            .unwrap_or(false)
        {
            refreshed.extra_data.clone()
        } else {
            c.extra_data.clone()
        };
        let saved_access = access.clone();
        app.write(move |tx| {
            store::save_credentials(
                tx,
                id,
                NewCredentials {
                    access_token: Some(saved_access.clone()),
                    refresh_token: new_refresh,
                    expires_at: expires,
                    token_type: Some(token_type),
                    scope,
                    extra_data: Some(extra),
                },
            )
        })
        .await?;
        return Ok(access);
    }
    c.access_token.clone().ok_or_else(|| {
        Error::conflict("No access token available. Please connect the integration again.")
    })
}

pub async fn api_json(
    app: &App,
    method: &str,
    url: &str,
    token: &str,
    body: Option<&Value>,
    realm: Option<(&str, &str)>,
) -> Result<Value> {
    api_json_with_headers(app, method, url, token, body, realm, &[]).await
}

/// [`api_json`] with more headers, such as Xero's `Idempotency-Key`.
pub async fn api_json_with_headers(
    app: &App,
    method: &str,
    url: &str,
    token: &str,
    body: Option<&Value>,
    realm: Option<(&str, &str)>,
    headers: &[(&str, &str)],
) -> Result<Value> {
    let mut req = match method {
        "GET" => http::Request::get(url),
        "POST" => http::Request::post(url),
        "PUT" => http::Request::new(http::Method::PUT, url),
        other => http::Request::new(
            http::Method::from_bytes(other.as_bytes())
                .map_err(|_| Error::internal("bad method"))?,
            url,
        ),
    };
    req = req
        .header("authorization", format!("Bearer {token}"))
        .header("accept", "application/json");
    if let Some((name, value)) = realm {
        req = req.header(name, value);
    }
    for (name, value) in headers {
        req = req.header(*name, *value);
    }
    if let Some(value) = body {
        req = req.json(value)?;
    } else if method != "GET" {
        req = req.body("application/json", b"{}".to_vec());
    }
    let reply = send(app, req).await?;
    if !reply.ok() {
        let data: Value = reply.json().unwrap_or(Value::Null);
        let detail = data
            .pointer("/fault/error/0/detail")
            .and_then(Value::as_str)
            .or_else(|| {
                data.pointer("/fault/error/0/message")
                    .and_then(Value::as_str)
            })
            .or_else(|| data.get("message").and_then(Value::as_str))
            .or_else(|| data.get("error").and_then(Value::as_str))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("HTTP {}", reply.status));
        return Err(Error::new(
            twb_core::axum::http::StatusCode::BAD_GATEWAY,
            "outside_call_failed",
            format!("API error ({}): {detail}", reply.status),
        ));
    }
    reply.json()
}

pub fn quickbooks_base(integration: &Integration) -> &'static str {
    let sandbox = integration
        .config
        .get("use_sandbox")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if sandbox {
        "https://sandbox-quickbooks.api.intuit.com"
    } else {
        "https://quickbooks.api.intuit.com"
    }
}

// ---------------------------------------------------------------------------- connection test

pub async fn test_connection(
    app: &App,
    integration: &Integration,
    creds: Option<&Credentials>,
) -> Result<TestResult> {
    let provider = integration.provider.as_str();
    let reply_text = |reply: &Reply| -> String {
        let data: Value = reply.json().unwrap_or(Value::Null);
        if let Some(msg) = json_text(&data, "message") {
            return msg;
        }
        if let Some(msg) = json_text(&data, "error_description") {
            return msg;
        }
        if let Some(msg) = json_text(&data, "error") {
            return msg;
        }
        format!("HTTP {}", reply.status)
    };
    let token = match provider {
        "datev" | "dexxter" | "activitywatch" | "github_connector" | "slack_connector"
        | "linear" | "trello" => None,
        _ => Some(access_token(app, integration, creds).await?),
    };
    let result = match provider {
        "quickbooks" => {
            let realm = cfg_str(integration, "realm_id");
            if realm.is_empty() {
                return Ok(TestResult::failed("QuickBooks company not configured"));
            }
            let token = token.unwrap_or_default();
            let url = format!(
                "{}/v3/company/{realm}/companyinfo/{realm}",
                quickbooks_base(integration)
            );
            match api_json(app, "GET", &url, &token, None, Some(("realmId", &realm))).await {
                Ok(data) => {
                    let name = data
                        .pointer("/CompanyInfo/CompanyName")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown");
                    TestResult::ok(format!("Connected to QuickBooks company: {name}"))
                }
                Err(e) => TestResult::failed(format!("Connection test failed: {}", e.message)),
            }
        }
        "xero" => {
            let tenant = {
                let from_cfg = cfg_str(integration, "tenant_id");
                if !from_cfg.is_empty() {
                    from_cfg
                } else {
                    creds
                        .and_then(|c| c.extra_data.get("tenantId"))
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned()
                }
            };
            if tenant.is_empty() {
                return Ok(TestResult::failed("Xero tenant not configured"));
            }
            let token = token.unwrap_or_default();
            match api_json(
                app,
                "GET",
                "https://api.xero.com/api.xro/2.0/Organisation",
                &token,
                None,
                Some(("Xero-tenant-id", &tenant)),
            )
            .await
            {
                Ok(data) => {
                    let name = data
                        .pointer("/Organisations/0/Name")
                        .and_then(Value::as_str)
                        .unwrap_or("Unknown");
                    TestResult::ok(format!("Connected to Xero organisation: {name}"))
                }
                Err(e) => TestResult::failed(format!("Connection test failed: {}", e.message)),
            }
        }
        "sage" => {
            let token = token.unwrap_or_default();
            match api_json(
                app,
                "GET",
                "https://api.accounting.sage.com/v3.1/businesses",
                &token,
                None,
                None,
            )
            .await
            {
                Ok(_) => TestResult::ok("Connected to Sage Business Cloud"),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "datev" => {
            let consultant = {
                let a = cfg_str(integration, "consultant_number");
                if a.is_empty() {
                    cfg_str(integration, "berater_nr")
                } else {
                    a
                }
            };
            let client = {
                let a = cfg_str(integration, "client_number");
                if a.is_empty() {
                    cfg_str(integration, "mandant_nr")
                } else {
                    a
                }
            };
            if consultant.is_empty() || client.is_empty() {
                TestResult::failed(
                    "Configure consultant number (Berater-Nr) and client number (Mandanten-Nr)",
                )
            } else {
                TestResult::ok(format!(
                    "DATEV ready (Berater {consultant}, Mandant {client})"
                ))
            }
        }
        "dexxter" => {
            let include_ubl = integration
                .config
                .get("include_ubl")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            TestResult::ok(format!(
                "Dexxter file export ready{}. Use Sync Now to generate a ZIP, then upload PDFs in Dexxter.",
                if include_ubl {
                    " (PDF + UBL)"
                } else {
                    " (PDF only)"
                }
            ))
        }
        "gusto" => {
            let company = cfg_str(integration, "company_uuid");
            if company.is_empty() {
                return Ok(TestResult::failed("Set company_uuid in integration config"));
            }
            let token = token.unwrap_or_default();
            let version = {
                let v = cfg_str(integration, "api_version");
                if v.is_empty() {
                    "2026-12-01".to_owned()
                } else {
                    v
                }
            };
            let req = http::Request::get(format!("https://api.gusto.com/v1/companies/{company}"))
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json")
                .header("x-gusto-api-version", version);
            match send(app, req).await {
                Ok(reply) if reply.ok() => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Gusto company: {}",
                        json_text(&data, "name").unwrap_or(company)
                    ))
                }
                Ok(reply) => TestResult::failed(reply_text(&reply)),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "adp" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://api.adp.com/hr/v2/workers?$top=1")
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json");
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => TestResult::ok("ADP connection OK"),
                Ok(reply) if reply.status == 401 || reply.status == 403 => TestResult::failed(
                    format!(
                        "ADP refused the connection (HTTP {}) - check the token and scopes",
                        reply.status
                    ),
                ),
                Ok(reply) => TestResult::failed(reply_text(&reply)),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "slack" => {
            let token = token.unwrap_or_default();
            let req = http::Request::post("https://slack.com/api/auth.test")
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    if data.get("ok").and_then(Value::as_bool) == Some(true) {
                        TestResult::ok(format!(
                            "Connected to {}",
                            json_text(&data, "team").unwrap_or_else(|| "Unknown Team".to_owned())
                        ))
                    } else {
                        TestResult::failed(format!(
                            "Slack API error: {}",
                            json_text(&data, "error").unwrap_or_else(|| "Unknown error".to_owned())
                        ))
                    }
                }
                Err(e) => TestResult::failed(format!("Connection error: {}", e.message)),
            }
        }
        "slack_connector" => {
            let token = crate::slack::bot_token(integration)?;
            if !integration.is_active || token.is_empty() {
                return Ok(TestResult::failed("Integration not configured"));
            }
            let req = http::Request::post("https://slack.com/api/auth.test")
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    if data.get("ok").and_then(Value::as_bool) == Some(true) {
                        TestResult::ok(format!(
                            "Connected as {}",
                            json_text(&data, "user").unwrap_or_else(|| "Unknown".to_owned())
                        ))
                    } else {
                        TestResult::failed(
                            json_text(&data, "error")
                                .unwrap_or_else(|| "auth.test failed".to_owned()),
                        )
                    }
                }
                Err(e) => TestResult::failed(format!("Connection error: {}", e.message)),
            }
        }
        "github_connector" => {
            let token = crate::github::token(integration)?;
            if !integration.is_active || token.is_empty() {
                return Ok(TestResult::failed("Integration not configured"));
            }
            let req = http::Request::get("https://api.github.com/user")
                .header("authorization", format!("token {token}"))
                .header("accept", "application/vnd.github+json")
                .header("user-agent", "TimeWillBill-GitHubConnector");
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected as {}",
                        json_text(&data, "login").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => TestResult::failed(format!("GitHub returned HTTP {}", reply.status)),
                Err(_) => TestResult::failed("Connection error"),
            }
        }
        "github" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://api.github.com/user")
                .header("authorization", format!("token {token}"))
                .header("accept", "application/vnd.github.v3+json");
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected as {}",
                        json_text(&data, "login").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => TestResult::failed(format!("API returned status {}", reply.status)),
                Err(e) => TestResult::failed(format!("Connection error: {}", e.message)),
            }
        }
        "gitlab" => {
            let token = token.unwrap_or_default();
            let base = gitlab_base_in(app, integration).await?;
            let req = http::Request::get(format!("{base}/api/v4/user"))
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected as {}",
                        json_text(&data, "username").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => TestResult::failed(format!("API returned status {}", reply.status)),
                Err(e) => TestResult::failed(format!("Connection error: {}", e.message)),
            }
        }
        "jira" => {
            let token = token.unwrap_or_default();
            let base = {
                let raw = cfg_str(integration, "jira_url");
                if raw.trim().is_empty() {
                    "https://your-domain.atlassian.net".to_owned()
                } else {
                    raw.trim().trim_end_matches('/').to_owned()
                }
            };
            let req = http::Request::get(format!("{base}/rest/api/3/myself"))
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json");
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected as {}",
                        json_text(&data, "displayName").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => TestResult::failed(format!("API returned status {}", reply.status)),
                Err(e) => TestResult::failed(format!("Connection error: {}", e.message)),
            }
        }
        "asana" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://app.asana.com/api/1.0/users/me")
                .header("authorization", format!("Bearer {token}"))
                .header("accept", "application/json");
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected to Asana as {}",
                        data.pointer("/data/name")
                            .and_then(Value::as_str)
                            .unwrap_or("Unknown")
                    ))
                }
                Ok(reply) => {
                    TestResult::failed(format!("Connection test failed: {}", reply.status))
                }
                Err(e) => TestResult::failed(format!("Connection test failed: {}", e.message)),
            }
        }
        "trello" => {
            let (api_key, _) = app
                .read(|r| store::settings_credentials(r, "trello"))
                .await?;
            let token = creds
                .and_then(|c| c.access_token.clone())
                .or_else(|| {
                    integration
                        .config
                        .get("trello_token")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            if api_key.is_empty() || token.is_empty() {
                return Ok(TestResult::failed("Trello credentials not configured"));
            }
            let req = http::Request::get(format!(
                "https://api.trello.com/1/members/me?key={}&token={}",
                url_encode(&api_key),
                url_encode(&token)
            ));
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected to Trello as {}",
                        json_text(&data, "fullName").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => {
                    TestResult::failed(format!("Connection test failed: {}", reply.status))
                }
                Err(e) => TestResult::failed(format!("Connection test failed: {}", e.message)),
            }
        }
        "gmail" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://gmail.googleapis.com/gmail/v1/users/me/profile")
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Gmail OK ({})",
                        json_text(&data, "emailAddress").unwrap_or_default()
                    ))
                }
                Ok(reply) => TestResult::failed(format!("HTTP {}", reply.status)),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "outlook_email" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://graph.microsoft.com/v1.0/me")
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Outlook OK ({})",
                        json_text(&data, "mail")
                            .or_else(|| json_text(&data, "userPrincipalName"))
                            .unwrap_or_default()
                    ))
                }
                Ok(reply) => TestResult::failed(format!("HTTP {}", reply.status)),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "linear" => {
            let key = creds
                .and_then(|c| c.access_token.clone())
                .unwrap_or_default();
            if key.is_empty() {
                return Ok(TestResult::failed("No Linear API key configured."));
            }
            let body = json!({"query": "query { viewer { id name } }"});
            let req = http::Request::post("https://api.linear.app/graphql")
                .header("authorization", key)
                .json(&body)?;
            match send(app, req).await {
                Ok(reply) if reply.ok() => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    if let Some(errors) = data.get("errors").and_then(Value::as_array)
                        && let Some(first) = errors.first()
                    {
                        return Ok(TestResult::failed(format!("Linear GraphQL error: {first}")));
                    }
                    let name = data
                        .pointer("/data/viewer/name")
                        .and_then(Value::as_str)
                        .or_else(|| data.pointer("/data/viewer/id").and_then(Value::as_str))
                        .unwrap_or("OK");
                    TestResult::ok(format!("Connected to Linear as {name}."))
                }
                Ok(reply) => TestResult::failed(format!("Linear API HTTP {}", reply.status)),
                Err(e) => TestResult::failed(e.message),
            }
        }
        "microsoft_teams" => {
            let token = token.unwrap_or_default();
            let req = http::Request::get("https://graph.microsoft.com/v1.0/me")
                .header("authorization", format!("Bearer {token}"));
            match send(app, req).await {
                Ok(reply) if reply.status == 200 => {
                    let data: Value = reply.json().unwrap_or(Value::Null);
                    TestResult::ok(format!(
                        "Connected to Microsoft Teams as {}",
                        json_text(&data, "displayName").unwrap_or_else(|| "Unknown".to_owned())
                    ))
                }
                Ok(reply) => TestResult::failed(format!("API returned status {}", reply.status)),
                Err(e) => TestResult::failed(format!("Connection test failed: {}", e.message)),
            }
        }
        "activitywatch" => {
            let base = {
                let raw = cfg_str(integration, "server_url");
                raw.trim().trim_end_matches('/').to_owned()
            };
            if base.is_empty() {
                return Ok(TestResult::failed(
                    "ActivityWatch server_url is required in integration config.",
                ));
            }
            let req = http::Request::get(format!("{base}/api/0/buckets/"));
            match send(app, req).await {
                Ok(reply) if reply.ok() => TestResult::ok("Connected to ActivityWatch."),
                Ok(reply) => {
                    TestResult::failed(format!("ActivityWatch API error: HTTP {}", reply.status))
                }
                Err(e) => TestResult::failed(format!(
                    "Cannot reach ActivityWatch at {base}: {}",
                    e.message
                )),
            }
        }
        _ => TestResult::failed(format!("Connection test is not available for {provider}")),
    };
    Ok(result)
}

/// Saves tokens from an OAuth callback, filling the company/tenant id where the provider gives it.
pub fn save_tokens(tx: &Tx, integration: &Integration, tokens: Tokens) -> Result<()> {
    let mut config = integration.config.clone();
    if let Some(realm) = &tokens.realm_id
        && !realm.is_empty()
        && let Some(map) = config.as_object_mut()
    {
        map.insert("realm_id".to_owned(), Value::String(realm.clone()));
    }
    if let Some(tenant) = &tokens.tenant_id
        && !tenant.is_empty()
        && let Some(map) = config.as_object_mut()
    {
        map.insert("tenant_id".to_owned(), Value::String(tenant.clone()));
    }
    if config != integration.config {
        store::save_config(tx, integration.id, &config)?;
    }
    let existing = store::credentials(tx, integration.id)?;
    let extra = if tokens
        .extra_data
        .as_object()
        .map(|m| !m.is_empty())
        .unwrap_or(false)
    {
        tokens.extra_data
    } else {
        existing
            .as_ref()
            .map(|c| c.extra_data.clone())
            .unwrap_or_else(|| json!({}))
    };
    let refresh = tokens
        .refresh_token
        .or_else(|| existing.and_then(|c| c.refresh_token));
    store::save_credentials(
        tx,
        integration.id,
        NewCredentials {
            access_token: Some(tokens.access_token),
            refresh_token: refresh,
            expires_at: tokens.expires_at,
            token_type: Some(tokens.token_type),
            scope: tokens.scope,
            extra_data: Some(extra),
        },
    )
}

/// Looks up the state that was stored when the OAuth flow started.
pub fn oauth_state(_r: &Reader, integration: &Integration) -> Result<Option<(String, Instant)>> {
    let state = integration
        .config
        .get("oauth_state")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let at = integration
        .config
        .get("oauth_state_timestamp")
        .and_then(Value::as_str)
        .and_then(|t| Instant::parse(t).ok());
    match (state, at) {
        (Some(s), Some(a)) if !s.is_empty() => Ok(Some((s, a))),
        _ => Ok(None),
    }
}

/// Clears the pending OAuth state from the config.
pub fn clear_oauth_state(tx: &Tx, integration: &Integration) -> Result<()> {
    let mut config = integration.config.clone();
    if let Some(map) = config.as_object_mut() {
        map.remove("oauth_state");
        map.remove("oauth_state_timestamp");
    }
    store::save_config(tx, integration.id, &config)
}
