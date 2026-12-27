// Zapier Platform CLI app definition for Time Will Bill.
// It cannot be put online without a Zapier account: `zapier-platform push` needs a login and an
// app id in .zapierapprc. The server doors are in crates/areas/links/src/zapier.rs and the paths
// are described in tools/services/zapier/SOURCE.md.
import { defineApp } from "zapier-platform-core";

const base = "{{bundle.authData.base_url}}";

const authHeaders = {
  Authorization: "Bearer {{bundle.authData.api_key}}",
  Accept: "application/json",
};

const authentication = {
  type: "custom",
  fields: [
    {
      key: "base_url",
      label: "Time Will Bill address",
      type: "string",
      required: true,
      helpText: "The address of your Time Will Bill program, for example https://time.example.com",
    },
    {
      key: "api_key",
      label: "API key",
      type: "password",
      required: true,
      helpText:
        "A REST API key with read:invoices, read:clients, write:clients, read:time_entries, write:time_entries, read:tasks and write:tasks.",
    },
  ],
  test: {
    url: `${base}/api/v1/zapier/test`,
    method: "GET",
    headers: authHeaders,
  },
  connectionLabel: "{{bundle.authData.base_url}}",
};

const requestTemplate = {
  headers: authHeaders,
};

type TriggerKey = "new_bill" | "bill_paid" | "new_client" | "new_hours";

function hookTrigger(key: TriggerKey, label: string, description: string, fields: string[], sample: object) {
  return {
    key,
    noun: label,
    display: { label, description },
    operation: {
      type: "hook",
      performSubscribe: {
        url: `${base}/api/v1/zapier/hooks`,
        method: "POST",
        headers: { ...authHeaders, "Content-Type": "application/json" },
        body: { event: key, url: "{{bundle.targetUrl}}" },
      },
      performUnsubscribe: {
        url: `${base}/api/v1/zapier/hooks/{{bundle.subscribeData.id}}`,
        method: "DELETE",
        headers: authHeaders,
      },
      perform: (_z: unknown, bundle: { cleanedRequest: unknown }) => [bundle.cleanedRequest],
      performList: async (z: any, _bundle: unknown) => {
        const reply = await z.request({
          url: `${base}/api/v1/zapier/triggers/${key}/sample`,
          method: "GET",
          headers: authHeaders,
        });
        return Array.isArray(reply.data) ? reply.data : [];
      },
      inputFields: fields.map((key) => ({ key, type: "string" })),
      sample,
      outputFields: Object.keys(sample).map((key) => ({ key, type: "string" })),
    },
  };
}

const sampleBill = {
  id: 1,
  invoice_number: "INV-1001",
  client_id: 1,
  client_name: "Example Client",
  status: "sent",
  issue_date: "2026-03-01",
  due_date: "2026-03-31",
  currency_code: "EUR",
  subtotal: 100,
  tax_amount: 21,
  total_amount: 121,
  amount_paid: 0,
  notes: "",
  payment_date: null,
  payment_reference: null,
  created_at: "2026-03-01T09:00:00Z",
  updated_at: "2026-03-01T09:00:00Z",
};

const sampleClient = {
  id: 1,
  name: "Example Client",
  description: "",
  contact_person: "Example Person",
  email: "client@example.test",
  phone: "",
  address: "",
  street: "",
  postcode: "",
  city: "",
  country: "BE",
  vat_id: "",
  billable: true,
  status: "active",
  default_hourly_rate: null,
  created_at: "2026-03-01T09:00:00Z",
  updated_at: "2026-03-01T09:00:00Z",
};

const sampleHours = {
  id: 1,
  user_id: 1,
  project_id: 1,
  client_id: 1,
  task_id: null,
  work_date: "2026-03-03",
  start_time: "2026-03-03T09:00:00Z",
  end_time: "2026-03-03T11:00:00Z",
  duration_seconds: 7200,
  break_seconds: 0,
  notes: "Example work",
  tags: "",
  source: "manual",
  billable: true,
  billable_rate: null,
  cost_rate: null,
  paid: false,
  invoice_number: null,
  created_at: "2026-03-03T11:00:00Z",
  updated_at: "2026-03-03T11:00:00Z",
  user_name: "Example Person",
  project_name: "Example Project",
  client_name: "Example Client",
  task_name: null,
};

const choices = (path: string) => async (z: any, _bundle: unknown) => {
  const reply = await z.request({
    url: `${base}/api/v1/zapier/choices/${path}`,
    method: "GET",
    headers: authHeaders,
  });
  return reply.data;
};

const createHours = {
  key: "create_hours",
  noun: "Hours",
  display: { label: "Create hours", description: "Add a time entry to Time Will Bill." },
  operation: {
    perform: async (z: any, bundle: { inputData: Record<string, unknown> }) => {
      const reply = await z.request({
        url: `${base}/api/v1/zapier/actions/time-entries`,
        method: "POST",
        headers: { ...authHeaders, "Content-Type": "application/json" },
        body: bundle.inputData,
      });
      return reply.data;
    },
    inputFields: [
      {
        key: "project_id",
        label: "Project",
        required: true,
        type: "string",
        choices: { perform: choices("projects") },
      },
      {
        key: "task_id",
        label: "Task",
        required: false,
        type: "string",
        choices: { perform: choices("tasks") },
      },
      { key: "date", label: "Date", required: true, type: "string", helpText: "YYYY-MM-DD" },
      { key: "hours", label: "Hours", required: true, type: "number" },
      { key: "notes", label: "Notes", required: false, type: "text" },
      { key: "billable", label: "Billable", required: false, type: "boolean" },
    ],
    sample: { id: 1, time_entry: sampleHours },
  },
};

const createClient = {
  key: "create_client",
  noun: "Client",
  display: { label: "Create client", description: "Add a client to Time Will Bill." },
  operation: {
    perform: async (z: any, bundle: { inputData: Record<string, unknown> }) => {
      const reply = await z.request({
        url: `${base}/api/v1/zapier/actions/clients`,
        method: "POST",
        headers: { ...authHeaders, "Content-Type": "application/json" },
        body: bundle.inputData,
      });
      return reply.data;
    },
    inputFields: [
      { key: "name", label: "Name", required: true, type: "string" },
      { key: "email", label: "E-mail", required: false, type: "string" },
      { key: "phone", label: "Phone", required: false, type: "string" },
      { key: "contact_person", label: "Contact person", required: false, type: "string" },
      { key: "description", label: "Description", required: false, type: "text" },
      { key: "city", label: "City", required: false, type: "string" },
      { key: "country", label: "Country code", required: false, type: "string" },
    ],
    sample: sampleClient,
  },
};

const createTask = {
  key: "create_task",
  noun: "Task",
  display: { label: "Create task", description: "Add a task to a Time Will Bill project." },
  operation: {
    perform: async (z: any, bundle: { inputData: Record<string, unknown> }) => {
      const reply = await z.request({
        url: `${base}/api/v1/zapier/actions/tasks`,
        method: "POST",
        headers: { ...authHeaders, "Content-Type": "application/json" },
        body: bundle.inputData,
      });
      return reply.data;
    },
    inputFields: [
      {
        key: "project_id",
        label: "Project",
        required: true,
        type: "string",
        choices: { perform: choices("projects") },
      },
      { key: "name", label: "Name", required: true, type: "string" },
      { key: "description", label: "Description", required: false, type: "text" },
      {
        key: "priority",
        label: "Priority",
        required: false,
        type: "string",
        choices: { low: "Low", medium: "Medium", high: "High", urgent: "Urgent" },
      },
      { key: "status", label: "Status", required: false, type: "string" },
      { key: "due_date", label: "Due date", required: false, type: "string", helpText: "YYYY-MM-DD" },
    ],
    sample: {
      id: 1,
      project_id: 1,
      name: "Example Task",
      description: "",
      status: "todo",
      priority: "medium",
      due_date: null,
    },
  },
};

export default defineApp({
  version: "1.0.0",
  platformVersion: "19.0.0",
  authentication,
  requestTemplate,
  triggers: {
    new_bill: hookTrigger("new_bill", "New bill", "Starts when a bill is made.", [], sampleBill),
    bill_paid: hookTrigger("bill_paid", "Bill paid", "Starts when a bill is marked paid.", [], sampleBill),
    new_client: hookTrigger("new_client", "New client", "Starts when a client is made.", [], sampleClient),
    new_hours: hookTrigger("new_hours", "New hours", "Starts when finished hours are saved.", [], sampleHours),
  },
  creates: {
    create_hours: createHours,
    create_client: createClient,
    create_task: createTask,
  },
});
