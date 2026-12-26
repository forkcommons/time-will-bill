//! Heuristic categorization of time entries and project/task keyword matching.
//! The old program: `app/services/ai_categorization_service.py`.

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::Serialize;
use ts_rs::TS;
use twb_core::{Dec4, Reader, Result};

const CATEGORY_PATTERNS: &[(&str, &[&str], &[&str])] = &[
    (
        "development",
        &[
            "code",
            "develop",
            "programming",
            "debug",
            "fix",
            "bug",
            "feature",
            "api",
            "backend",
            "frontend",
        ],
        &["software", "app", "website", "system"],
    ),
    (
        "design",
        &[
            "design",
            "ui",
            "ux",
            "mockup",
            "wireframe",
            "prototype",
            "figma",
            "sketch",
        ],
        &["design", "ui", "ux", "branding"],
    ),
    (
        "meeting",
        &[
            "meeting", "call", "discuss", "review", "standup", "sync",
        ],
        &[],
    ),
    (
        "documentation",
        &[
            "document",
            "write",
            "docs",
            "readme",
            "spec",
            "requirements",
        ],
        &["documentation", "wiki"],
    ),
    (
        "testing",
        &["test", "qa", "quality", "verify", "validate", "check"],
        &["testing", "qa"],
    ),
    (
        "support",
        &[
            "support", "help", "ticket", "issue", "customer", "client",
        ],
        &["support", "helpdesk"],
    ),
    (
        "research",
        &["research", "investigate", "analyze", "study", "explore"],
        &["research", "analysis"],
    ),
];

/// The category and its score.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Categorization {
    pub category: String,
    pub confidence: Dec4,
    #[ts(type = "Record<string, number>")]
    pub all_matches: BTreeMap<String, i64>,
}

/// One entry for `auto_categorize_batch`.
#[derive(Debug, Clone, Default)]
pub struct EntryText {
    pub entry_id: i64,
    pub notes: Option<String>,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
}

/// `_categorize_text`: each keyword found gives 1, each project word gives 2.
pub fn categorize_text(text: &str) -> Vec<(String, i64)> {
    if text.is_empty() {
        return Vec::new();
    }
    let lower = text.to_lowercase();
    let mut out = Vec::new();
    for (category, keywords, projects) in CATEGORY_PATTERNS {
        let mut score = 0i64;
        for keyword in *keywords {
            if lower.contains(keyword) {
                score += 1;
            }
        }
        for pattern in *projects {
            if lower.contains(pattern) {
                score += 2;
            }
        }
        if score > 0 {
            out.push(((*category).to_owned(), score));
        }
    }
    out
}

fn best_category(scores: &BTreeMap<String, i64>) -> Categorization {
    // The old dict kept the pattern order, so a tie goes to the first category of the list.
    let mut best: Option<(&str, i64)> = None;
    for (category, _, _) in CATEGORY_PATTERNS {
        if let Some(score) = scores.get(*category)
            && best.is_none_or(|(_, top)| *score > top)
        {
            best = Some((category, *score));
        }
    }
    match best {
        Some((category, score)) => {
            let confidence =
                Dec4::from_raw(score.saturating_mul(10000) / 3).min(Dec4::from_raw(10000));
            Categorization {
                category: category.to_owned(),
                confidence,
                all_matches: scores.clone(),
            }
        }
        None => Categorization {
            category: "uncategorized".to_owned(),
            confidence: Dec4::ZERO,
            all_matches: BTreeMap::new(),
        },
    }
}

/// `categorize_time_entry`: notes, project name and task name together.
pub fn categorize_time_entry(
    notes: Option<&str>,
    project_name: Option<&str>,
    task_name: Option<&str>,
) -> Categorization {
    let mut scores: BTreeMap<String, i64> = BTreeMap::new();
    for text in [notes, project_name, task_name].into_iter().flatten() {
        for (category, score) in categorize_text(text) {
            *scores.entry(category).or_insert(0) += score;
        }
    }
    best_category(&scores)
}

/// `auto_categorize_batch`: one result for each entry.
pub fn auto_categorize_batch(entries: &[EntryText]) -> BTreeMap<i64, Categorization> {
    entries
        .iter()
        .map(|entry| {
            (
                entry.entry_id,
                categorize_time_entry(
                    entry.notes.as_deref(),
                    entry.project_name.as_deref(),
                    entry.task_name.as_deref(),
                ),
            )
        })
        .collect()
}

fn words(text: &str) -> BTreeSet<String> {
    Regex::new(r"\b\w+\b")
        .expect("the word pattern is fixed")
        .find_iter(&text.to_lowercase())
        .map(|m| m.as_str().to_owned())
        .collect()
}

/// `_calculate_match_score`: shared words over the words of the description, plus a phrase bonus.
pub fn calculate_match_score(
    description: &str,
    name: &str,
    entity_description: Option<&str>,
) -> Result<Dec4> {
    let description = description.to_lowercase();
    let entity_text = format!("{} {}", name, entity_description.unwrap_or("")).to_lowercase();
    let desc_words = words(&description);
    let entity_words = words(&entity_text);
    let common = desc_words.intersection(&entity_words).count() as i64;
    let mut score = if desc_words.is_empty() {
        Dec4::ZERO
    } else {
        Dec4::from_int(common)?
            .div_to(Dec4::from_int(desc_words.len() as i64)?, 4)?
    };
    if entity_text.contains(&description) || description.contains(&name.to_lowercase()) {
        score = score.add(Dec4::from_raw(3000))?;
    }
    Ok(if score > Dec4::from_int(1)? {
        Dec4::from_int(1)?
    } else {
        score
    })
}

/// A project guess from a description.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ProjectGuess {
    pub project_id: i64,
    pub project_name: String,
    pub confidence: Dec4,
    pub reason: String,
}

/// A task guess from a description.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TaskGuess {
    pub task_id: i64,
    pub task_name: String,
    pub confidence: Dec4,
    pub reason: String,
}

/// `suggest_project_for_entry`: the best project of the last 90 days over the 0.3 threshold.
pub fn suggest_project_for_entry(
    r: &Reader,
    description: &str,
    user_id: i64,
) -> Result<Option<ProjectGuess>> {
    let cutoff = r.now().add_seconds(-90 * 86400);
    let mut q = r.prepare(
        "SELECT DISTINCT p.id, p.name, coalesce(p.description, '')
         FROM projects p JOIN time_entries e ON e.project_id = p.id
         WHERE e.user_id = ?1 AND e.start_time >= ?2",
    )?;
    let projects: Vec<(i64, String, String)> = q
        .query_map(twb_core::rusqlite::params![user_id, cutoff], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let threshold = Dec4::parse("0.3").expect("0.3");
    let mut best: Option<(i64, String, Dec4)> = None;
    for (id, name, entity_description) in projects {
        let score = calculate_match_score(description, &name, Some(&entity_description))?;
        if best.as_ref().is_none_or(|(_, _, top)| score > *top) {
            best = Some((id, name, score));
        }
    }
    Ok(match best {
        Some((id, name, score)) if score > threshold => Some(ProjectGuess {
            project_id: id,
            project_name: name,
            confidence: if score > Dec4::from_int(1)? {
                Dec4::from_int(1)?
            } else {
                score
            },
            reason: "Pattern match with project".to_owned(),
        }),
        _ => None,
    })
}

/// `suggest_task_for_entry`: the best task of the project over the 0.3 threshold.
pub fn suggest_task_for_entry(
    r: &Reader,
    description: &str,
    project_id: i64,
) -> Result<Option<TaskGuess>> {
    let mut q = r.prepare(
        "SELECT id, name, coalesce(description, '') FROM tasks WHERE project_id = ?1",
    )?;
    let tasks: Vec<(i64, String, String)> = q
        .query_map([project_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let threshold = Dec4::parse("0.3").expect("0.3");
    let mut best: Option<(i64, String, Dec4)> = None;
    for (id, name, entity_description) in tasks {
        let score = calculate_match_score(description, &name, Some(&entity_description))?;
        if best.as_ref().is_none_or(|(_, _, top)| score > *top) {
            best = Some((id, name, score));
        }
    }
    Ok(match best {
        Some((id, name, score)) if score > threshold => Some(TaskGuess {
            task_id: id,
            task_name: name,
            confidence: if score > Dec4::from_int(1)? {
                Dec4::from_int(1)?
            } else {
                score
            },
            reason: "Pattern match with task".to_owned(),
        }),
        _ => None,
    })
}

/// `learn_from_user_patterns`: the category counts of the last 1000 entries and the top category
/// of each project.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct Learned {
    #[ts(type = "Record<string, number>")]
    pub category_distribution: BTreeMap<String, i64>,
    #[ts(type = "Record<string, string>")]
    pub project_categories: BTreeMap<String, String>,
}

pub fn learn_from_user_patterns(r: &Reader, user_id: i64) -> Result<Learned> {
    let mut q = r.prepare(
        "SELECT e.id, e.notes, e.project_id, p.name, k.name
         FROM time_entries e LEFT JOIN projects p ON p.id = e.project_id
         LEFT JOIN tasks k ON k.id = e.task_id
         WHERE e.user_id = ?1 LIMIT 1000",
    )?;
    let rows: Vec<(
        i64,
        Option<String>,
        Option<i64>,
        Option<String>,
        Option<String>,
    )> = q
        .query_map([user_id], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
            ))
        })?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut distribution: BTreeMap<String, i64> = BTreeMap::new();
    let mut project_categories: BTreeMap<i64, BTreeMap<String, i64>> = BTreeMap::new();
    for (_id, notes, project_id, project_name, task_name) in rows {
        let category = categorize_time_entry(
            notes.as_deref(),
            project_name.as_deref(),
            task_name.as_deref(),
        )
        .category;
        *distribution.entry(category.clone()).or_insert(0) += 1;
        if let Some(project_id) = project_id {
            *project_categories
                .entry(project_id)
                .or_default()
                .entry(category)
                .or_insert(0) += 1;
        }
    }
    let project_categories = project_categories
        .into_iter()
        .map(|(pid, cats)| {
            let top = cats
                .into_iter()
                .max_by_key(|(_, count)| *count)
                .map(|(category, _)| category)
                .unwrap_or_else(|| "uncategorized".to_owned());
            (pid.to_string(), top)
        })
        .collect();
    Ok(Learned {
        category_distribution: distribution,
        project_categories,
    })
}
