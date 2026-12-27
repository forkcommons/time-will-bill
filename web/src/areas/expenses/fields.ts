// The form fields of an expense and a category.
import { t, type Field } from "../../kit";
import type { Choices, Expense, ExpenseCategory } from "./types/index.ts";

function receiptUrl(expense?: Expense) {
  if (!expense?.receipt_path) return undefined;
  return /\.(png|jpe?g|gif)$/i.test(expense.receipt_path) ? `/api/v1/expenses/${expense.id}/receipt` : undefined;
}

export function expenseFields(choices: Choices, expense?: Expense, directory: ExpenseCategory[] = []): Field[] {
  const current = expense?.category;
  const categories = current && !choices.categories.includes(current) ? [current, ...choices.categories] : choices.categories;
  const normalize = (value: unknown) => String(value ?? "").trim().toLowerCase();
  const unitInfo = (category: unknown) => {
    const key = normalize(category);
    const found = directory.find((c) => normalize(c.name) === key || (c.code !== null && normalize(c.code) === key));
    if (!found || found.unit_price === null) return null;
    // An old expense entered as an amount stays editable with an amount, even when its category
    // has a unit price now.
    if (expense && normalize(expense.category) === key) {
      return expense.quantity !== null || expense.unit_price !== null ? found : null;
    }
    return found;
  };
  return [
    {
      name: "title",
      label: t("Title"),
      type: "text",
      required: true,
      maxLength: 200,
      placeholder: t("For example: Flight to Berlin"),
    },
    {
      name: "description",
      label: t("Description"),
      type: "textarea",
      placeholder: t("More about this expense"),
    },
    {
      name: "category",
      label: t("Category"),
      type: "choice",
      required: true,
      placeholder: t("Choose a category"),
      options: categories.map((value) => ({ value, label: value })),
    },
    { name: "expense_date", label: t("Expense Date"), type: "date", required: true },
    {
      name: "amount",
      label: t("Amount"),
      type: "money",
      required: true,
      showIf: (v) => !unitInfo(v.category),
    },
    {
      name: "quantity",
      label: t("Quantity"),
      type: "number",
      showIf: (v) => Boolean(unitInfo(v.category)),
      help: t("How many units. The amount is worked out from the quantity and the price of the category."),
    },
    { name: "tax_amount", label: t("Tax Amount"), type: "money" },
    {
      name: "currency_code",
      label: t("Currency"),
      type: "text",
      maxLength: 3,
      help: t("Three-letter code, for example EUR"),
    },
    {
      name: "project_id",
      label: t("Project"),
      type: "choice",
      placeholder: t("No project"),
      options: choices.projects.map((p) => ({ value: String(p.id), label: p.name })),
    },
    {
      name: "client_id",
      label: t("Client"),
      type: "choice",
      placeholder: t("No client"),
      options: choices.clients.map((c) => ({ value: String(c.id), label: c.name })),
    },
    {
      name: "payment_method",
      label: t("Payment Method"),
      type: "choice",
      placeholder: t("No method"),
      options: choices.payment_methods.map((value) => ({ value, label: value })),
    },
    { name: "payment_date", label: t("Payment Date"), type: "date" },
    { name: "vendor", label: t("Vendor"), type: "text", maxLength: 200, placeholder: t("For example: Airline") },
    {
      name: "receipt_file",
      label: t("Receipt File"),
      type: "file",
      accept: ".png,.jpg,.jpeg,.gif,.pdf",
      help: t("Allowed: PNG, JPG, GIF, PDF. Up to 10 MB."),
      current: receiptUrl(expense),
    },
    { name: "receipt_number", label: t("Receipt/Invoice Number"), type: "text", maxLength: 100 },
    { name: "tags", label: t("Tags"), type: "tags" },
    { name: "notes", label: t("Notes"), type: "textarea" },
    {
      name: "billable",
      label: t("Billable to Client"),
      type: "switch",
      help: t("This expense can be billed to the client"),
    },
    {
      name: "reimbursable",
      label: t("Reimbursable"),
      type: "switch",
      help: t("Request reimbursement for this expense"),
    },
  ];
}

export function categoryFields(seePrices = true): Field[] {
  return [
    {
      name: "name",
      label: t("Category Name"),
      type: "text",
      required: true,
      maxLength: 100,
      placeholder: t("For example: Travel, Meals, Office Supplies"),
    },
    { name: "code", label: t("Code"), type: "text", maxLength: 20, placeholder: t("For example: TRAVEL") },
    { name: "description", label: t("Description"), type: "textarea" },
    {
      name: "unit",
      label: t("Unit"),
      type: "text",
      maxLength: 40,
      placeholder: t("For example: mile or night"),
      help: t("With a price for one unit the person types a quantity and the program works out the amount."),
    },
    ...(seePrices ? [{ name: "unit_price", label: t("Price for one unit"), type: "money" } as Field] : []),
    { name: "color", label: t("Color"), type: "color" },
    {
      name: "icon",
      label: t("Icon"),
      type: "text",
      maxLength: 50,
      help: t("The icon name kept with the category, for example fa-plane"),
    },
    { name: "monthly_budget", label: t("Monthly Budget"), type: "money" },
    { name: "quarterly_budget", label: t("Quarterly Budget"), type: "money" },
    { name: "yearly_budget", label: t("Yearly Budget"), type: "money" },
    {
      name: "budget_threshold_percent",
      label: t("Alert Threshold (%)"),
      type: "number",
      help: t("Alert when budget use reaches this percentage"),
    },
    {
      name: "default_tax_rate",
      label: t("Default Tax Rate (%)"),
      type: "number",
      help: t("For example 19 or 19.5"),
    },
    {
      name: "requires_receipt",
      label: t("Requires Receipt"),
      type: "switch",
      help: t("Expenses in this category must have an attached receipt"),
    },
    {
      name: "requires_approval",
      label: t("Requires Approval"),
      type: "switch",
      help: t("Expenses in this category need approval"),
    },
    {
      name: "is_active",
      label: t("Active"),
      type: "switch",
      help: t("Only active categories are offered for new expenses"),
    },
  ];
}

/** The values of a new category. */
export const newCategoryValues = () => ({
  name: "",
  code: "",
  description: "",
  color: "#3B82F6",
  icon: "",
  monthly_budget: "",
  quarterly_budget: "",
  yearly_budget: "",
  budget_threshold_percent: "80",
  default_tax_rate: "",
  requires_receipt: true,
  requires_approval: true,
  is_active: true,
  unit: "",
  unit_price: "",
});

/** The form values of a category that was loaded. */
export const categoryValues = (category: ExpenseCategory) => ({
  ...category,
  monthly_budget: category.monthly_budget ?? "",
  quarterly_budget: category.quarterly_budget ?? "",
  yearly_budget: category.yearly_budget ?? "",
  default_tax_rate: category.default_tax_rate ?? "",
  budget_threshold_percent: String(category.budget_threshold_percent),
  unit: category.unit ?? "",
  unit_price: category.unit_price ?? "",
});
