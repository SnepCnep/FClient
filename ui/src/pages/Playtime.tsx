import { Empty, PageHead, Section, Stat } from "../components/ui";
import { useApp } from "../lib/context";
import { ago, duration, number, shortDay, weekday } from "../lib/format";
import type { DayTotal, Snapshot } from "../lib/types";

export default function Playtime({ snapshot }: { snapshot: Snapshot }) {
  const { t, lang } = useApp();
  const totals = snapshot.playtime?.totals ?? [];
  const days = snapshot.playtime?.days ?? [];
  const total = totals.reduce((sum, x) => sum + x.seconds, 0);
  const sessions = totals.reduce((sum, x) => sum + x.sessions, 0);
  const week = days.slice(-7).reduce((sum, d) => sum + d.seconds, 0);
  const fortnight = days.reduce((sum, d) => sum + d.seconds, 0);
  const names = new Map(snapshot.servers.map((s) => [s.id, s.name]));
  const most = Math.max(1, ...totals.map((x) => x.seconds));

  return (
    <div className="page">
      <PageHead title={t.playtime.title} intro={t.playtime.intro} />
      {!snapshot.settings.trackPlaytime && <p className="notice">{t.playtime.trackingOff}</p>}

      {total === 0 ? (
        snapshot.playing ? (
          <Empty icon="clock" title={t.playtime.countingTitle} text={t.playtime.countingText} />
        ) : (
          <Empty icon="clock" title={t.playtime.noPlaytimeTitle} text={t.playtime.noPlaytimeText} />
        )
      ) : (
        <>
          <div className="stats">
            <Stat label={t.home.total} value={duration(total)} />
            <Stat label={t.home.week} value={duration(week)} />
            <Stat label={t.playtime.last14} value={duration(fortnight)} />
            <Stat label={t.home.sessions} value={number(sessions, lang)} />
          </div>

          <Section title={t.playtime.last14} aside={<span className="faint num">{duration(fortnight)}</span>}>
            <DayChart days={days} />
          </Section>

          <Section title={t.playtime.perServer}>
            <ol className="ranked">
              {totals.map((x) => (
                <li key={x.serverId ?? "other"}>
                  <div className="ranked-text">
                    <strong>{x.serverId ? names.get(x.serverId) ?? t.playtime.otherServers : t.playtime.otherServers}</strong>
                    <span className="faint">
                      {t.playtime.sessions(x.sessions)}
                      {x.lastPlayedAt && ` · ${t.playtime.lastPlayed(ago(x.lastPlayedAt, lang))}`}
                    </span>
                  </div>
                  <span className="ranked-bar" aria-hidden>
                    <span style={{ width: `${Math.max(1.5, (x.seconds / most) * 100)}%` }} />
                  </span>
                  <span className="num ranked-value">{duration(x.seconds)}</span>
                </li>
              ))}
            </ol>
          </Section>
        </>
      )}
    </div>
  );
}

/** One bar per day: one colour, value on hover, the best day labelled. A table carries the same numbers for screen readers. */
function DayChart({ days }: { days: DayTotal[] }) {
  const { t, lang } = useApp();
  const max = Math.max(1, ...days.map((d) => d.seconds));
  const best = days.reduce<DayTotal | null>((top, d) => (d.seconds > (top?.seconds ?? 0) ? d : top), null);
  const total = days.reduce((sum, d) => sum + d.seconds, 0);
  return (
    <figure className="day-chart">
      <div className="day-bars" aria-hidden>
        {days.map((d) => (
          <div key={d.day} className="day">
            <span className="day-bar" data-tip={`${shortDay(d.day, lang)}: ${d.seconds ? duration(d.seconds) : t.playtime.noPlay}`} style={{ height: d.seconds ? `${Math.max(3, (d.seconds / max) * 100)}%` : 0 }}>
              {best?.day === d.day && <span className="day-best num">{duration(d.seconds)}</span>}
            </span>
          </div>
        ))}
      </div>
      <div className="day-axis" aria-hidden>
        {days.map((d, i) => (
          <span key={d.day}>{i % 2 === 1 || i === days.length - 1 ? weekday(d.day, lang) : ""}</span>
        ))}
      </div>
      <table className="visually-hidden">
        <caption>{t.playtime.chartLabel(duration(total))}</caption>
        <tbody>
          {days.map((d) => (
            <tr key={d.day}>
              <th scope="row">{shortDay(d.day, lang)}</th>
              <td>{duration(d.seconds)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  );
}
