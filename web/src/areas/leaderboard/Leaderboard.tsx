import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Avatar,
  Badge,
  Card,
  DateText,
  EmptyState,
  ErrorBox,
  formatNumber,
  Grid,
  LinkButton,
  Loading,
  Num,
  PageHead,
  Progress,
  Row,
  Stack,
  StatTile,
  t,
  useLive,
  useMe,
} from "../../kit";
import {
  badgeTypeLabel,
  boardsApi,
  leaderboardApi,
  periodLabel,
  progressUnit,
  rarityLabel,
  rarityTone,
  scoreUnit,
} from "./parts.tsx";
import type { BoardsReply, LeaderboardReply, MeReply } from "./types/index.ts";

export default function LeaderboardPage() {
  const me = useMe();
  const client = useQueryClient();
  const [address, setAddress] = useSearchParams();
  const boardId = address.get("board_id") ?? "";
  const profile = useQuery({
    queryKey: ["leaderboard", "me"],
    queryFn: () => api.get<MeReply>(`${leaderboardApi}/me`),
  });
  const boards = useQuery({
    queryKey: ["leaderboard", "boards"],
    queryFn: () => api.get<BoardsReply>(boardsApi),
  });
  const board = useQuery({
    queryKey: ["leaderboard", "board", boardId],
    queryFn: () =>
      api.get<LeaderboardReply>(`${leaderboardApi}/leaderboard`, {
        board_id: boardId || undefined,
      }),
  });
  useLive("badge.", () => {
    void client.invalidateQueries({ queryKey: ["leaderboard"] });
  });

  const boardList = boards.data?.boards ?? [];
  const current = board.data?.leaderboard ?? null;
  const unit = current ? scoreUnit(current.leaderboard_type) : { unit: t("pts"), decimals: 0 };
  const myRank = board.data?.my_rank ?? null;
  const pickBoard = (id: string) => {
    const next = new URLSearchParams(address);
    if (id) next.set("board_id", id);
    else next.delete("board_id");
    setAddress(next, { replace: true });
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Leaderboard")}
        sub={t("Badges and rankings")}
        actions={
          me.user.is_admin ? (
            <LinkButton to="/admin/gamification" small>
              {t("Manage badges and leaderboards")}
            </LinkButton>
          ) : null
        }
      />
      <ErrorBox
        error={profile.error ?? boards.error ?? board.error}
        retry={() => {
          void profile.refetch();
          void boards.refetch();
          void board.refetch();
        }}
      />
      {profile.isPending && <Loading />}
      {profile.data && (
        <>
          <Grid min={10}>
            <StatTile label={t("Your points")} value={<Num value={profile.data.points} />} />
            <StatTile
              label={t("Current streak")}
              value={
                <>
                  <Num value={profile.data.streak} />{" "}
                  <span className="muted">{t("days")}</span>
                </>
              }
            />
            <StatTile label={t("Badges earned")} value={<Num value={profile.data.badges.length} />} />
            <StatTile
              label={t("Your rank")}
              value={
                myRank ? (
                  <span data-fmt="">#{myRank.rank}</span>
                ) : (
                  <span className="muted">{t("Unranked")}</span>
                )
              }
            />
          </Grid>
          <Card title={t("Recent badges")}>
            {profile.data.badges.length === 0 ? (
              <p className="muted">{t("No badges yet — keep tracking!")}</p>
            ) : (
              <ul>
                {profile.data.badges.slice(0, 8).map((earned) => (
                  <li key={earned.id}>
                    <Row>
                      <strong>{earned.badge.name}</strong>
                      <Badge tone={rarityTone(earned.badge.rarity)}>
                        {rarityLabel(earned.badge.rarity)}
                      </Badge>
                      <span className="muted">{t("{points} pts", { points: earned.badge.points })}</span>
                      <DateText value={earned.earned_at} />
                    </Row>
                  </li>
                ))}
              </ul>
            )}
          </Card>
          <Card
            title={t("Badge catalog")}
            actions={<span className="muted">{t("Earn badges by tracking time, finishing tasks, and keeping streaks.")}</span>}
          >
            {profile.data.catalog.length === 0 ? (
              <p className="muted">{t("No badges configured yet.")}</p>
            ) : (
              <Grid min={16}>
                {profile.data.catalog.map((item) => (
                  <Card key={item.id}>
                    <Stack gap="small">
                      <Row between>
                        <strong>{item.name}</strong>
                        <Badge tone={rarityTone(item.rarity)}>{rarityLabel(item.rarity)}</Badge>
                      </Row>
                      <p className="muted">
                        {item.description && <span>{item.description} · </span>}
                        {t("{points} pts", { points: item.points })}
                      </p>
                      <p className="muted">
                        {badgeTypeLabel(item.badge_type)}
                      </p>
                      {item.earned ? (
                        <Row>
                          <Badge tone="good">{t("Earned")}</Badge>
                          {item.earned_at && <DateText value={item.earned_at} />}
                        </Row>
                      ) : item.unit && item.target ? (
                        <>
                          <Row between>
                            <span>
                              {t("{current} / {target} {unit}", {
                                current: formatNumber(item.current ?? 0, 0),
                                target: formatNumber(item.target, 0),
                                unit: progressUnit(item.unit),
                              })}
                            </span>
                            <span data-fmt="">{item.progress}%</span>
                          </Row>
                          <Progress value={item.progress} label={t("Progress")} />
                        </>
                      ) : (
                        <p className="muted">{t("Not earned yet")}</p>
                      )}
                    </Stack>
                  </Card>
                ))}
              </Grid>
            )}
          </Card>
        </>
      )}
      {boardList.length > 0 && (
        <label className="field">
          <span>{t("Leaderboard")}</span>
          <select value={boardId} onChange={(e) => pickBoard(e.target.value)}>
            {boardList.map((b) => (
              <option key={b.id} value={String(b.id)}>
                {b.name}
              </option>
            ))}
          </select>
        </label>
      )}
      {board.data && !current && (
        <EmptyState title={t("No rankings yet.")} text={t("An administrator turns leaderboards on in the admin page.")} />
      )}
      {current && (
        <Card
          title={current.name}
          actions={
            <span className="muted">
              {t("{period} · {unit}", { period: periodLabel(current.period), unit: unit.unit })}
            </span>
          }
        >
          {current.description && <p className="muted">{current.description}</p>}
          <table className="cards">
            <thead>
              <tr>
                <th scope="col">{t("Rank")}</th>
                <th scope="col">{t("User")}</th>
                <th scope="col" className="end">
                  {t("Score")}
                </th>
              </tr>
            </thead>
            <tbody>
              {(board.data?.entries ?? []).map((entry) => {
                const name = entry.user?.display_name ?? entry.user?.username ?? `#${entry.user_id}`;
                const mine = entry.user_id === me.user.id;
                return (
                  <tr key={entry.id}>
                    <td data-label={t("Rank")}>
                      <strong data-fmt="">#{entry.rank}</strong>
                    </td>
                    <td data-label={t("User")}>
                      <Row>
                        <Avatar name={name} src={entry.user?.avatar_url} size={28} />
                        <span>
                          {name}
                          {mine && <span className="muted"> ({t("you")})</span>}
                        </span>
                      </Row>
                    </td>
                    <td data-label={t("Score")} className="end">
                      <Num value={entry.score} decimals={unit.decimals} />{" "}
                      <span className="muted">{unit.unit}</span>
                    </td>
                  </tr>
                );
              })}
              {(board.data?.entries ?? []).length === 0 && (
                <tr>
                  <td colSpan={3} className="muted">
                    {t("No rankings yet.")}
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </Card>
      )}
    </Stack>
  );
}
