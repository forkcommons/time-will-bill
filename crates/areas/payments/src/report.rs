//! Payment statistics and the analytics doors of the old `analytics.py` (payment summary, over
//! time, by status, by method, revenue against payments).

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::params_from_iter;
use twb_core::rusqlite::types::Value as Sql;
use twb_core::serde_json::{Value, json};
use twb_core::{Date, Dec4, Reader, Result, User};

/// The payments a non-admin may see: on bills they made, or on a project where they have hours.
/// Old `apply_user_payment_scope`.
pub fn user_payment_scope() -> &'static str {
    "(i.created_by = ? OR EXISTS (SELECT 1 FROM time_entries te
       WHERE i.project_id IS NOT NULL AND te.project_id = i.project_id AND te.user_id = ?))"
}

#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct StatGroup {
    pub count: i64,
    pub amount: Dec4,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct PaymentStats {
    pub total_payments: i64,
    pub total_amount: Dec4,
    pub total_fees: Dec4,
    pub total_net: Dec4,
    pub by_method: BTreeMap<String, StatGroup>,
    pub by_status: BTreeMap<String, StatGroup>,
    pub by_month: BTreeMap<String, StatGroup>,
}

fn add_group(map: &mut BTreeMap<String, StatGroup>, key: String, amount: Dec4) -> Result<()> {
    let group = map.entry(key).or_default();
    group.count += 1;
    group.amount = group.amount.add(amount)?;
    Ok(())
}

/// `GET /api/v1/payments/stats`: the old `/api/payments/stats`, with the same scope as the
/// payment list (admin or the bill's creator) and its filters.
pub fn payment_stats(
    r: &Reader,
    user: &User,
    filter: &crate::store::ListFilter,
) -> Result<PaymentStats> {
    let mut sql = String::from(
        "SELECT p.amount, coalesce(p.gateway_fee, 0), coalesce(p.net_amount, p.amount), p.status,
                coalesce(p.method, 'Unknown'), p.payment_date
         FROM payments p JOIN invoices i ON i.id = p.invoice_id WHERE 1=1",
    );
    let mut values: Vec<Sql> = Vec::new();
    if !user.is_admin {
        sql.push_str(" AND i.created_by = ?");
        values.push(Sql::Integer(user.id));
    }
    if let Some(status) = filter.status.as_deref().filter(|s| !s.trim().is_empty()) {
        sql.push_str(" AND p.status = ?");
        values.push(Sql::Text(status.trim().to_owned()));
    }
    if let Some(method) = filter.method.as_deref().filter(|s| !s.trim().is_empty()) {
        sql.push_str(" AND p.method = ?");
        values.push(Sql::Text(method.trim().to_owned()));
    }
    if let Some(invoice_id) = filter.invoice_id {
        sql.push_str(" AND p.invoice_id = ?");
        values.push(Sql::Integer(invoice_id));
    }
    if let Some(from) = filter.date_from {
        sql.push_str(" AND p.payment_date >= ?");
        values.push(Sql::Text(from.to_string()));
    }
    if let Some(to) = filter.date_to {
        sql.push_str(" AND p.payment_date <= ?");
        values.push(Sql::Text(to.to_string()));
    }
    let mut statement = r.prepare(&sql)?;
    let rows = statement.query_map(params_from_iter(values), |row| {
        Ok((
            row.get::<_, Dec4>(0)?,
            row.get::<_, Dec4>(1)?,
            row.get::<_, Dec4>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, Date>(5)?,
        ))
    })?;
    let mut stats = PaymentStats::default();
    for row in rows {
        let (amount, fee, net, status, method, day) = row?;
        stats.total_payments += 1;
        stats.total_amount = stats.total_amount.add(amount)?;
        stats.total_fees = stats.total_fees.add(fee)?;
        stats.total_net = stats.total_net.add(net)?;
        add_group(&mut stats.by_method, method, amount)?;
        add_group(&mut stats.by_status, status, amount)?;
        let month = format!("{:04}-{:02}", day.year(), day.month());
        add_group(&mut stats.by_month, month, amount)?;
    }
    Ok(stats)
}

fn range_of(r: &Reader, days: i64) -> Result<(Date, Date)> {
    let end = r.today()?;
    let start = end.add_days(-days.max(0));
    Ok((start, end))
}

fn scope_values(user: &User, values: &mut Vec<Sql>) {
    if !user.is_admin {
        values.push(Sql::Integer(user.id));
        values.push(Sql::Integer(user.id));
    }
}

fn scope_sql(user: &User, sql: &mut String) {
    if !user.is_admin {
        sql.push_str(&format!(" AND {}", user_payment_scope()));
    }
}

/// The old `payments-over-time`: one point per day, payments of every status.
pub fn payments_over_time(r: &Reader, user: &User, days: i64) -> Result<Value> {
    let (start, end) = range_of(r, days)?;
    let mut sql = String::from(
        "SELECT p.payment_date, coalesce(sum(p.amount), 0) FROM payments p
         JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ?",
    );
    scope_sql(user, &mut sql);
    sql.push_str(" GROUP BY p.payment_date");
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    scope_values(user, &mut values);
    let mut statement = r.prepare(&sql)?;
    let rows = statement.query_map(params_from_iter(values), |row| {
        Ok((row.get::<_, Date>(0)?, row.get::<_, Dec4>(1)?))
    })?;
    let mut by_day: BTreeMap<Date, Dec4> = BTreeMap::new();
    for row in rows {
        let (day, amount) = row?;
        let total = by_day.get(&day).copied().unwrap_or(Dec4::ZERO);
        by_day.insert(day, total.add(amount)?);
    }
    let mut labels = Vec::new();
    let mut data = Vec::new();
    let mut day = start;
    while day <= end {
        labels.push(day.to_string());
        data.push(by_day.get(&day).copied().unwrap_or(Dec4::ZERO));
        day = day.add_days(1);
    }
    Ok(json!({
        "labels": labels,
        "datasets": [{
            "label": "Payments Received",
            "data": data,
            "borderColor": "#10b981",
            "backgroundColor": "rgba(16, 185, 129, 0.1)",
            "tension": 0.4,
            "fill": true,
        }],
    }))
}

fn status_color(status: &str) -> &'static str {
    match status {
        "completed" => "#10b981",
        "pending" => "#f59e0b",
        "failed" => "#ef4444",
        "refunded" => "#6b7280",
        _ => "#4F46E5",
    }
}

/// The old `payments-by-status`.
pub fn payments_by_status(r: &Reader, user: &User, days: i64) -> Result<Value> {
    let (start, end) = range_of(r, days)?;
    let mut sql = String::from(
        "SELECT p.status, count(*), coalesce(sum(p.amount), 0) FROM payments p
         JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ?",
    );
    scope_sql(user, &mut sql);
    sql.push_str(" GROUP BY p.status");
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    scope_values(user, &mut values);
    let mut statement = r.prepare(&sql)?;
    let rows: Vec<(String, i64, Dec4)> = statement
        .query_map(params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut labels = Vec::new();
    let mut counts = Vec::new();
    let mut amounts = Vec::new();
    let mut colors = Vec::new();
    for (status, count, amount) in rows {
        let label = if status.trim().is_empty() {
            "Unknown".to_owned()
        } else {
            let mut chars = status.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => status.clone(),
            }
        };
        labels.push(label);
        counts.push(count);
        amounts.push(amount);
        colors.push(status_color(&status));
    }
    Ok(json!({
        "labels": labels,
        "count_dataset": {"label": "Payment Count", "data": counts, "backgroundColor": colors},
        "amount_dataset": {"label": "Total Amount", "data": amounts, "backgroundColor": colors},
    }))
}

const CHART_COLORS: [&str; 10] = [
    "#4F46E5", "#10b981", "#f59e0b", "#ef4444", "#8b5cf6", "#06b6d4", "#84cc16", "#f97316",
    "#ec4899", "#6366f1",
];

/// The old `payments-by-method`.
pub fn payments_by_method(r: &Reader, user: &User, days: i64) -> Result<Value> {
    let (start, end) = range_of(r, days)?;
    let mut sql = String::from(
        "SELECT p.method, count(*), coalesce(sum(p.amount), 0) FROM payments p
         JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ? AND p.method IS NOT NULL",
    );
    scope_sql(user, &mut sql);
    sql.push_str(" GROUP BY p.method ORDER BY sum(p.amount) DESC");
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    scope_values(user, &mut values);
    let mut statement = r.prepare(&sql)?;
    let rows: Vec<(Option<String>, i64, Dec4)> = statement
        .query_map(params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut labels = Vec::new();
    let mut amounts = Vec::new();
    for (method, _count, amount) in rows {
        let label = match method.as_deref().filter(|m| !m.trim().is_empty()) {
            Some(method) => crate::rules::method_display(method),
            None => "Other".into(),
        };
        labels.push(label);
        amounts.push(amount);
    }
    let colors: Vec<&str> = (0..labels.len())
        .map(|i| CHART_COLORS[i % CHART_COLORS.len()])
        .collect();
    Ok(json!({
        "labels": labels,
        "datasets": [{"label": "Amount", "data": amounts, "backgroundColor": colors, "borderWidth": 2}],
    }))
}

struct SummarySums {
    amount: Dec4,
    count: i64,
    fees: Dec4,
    net: Dec4,
}

fn summary_sums(r: &Reader, user: &User, from: Date, to: Date) -> Result<SummarySums> {
    let mut sql = String::from(
        "SELECT coalesce(sum(p.amount), 0), count(*), coalesce(sum(p.gateway_fee), 0),
                coalesce(sum(coalesce(p.net_amount, p.amount)), 0)
         FROM payments p JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ?",
    );
    scope_sql(user, &mut sql);
    let mut values: Vec<Sql> = vec![Sql::Text(from.to_string()), Sql::Text(to.to_string())];
    scope_values(user, &mut values);
    let (amount, count, fees, net): (Dec4, i64, Dec4, Dec4) =
        r.query_row(&sql, params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?;
    Ok(SummarySums {
        amount,
        count,
        fees,
        net,
    })
}

/// The old `payment-summary`: this period against the one before it.
pub fn payment_summary(r: &Reader, user: &User, days: i64) -> Result<Value> {
    let (start, end) = range_of(r, days)?;
    let prev_end = start.add_days(-1);
    let prev_start = prev_end.add_days(-days.max(0));
    let current = summary_sums(r, user, start, end)?;
    let previous = summary_sums(r, user, prev_start, prev_end)?;
    let change = |now: Dec4, before: Dec4| -> Result<Dec4> {
        if before <= Dec4::ZERO {
            return Ok(Dec4::ZERO);
        }
        now.sub(before)?.percent_of(before, 1)
    };
    let amount_change = change(current.amount, previous.amount)?;
    let count_change = change(
        Dec4::from_int(current.count)?,
        Dec4::from_int(previous.count)?,
    )?;

    let mut sql = String::from(
        "SELECT p.status, coalesce(sum(p.amount), 0) FROM payments p
         JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ?",
    );
    scope_sql(user, &mut sql);
    sql.push_str(" GROUP BY p.status");
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    scope_values(user, &mut values);
    let mut statement = r.prepare(&sql)?;
    let rows: Vec<(String, Dec4)> = statement
        .query_map(params_from_iter(values), |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut completed = Dec4::ZERO;
    let mut pending = Dec4::ZERO;
    for (status, amount) in rows {
        match status.as_str() {
            "completed" => completed = amount,
            "pending" => pending = amount,
            _ => {}
        }
    }
    let avg = if current.count > 0 {
        current.amount.div_to(Dec4::from_int(current.count)?, 2)?
    } else {
        Dec4::ZERO
    };
    Ok(json!({
        "total_amount": current.amount.round_to(2)?,
        "amount_change": amount_change,
        "payment_count": current.count,
        "count_change": count_change,
        "total_fees": current.fees.round_to(2)?,
        "total_net": current.net.round_to(2)?,
        "completed_amount": completed.round_to(2)?,
        "pending_amount": pending.round_to(2)?,
        "avg_payment": avg.round_to(2)?,
    }))
}

/// The old `revenue-vs-payments`: billable hours (and projects fees for an admin) against the
/// completed payments of the period.
pub fn revenue_vs_payments(r: &Reader, user: &User, days: i64) -> Result<Value> {
    let (start, end) = range_of(r, days)?;
    let currency: String = r.setting("currency")?;
    let mut filter = String::from(
        "t.end_time IS NOT NULL AND t.start_time >= ? AND t.start_time <= ?
         AND (t.project_id IS NULL OR EXISTS (SELECT 1 FROM projects p WHERE p.id = t.project_id AND p.billable = 1))",
    );
    let mut values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    if !user.is_admin {
        filter.push_str(" AND t.user_id = ?");
        values.push(Sql::Integer(user.id));
    }
    let entries = twb_prices::money::billable_money(r, &filter, &values, false)?;
    let entry_money = Dec4::sum(entries.iter().map(|e| e.amount))?;
    let mut potential = entry_money;
    if user.is_admin {
        let fees = twb_prices::fees::totals_by_project(r, start, end)?;
        potential = potential.add(Dec4::sum(fees.values().copied())?)?;
    }
    let mut sql = String::from(
        "SELECT coalesce(sum(p.amount), 0) FROM payments p JOIN invoices i ON i.id = p.invoice_id
         WHERE p.payment_date >= ? AND p.payment_date <= ? AND p.status = 'completed'",
    );
    scope_sql(user, &mut sql);
    let mut pay_values: Vec<Sql> = vec![Sql::Text(start.to_string()), Sql::Text(end.to_string())];
    scope_values(user, &mut pay_values);
    let actual: Dec4 = r.query_row(&sql, params_from_iter(pay_values), |row| row.get(0))?;
    let rate = if potential > Dec4::ZERO {
        actual.percent_of(potential, 1)?
    } else {
        Dec4::ZERO
    };
    let outstanding = potential.sub(actual)?;
    let outstanding_shown = if outstanding > Dec4::ZERO {
        outstanding.round_to(2)?
    } else {
        Dec4::ZERO
    };
    let actual_rounded = actual.round_to(2)?;
    Ok(json!({
        "potential_revenue": potential.round_to(2)?,
        "actual_payments": actual_rounded,
        "outstanding": outstanding.round_to(2)?,
        "collection_rate": rate,
        "currency": currency,
        "labels": ["Collected", "Outstanding"],
        "data": [actual_rounded, outstanding_shown],
    }))
}
