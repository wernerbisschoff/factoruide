import { type DungeonOption, type DungeonRef } from "../api";
import { useAreaName, useT } from "../i18n";
import { Hint } from "./Hint";

/** A dungeon's choice: automatic, forced, forced with all its quests, or excluded. */
export interface DungeonChoices {
  forced: DungeonRef[];
  forcedQuests: DungeonRef[];
  excluded: DungeonRef[];
}

/** What tells two choices apart: an area and, when it is one, the wing of it. */
const keyOf = (r: DungeonRef) => `${r.area}:${r.wing ?? ""}`;
/** The choice a dungeon option is. */
const refOf = (d: DungeonOption): DungeonRef => ({ area: d.id, wing: d.wing });

interface Props {
  dungeons: DungeonOption[];
  choices: DungeonChoices;
  onChange: (choices: DungeonChoices) => void;
  /** Levels dungeons are run at, around their level, and the game's highest level. */
  from: number;
  to: number;
  maxLevel: number;
  onLevels: (from: number, to: number) => void;
}

/** The levels a dungeon of level `level` is run at: from `from` to `to` around it, within the
 * game's levels, at the highest one when the window is above them (null: none). */
export function dungeonLevels(level: number, from: number, to: number, maxLevel: number): [number, number] | null {
  const [low, high] = [Math.min(maxLevel, Math.max(1, level + from)), Math.min(maxLevel, level + to)];
  return low <= high ? [low, high] : null;
}

/** The dungeons whose levels the choice leaves none for (empty: the choice works). */
export function dungeonsWithoutLevels(dungeons: DungeonOption[], from: number, to: number, maxLevel: number): DungeonOption[] {
  return dungeons.filter((d) => d.level != null && !dungeonLevels(d.level, from, to, maxLevel));
}

const signed = (n: number) => (n > 0 ? `+${n}` : String(n));

type DungeonState = "" | "forced" | "quests" | "excluded";

/** The dungeons by level, a click cycling one: automatic → forced → forced with its quests →
 * excluded. Above them, the levels they are run at, which the guide keeps to. */
export function DungeonPanel({ dungeons, choices, onChange, from, to, maxLevel, onLevels }: Props) {
  const t = useT();
  const areaName = useAreaName();
  const { forced, forcedQuests, excluded } = choices;
  const stateOf = (ref: DungeonRef): DungeonState => {
    const key = keyOf(ref);
    return forcedQuests.some((x) => keyOf(x) === key)
      ? "quests"
      : forced.some((x) => keyOf(x) === key)
        ? "forced"
        : excluded.some((x) => keyOf(x) === key)
          ? "excluded"
          : "";
  };
  const NEXT: Record<DungeonState, DungeonState> = { "": "forced", forced: "quests", quests: "excluded", excluded: "" };
  const cycle = (d: DungeonOption) => put(refOf(d), NEXT[stateOf(refOf(d))]);
  /** Puts the dungeon of `ref` in state `next` ("": automatic), out of the others. */
  const put = (ref: DungeonRef, next: DungeonState) => {
    const key = keyOf(ref);
    const without = (refs: DungeonRef[]) => refs.filter((x) => keyOf(x) !== key);
    onChange({
      forced: next === "forced" ? [...without(forced), ref] : without(forced),
      forcedQuests: next === "quests" ? [...without(forcedQuests), ref] : without(forcedQuests),
      excluded: next === "excluded" ? [...without(excluded), ref] : without(excluded),
    });
  };
  const LABELS: Record<DungeonState, string> = { "": t("Automatique"), forced: t("Forcé"), quests: t("Forcé avec ses quêtes"), excluded: t("Exclu") };
  const ICONS: Record<DungeonState, string> = { "": "", forced: "★", quests: "★★", excluded: "✕" };
  const GROUPS: { state: Exclude<DungeonState, "">; refs: DungeonRef[] }[] = [
    { state: "forced", refs: forced },
    { state: "quests", refs: forcedQuests },
    { state: "excluded", refs: excluded },
  ];
  const byKey = new Map(dungeons.map((d) => [keyOf(refOf(d)), d]));
  const levels = (d: DungeonOption) => {
    const range = d.level == null ? null : dungeonLevels(d.level, from, to, maxLevel);
    return range ? (range[0] === range[1] ? String(range[0]) : `${range[0]}–${range[1]}`) : "";
  };
  const empty = dungeonsWithoutLevels(dungeons, from, to, maxLevel);
  // A slider with two handles: the lowest and the highest level, around the dungeon's.
  const [low, high] = [-10, 10];
  const at = (n: number) => String((n - low) / (high - low));

  return (
    <section className="panel dungeons-layout">
      <div>
        <h3>
          {t("Donjons")}
          <Hint text={`${t("Cliquez un donjon : forcé → forcé avec ses quêtes → exclu → automatique.")} ${t("Forcé : fait même s'il n'est pas rentable.")} ${t("Avec ses quêtes : toutes celles que le personnage peut prendre, même peu rentables.")}`} />
        </h3>
        <div className="dungeon-levels">
          <span>
            {t("Niveau des donjons, par rapport à leurs monstres")}
            <Hint text={t("Le guide fait chaque donjon entre ces niveaux, jamais en dehors : les niveaux affichés sous chaque donjon. Le profil de progression les remet à sa valeur.")} />
          </span>
          <div className="dual-range" style={{ ["--from" as string]: at(from), ["--to" as string]: at(to) }}>
            <input type="range" aria-label={t("Minimum")} min={low} max={high} value={from} onChange={(e) => onLevels(Math.min(Number(e.target.value), to), to)} />
            <input type="range" aria-label={t("Maximum")} min={low} max={high} value={to} onChange={(e) => onLevels(from, Math.max(Number(e.target.value), from))} />
          </div>
          <strong className="dual-range-value">{t("de {from} à {to}", { from: signed(from), to: signed(to) })}</strong>
        </div>
        {empty.length > 0 && (
          <p className="error">{t("Aucun niveau possible pour : {names}. Changez le minimum ou le maximum.", { names: empty.map(areaName).join(", ") })}</p>
        )}
        <div className="dungeon-grid">
          {dungeons.map((d) => {
            const state = stateOf(refOf(d));
            return (
              <button key={keyOf(refOf(d))} className={`dungeon ${state}`} onClick={() => cycle(d)} title={LABELS[state]} aria-label={`${areaName(d)} ${levels(d)} : ${LABELS[state]}`}>
                <span>
                  {state === "forced" && <b aria-hidden>★ </b>}
                  {state === "quests" && <b aria-hidden>★★ </b>}
                  {state === "excluded" && <b aria-hidden>✕ </b>}
                  {areaName(d)}
                </span>
                <small>{levels(d)}</small>
              </button>
            );
          })}
        </div>
      </div>
      {/* Beside them, the dungeons chosen, by state, with the levels they are run at. */}
      <div className="zone-panel-side">
        {GROUPS.every((g) => g.refs.length === 0) && <p className="muted">{t("Aucun donjon choisi : le guide fait ceux qui valent le coup.")}</p>}
        {GROUPS.filter((g) => g.refs.length > 0).map(({ state, refs }) => (
          <div key={state} className={`zone-group dungeon-group ${state}`}>
            <div className="zone-group-head">
              {ICONS[state]} {LABELS[state]}
              <span className="muted">{refs.length}</span>
            </div>
            <ul className="zone-list">
              {refs.map((ref) => {
                const d = byKey.get(keyOf(ref));
                return (
                  <li key={keyOf(ref)}>
                    <span className="zone-name">
                      {d ? areaName(d) : String(ref.area)}
                      <small>{d ? levels(d) : ""}</small>
                    </span>
                    {(["forced", "quests", "excluded"] as const)
                      .filter((o) => o !== state)
                      .map((o) => (
                        <button key={o} className="icon" title={LABELS[o]} onClick={() => put(ref, o)}>
                          {ICONS[o]}
                        </button>
                      ))}
                    <button className="icon" title={t("Retirer")} onClick={() => put(ref, "")}>
                      −
                    </button>
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </div>
    </section>
  );
}
