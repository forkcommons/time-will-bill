"""Unified metrics layer for analytics and forecasting."""

from __future__ import annotations

from datetime import date, datetime, timedelta
from decimal import Decimal
from typing import Any, Dict, List, Optional, Tuple

from sqlalchemy import func

from app import db
from app.models import Expense, Invoice, Payment, Project, ProjectCost, Settings, TimeEntry


def _currency_code(code: Optional[str]) -> str:
    """Normalize a stored currency code, treating a missing value as EUR."""
    return ((code or "EUR").strip().upper()) or "EUR"


class MetricsService:
    """Cross-entity metrics with shared dimensions (date, user, project, client)."""

    def profitability_by_project(
        self,
        start_date: date,
        end_date: date,
        user_id: Optional[int] = None,
        is_admin: bool = True,
    ) -> List[Dict[str, Any]]:
        """Value of work minus the real cost of people and direct costs per project."""
        from app.services.entry_cost_service import labor_cost
        from app.services.entry_money_service import billable_money
        from app.services.project_fee_service import fees_total_by_project

        start_dt = start_date if isinstance(start_date, datetime) else datetime.combine(start_date, datetime.min.time())
        end_dt = end_date if isinstance(end_date, datetime) else datetime.combine(end_date, datetime.max.time())
        start_day = start_dt.date()
        end_day = end_dt.date()

        settings = Settings.get_settings()
        default_currency = ((settings.currency if settings else None) or "EUR").strip().upper() or "EUR"

        entry_q = TimeEntry.query.filter(
            TimeEntry.end_time.isnot(None),
            TimeEntry.start_time >= start_dt,
            TimeEntry.start_time <= end_dt,
        )
        if not is_admin and user_id:
            entry_q = entry_q.filter(TimeEntry.user_id == user_id)

        work_value_by_project: Dict[Optional[int], Decimal] = billable_money(entry_q, group_by="project_id")
        for project_id, amount in fees_total_by_project(start_day, end_day).items():
            work_value_by_project[project_id] = work_value_by_project.get(project_id, Decimal("0")) + amount
        cost_by_project = labor_cost(entry_q, group_by="project_id")

        expense_rows = (
            db.session.query(
                Expense.project_id,
                Expense.currency_code,
                func.sum(Expense.amount + func.coalesce(Expense.tax_amount, 0)).label("total"),
            )
            .filter(
                Expense.expense_date >= start_day,
                Expense.expense_date <= end_day,
                Expense.status != "rejected",
            )
            .group_by(Expense.project_id, Expense.currency_code)
            .all()
        )
        expenses_by_project: Dict[Optional[int], Decimal] = {}
        expense_currencies: Dict[Optional[int], set[str]] = {}
        for pid, code, total in expense_rows:
            amount = Decimal(str(total or 0))
            expenses_by_project[pid] = expenses_by_project.get(pid, Decimal("0")) + amount
            if amount != 0:
                expense_currencies.setdefault(pid, set()).add(_currency_code(code))

        cost_rows = (
            db.session.query(
                ProjectCost.project_id,
                ProjectCost.currency_code,
                func.sum(ProjectCost.amount).label("total"),
            )
            .filter(ProjectCost.cost_date >= start_day, ProjectCost.cost_date <= end_day)
            .group_by(ProjectCost.project_id, ProjectCost.currency_code)
            .all()
        )
        costs_by_project: Dict[Optional[int], Decimal] = {}
        cost_currencies: Dict[Optional[int], set[str]] = {}
        for pid, code, total in cost_rows:
            amount = Decimal(str(total or 0))
            costs_by_project[pid] = costs_by_project.get(pid, Decimal("0")) + amount
            if amount != 0:
                cost_currencies.setdefault(pid, set()).add(_currency_code(code))

        payment_currency = func.coalesce(Payment.currency, Invoice.currency_code)
        payment_rows = (
            db.session.query(
                Invoice.project_id,
                payment_currency,
                func.sum(Payment.amount).label("total"),
            )
            .join(Payment, Payment.invoice_id == Invoice.id)
            .filter(
                Payment.payment_date >= start_day,
                Payment.payment_date <= end_day,
                Payment.status == "completed",
            )
            .group_by(Invoice.project_id, payment_currency)
            .all()
        )
        revenue_by_project: Dict[Optional[int], Decimal] = {}
        revenue_currencies: Dict[Optional[int], set[str]] = {}
        for pid, code, total in payment_rows:
            amount = Decimal(str(total or 0))
            revenue_by_project[pid] = revenue_by_project.get(pid, Decimal("0")) + amount
            if amount != 0:
                revenue_currencies.setdefault(pid, set()).add(_currency_code(code))

        projects = {p.id: p for p in Project.query.all()}
        project_ids = (
            set(work_value_by_project)
            | set(cost_by_project)
            | set(expenses_by_project)
            | set(costs_by_project)
            | set(revenue_by_project)
        )

        def single_currency(amount: Decimal, codes: set[str]) -> Optional[str]:
            if amount == 0 or len(codes) != 1:
                return None
            return next(iter(codes))

        rows: List[Dict[str, Any]] = []
        for pid in project_ids:
            project = projects.get(pid)
            revenue = revenue_by_project.get(pid, Decimal("0"))
            work_value = work_value_by_project.get(pid, Decimal("0"))
            cost_total = cost_by_project.get(pid)
            labor = cost_total.cost if cost_total else Decimal("0")
            unknown_hours = cost_total.unknown_hours if cost_total else Decimal("0")
            expenses = expenses_by_project.get(pid, Decimal("0"))
            costs = costs_by_project.get(pid, Decimal("0"))
            total_cost = labor + expenses + costs
            profit = work_value - total_cost

            expense_codes = expense_currencies.get(pid, set())
            cost_codes = cost_currencies.get(pid, set())
            revenue_codes = revenue_currencies.get(pid, set())

            # Payments are shown beside profit but are not part of the profit calculation.
            profit_currencies: set[str] = set()
            if work_value != 0 or labor != 0:
                profit_currencies.add(default_currency)
            profit_currencies.update(expense_codes)
            profit_currencies.update(cost_codes)
            mixed_currencies = len(profit_currencies) > 1

            rows.append(
                {
                    "project_id": pid,
                    "project_name": ("No project" if pid is None else (project.name if project else f"Project {pid}")),
                    "revenue": float(revenue),
                    "revenue_currency": single_currency(revenue, revenue_codes),
                    "revenue_mixed_currencies": len(revenue_codes) > 1,
                    "work_value": float(work_value),
                    "labor_cost": float(labor),
                    "expenses": float(expenses),
                    "expenses_currency": single_currency(expenses, expense_codes),
                    "expenses_mixed_currencies": len(expense_codes) > 1,
                    "project_costs": float(costs),
                    "project_costs_currency": single_currency(costs, cost_codes),
                    "project_costs_mixed_currencies": len(cost_codes) > 1,
                    "total_cost": None if mixed_currencies else float(total_cost),
                    "margin": None if mixed_currencies else float(profit),
                    "margin_currency": (
                        None
                        if mixed_currencies
                        else (next(iter(profit_currencies)) if len(profit_currencies) == 1 else default_currency)
                    ),
                    "margin_percent": (
                        None if mixed_currencies else float((profit / work_value * 100) if work_value else 0)
                    ),
                    "mixed_currencies": mixed_currencies,
                    "unknown_cost_hours": float(unknown_hours),
                }
            )
        rows.sort(
            key=lambda r: (r["margin"] is not None, r["margin"] if r["margin"] is not None else 0.0),
            reverse=True,
        )
        return rows

    @staticmethod
    def linear_forecast_with_bands(
        values: List[float], forecast_days: int = 7
    ) -> Tuple[List[float], List[float], List[float]]:
        """Simple linear regression forecast with approximate 80% confidence bands."""
        n = len(values)
        if n < 2:
            avg = values[0] if values else 0.0
            return (
                [avg] * forecast_days,
                [avg * 0.85] * forecast_days,
                [avg * 1.15] * forecast_days,
            )

        xs = list(range(n))
        mean_x = sum(xs) / n
        mean_y = sum(values) / n
        num = sum((x - mean_x) * (y - mean_y) for x, y in zip(xs, values))
        den = sum((x - mean_x) ** 2 for x in xs) or 1.0
        slope = num / den
        intercept = mean_y - slope * mean_x

        residuals = [values[i] - (intercept + slope * xs[i]) for i in range(n)]
        std_err = (sum(r * r for r in residuals) / max(n - 2, 1)) ** 0.5

        forecast, lower, upper = [], [], []
        for i in range(1, forecast_days + 1):
            x = n - 1 + i
            pred = intercept + slope * x
            band = 1.28 * std_err * (1 + i / n) ** 0.5
            forecast.append(round(max(0.0, pred), 2))
            lower.append(round(max(0.0, pred - band), 2))
            upper.append(round(max(0.0, pred + band), 2))
        return forecast, lower, upper

    def org_utilization_forecast(self, start_date: date, end_date: date, forecast_weeks: int = 4) -> Dict[str, Any]:
        """Admin org-level utilization projection from historical billable ratio."""
        total_seconds = (
            db.session.query(func.sum(TimeEntry.duration_seconds))
            .filter(
                TimeEntry.end_time.isnot(None), TimeEntry.start_time >= start_date, TimeEntry.start_time <= end_date
            )
            .scalar()
            or 0
        )
        billable_seconds = (
            db.session.query(func.sum(TimeEntry.duration_seconds))
            .filter(
                TimeEntry.end_time.isnot(None),
                TimeEntry.billable.is_(True),
                TimeEntry.start_time >= start_date,
                TimeEntry.start_time <= end_date,
            )
            .scalar()
            or 0
        )
        total_hours = total_seconds / 3600
        billable_hours = billable_seconds / 3600
        ratio = billable_hours / total_hours if total_hours else 0
        weeks = max((end_date - start_date).days / 7, 1)
        weekly_hours = total_hours / weeks
        projected = [round(weekly_hours * ratio, 2) for _ in range(forecast_weeks)]
        return {
            "historical_billable_ratio": round(ratio, 3),
            "avg_weekly_hours": round(weekly_hours, 2),
            "projected_billable_hours_per_week": projected,
        }
