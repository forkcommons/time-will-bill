// Pieces that the screens of this area share.
import { useQuery } from "@tanstack/react-query";
import { api, Badge, t, type Tone } from "../../kit";
import type { Choices, Expense, ExpenseCategory, ExpenseStatus } from "./types/index.ts";

export const expensesApi = "/api/v1/expenses";
export const categoriesApi = "/api/v1/expense-categories";

export const statuses = (): { value: ExpenseStatus; label: string }[] => [
  { value: "pending", label: t("Pending") },
  { value: "approved", label: t("Approved") },
  { value: "rejected", label: t("Rejected") },
  { value: "reimbursed", label: t("Reimbursed") },
];

export const statusTone: Record<ExpenseStatus, Tone> = {
  pending: "warn",
  approved: "good",
  rejected: "bad",
  reimbursed: "info",
};

export const statusLabel = (status: ExpenseStatus) => statuses().find((s) => s.value === status)?.label ?? status;

export function StatusBadge({ status }: { status: ExpenseStatus }) {
  return <Badge tone={statusTone[status]}>{statusLabel(status)}</Badge>;
}

/** The approval permission: an administrator or a person who may approve expenses. */
export const approverPermission = ["view_all_time_entries", "approve_expenses"];

/** The languages of a receipt scan. */
export const scanLanguages = (): { value: string; label: string }[] => [
  { value: "eng", label: t("English") },
  { value: "deu", label: t("German") },
  { value: "fra", label: t("French") },
  { value: "nld", label: t("Dutch") },
  { value: "spa", label: t("Spanish") },
  { value: "ita", label: t("Italian") },
];

/** The choices a new or changed expense needs. */
export function useChoices() {
  return useQuery({
    queryKey: ["expenses", "choices"],
    queryFn: () => api.get<Choices>(`${expensesApi}/choices`),
  });
}

/** The category directory, to know which categories have a unit price. */
export function useCategoryDirectory() {
  return useQuery({
    queryKey: ["expense_categories", "directory"],
    queryFn: () => api.get<{ expense_categories: ExpenseCategory[] }>(categoriesApi),
  });
}

/** One expense. */
export function useExpense(id: string | undefined) {
  return useQuery({
    queryKey: ["expenses", "one", id],
    queryFn: () => api.get<{ expense: Expense }>(`${expensesApi}/${encodeURIComponent(id ?? "")}`),
    enabled: id !== undefined,
  });
}

/** One category of the directory. */
export function useCategory(id: string | undefined) {
  return useQuery({
    queryKey: ["expense_categories", "one", id],
    queryFn: () => api.get<ExpenseCategory>(`${categoriesApi}/${encodeURIComponent(id ?? "")}`),
    enabled: id !== undefined,
  });
}

/** The use of a budget in a progress bar (0 to 100). */
export function budgetPercent(value: number | string | null | undefined) {
  return Math.max(0, Math.min(100, Number(value ?? 0)));
}
