//! The doors of the leaderboard area. The old API v1 doors (`/api/v1/gamification/...`) keep
//! their paths and fields; the doors of the old screens live under `/api/v1/leaderboard` and
//! `/api/v1/admin/gamification`.

use serde::de::{self, Deserializer};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::{Ctx, Json, Query, Result};

use crate::store::{
    self, Badge, CatalogBadge, Leaderboard, LeaderboardEntry, NewBadge, NewLeaderboard, UserBadge,
};

#[derive(Debug, Serialize, TS)]
pub struct MeReply {
    pub badges: Vec<UserBadge>,
    pub points: i64,
    pub streak: i64,
    pub catalog: Vec<CatalogBadge>,
}

#[derive(Debug, Serialize, TS)]
pub struct BadgesReply {
    pub badges: Vec<Badge>,
}

#[derive(Debug, Serialize, TS)]
pub struct LeaderboardReply {
    pub leaderboard: Option<Leaderboard>,
    pub entries: Vec<LeaderboardEntry>,
    /// The entry of the signed-in person on this board, if they have one.
    pub my_rank: Option<LeaderboardEntry>,
}

#[derive(Debug, Serialize, TS)]
pub struct BoardsReply {
    pub boards: Vec<Leaderboard>,
}

#[derive(Debug, Serialize, TS)]
pub struct AdminReply {
    pub badges: Vec<Badge>,
    pub boards: Vec<Leaderboard>,
}

/// Put the default badges and the Weekly Hours board in place when there are none yet.
async fn ready(c: &Ctx) -> Result<()> {
    let needed = c.read(|r| store::defaults_needed(r)).await?;
    if needed {
        c.write(store::ensure_defaults).await?;
    }
    Ok(())
}

pub async fn me(c: Ctx) -> Result<Json<MeReply>> {
    let user = c.user()?;
    ready(&c).await?;
    let user_id = user.id;
    let reply = c
        .read(move |r| {
            let today = r.today()?;
            Ok(MeReply {
                badges: store::user_badges(r, user_id)?,
                points: store::user_points(r, user_id)?,
                streak: store::user_streak(r, user_id, today)?,
                catalog: store::badge_catalog(r, user_id, today)?,
            })
        })
        .await?;
    Ok(Json(reply))
}

pub async fn badges(c: Ctx) -> Result<Json<BadgesReply>> {
    ready(&c).await?;
    let reply = c
        .read(move |r| {
            Ok(BadgesReply {
                badges: store::active_badges(r)?,
            })
        })
        .await?;
    Ok(Json(reply))
}

#[derive(Debug, Default, Deserialize)]
pub struct BoardQuery {
    board_id: Option<String>,
    limit: Option<String>,
}

fn query_id(raw: Option<&str>) -> Option<i64> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| s.parse::<i64>().ok())
}

/// The board page of the leaderboard screen: the ranking of a board, with the entry of the
/// signed-in person. The ranking is calculated by the crm area, which owns the tables.
pub async fn view(c: Ctx, Query(q): Query<BoardQuery>) -> Result<Json<LeaderboardReply>> {
    let user = c.user()?;
    let board_id = query_id(q.board_id.as_deref());
    let limit = query_id(q.limit.as_deref())
        .filter(|n| *n > 0)
        .unwrap_or(50)
        .clamp(1, 100);
    ready(&c).await?;
    let reply = c
        .write(move |tx| {
            let board = match board_id {
                Some(id) => twb_crm::gamification::find_board(tx, id)?,
                None => twb_crm::gamification::first_active_board(tx)?,
            };
            let Some(board) = board else {
                return Ok(LeaderboardReply {
                    leaderboard: None,
                    entries: Vec::new(),
                    my_rank: None,
                });
            };
            twb_crm::gamification::calculate_leaderboard(tx, board.id)?;
            let entries = twb_crm::gamification::get_leaderboard(tx, &board, limit)?;
            let my_rank = store::user_rank(tx, &board, user.id)?;
            Ok(LeaderboardReply {
                leaderboard: Some(board),
                entries,
                my_rank,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// The active boards of the selector on the leaderboard page.
pub async fn boards(c: Ctx) -> Result<Json<BoardsReply>> {
    ready(&c).await?;
    let reply = c
        .read(move |r| {
            Ok(BoardsReply {
                boards: store::active_boards(r)?,
            })
        })
        .await?;
    Ok(Json(reply))
}

/// `GET /api/v1/admin/gamification`: every badge and every board for the admin page.
pub async fn admin_view(c: Ctx) -> Result<Json<AdminReply>> {
    ready(&c).await?;
    let reply = c
        .read(move |r| {
            Ok(AdminReply {
                badges: store::all_badges(r)?,
                boards: store::all_boards(r)?,
            })
        })
        .await?;
    Ok(Json(reply))
}

fn opt_id<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Option<i64>, D::Error> {
    match Option::<Value>::deserialize(d)? {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| de::Error::custom("Enter a whole number.")),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| de::Error::custom("Enter a whole number.")),
        _ => Err(de::Error::custom("Enter a whole number.")),
    }
}

/// The form of the old admin page: `action` and the fields of that action.
#[derive(Debug, Default, Deserialize, TS)]
pub struct AdminAction {
    #[serde(default)]
    #[ts(optional)]
    pub action: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub badge_id: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub points: Option<i64>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub board_id: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub icon: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub badge_type: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub rarity: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub leaderboard_type: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub period: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub criteria_type: Option<String>,
    #[serde(default, deserialize_with = "opt_id")]
    #[ts(optional)]
    pub target: Option<i64>,
    #[serde(default)]
    #[ts(optional)]
    pub milestone_type: Option<String>,
}

/// `POST /api/v1/admin/gamification`: the four actions of the old admin form.
pub async fn admin_action(c: Ctx, Json(input): Json<AdminAction>) -> Result<Json<Value>> {
    ready(&c).await?;
    let message = c
        .write(move |tx| {
            let message: Option<&'static str> = match input.action.as_deref() {
                Some("badge") => {
                    let badge = store::create_badge(
                        tx,
                        NewBadge {
                            name: input.name,
                            description: input.description,
                            icon: input.icon,
                            badge_type: input.badge_type,
                            criteria_type: input.criteria_type,
                            target: input.target,
                            milestone_type: input.milestone_type,
                            points: input.points,
                            rarity: input.rarity,
                        },
                    )?;
                    badge.map(|_| "Badge created")
                }
                Some("toggle_badge") => match input.badge_id {
                    Some(id) => store::toggle_badge(tx, id)?.map(|(_, active)| {
                        if active {
                            "Badge activated"
                        } else {
                            "Badge deactivated"
                        }
                    }),
                    None => None,
                },
                Some("toggle_leaderboard") => match input.board_id {
                    Some(id) => store::toggle_leaderboard(tx, id)?.map(|(_, active)| {
                        if active {
                            "Leaderboard activated"
                        } else {
                            "Leaderboard deactivated"
                        }
                    }),
                    None => None,
                },
                Some("leaderboard") => {
                    let board = store::create_leaderboard(
                        tx,
                        NewLeaderboard {
                            name: input.name,
                            description: input.description,
                            leaderboard_type: input.leaderboard_type,
                            period: input.period,
                        },
                    )?;
                    board.map(|_| "Leaderboard created")
                }
                _ => None,
            };
            Ok(message)
        })
        .await?;
    Ok(Json(json!({ "message": message })))
}
