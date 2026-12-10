//! Dungeons: entrances, the areas inside, and what lives there.

use super::types::{Dungeon, DungeonDef, EntityKind, Loc, Quest};
use crate::faction::Faction;
use crate::world::World;
use crate::xp;
use anyhow::Result;
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

/// A dungeon of the database: area, name, other areas inside, entrance (zone, x, y), expansion.
type DungeonRow = (
    i64,
    String,
    Option<String>,
    Option<i64>,
    Option<f64>,
    Option<f64>,
    Option<i64>,
);

/// Reachable 5-man dungeons, and which entities live inside each.
#[expect(
    clippy::type_complexity,
    reason = "private loader whose parts are destructured by its only caller"
)]
pub(super) fn load_dungeons(
    conn: &Connection,
    world: &World,
    faction: Faction,
    defs: &[DungeonDef],
    reachable: &HashSet<i64>,
) -> Result<(Vec<Dungeon>, HashMap<i64, usize>, HashMap<(EntityKind, i64), usize>)> {
    let mut rows: Vec<DungeonRow> = {
        let mut stmt = conn.prepare(
            "SELECT d.area, d.name, d.alt_areas, d.entrance_zone, d.entrance_x, d.entrance_y, m.ExpansionID
             FROM dungeon d
             JOIN client_areatable a ON a.ID = d.area
             JOIN client_map m ON m.InstanceType = 1 AND (m.ID = a.ContinentID OR m.AreaTableID = d.area)
             GROUP BY d.area",
        )?;
        stmt.query_map([], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?
    };
    for def in defs {
        if !rows.iter().any(|r| r.0 == def.area) {
            rows.push((
                def.area,
                def.name.clone().unwrap_or_default(),
                None,
                None,
                None,
                None,
                None,
            ));
        }
    }
    let own = faction_entrances(conn, faction)?;
    let mut dungeons = Vec::new();
    let mut by_area = HashMap::new();
    let mut by_wing: HashMap<(i64, i64), usize> = HashMap::new();
    for (area, name, alt, zone, x, y, expansion) in rows {
        // A dungeon the game splits into separate instances (Scarlet Monastery) makes one dungeon
        // per wing, from its defs: each is run in its own level range.
        let wings: Vec<DungeonDef> = (defs.iter())
            .filter(|d| d.area == area && d.wing.is_some())
            .cloned()
            .collect();
        let builds = if wings.is_empty() {
            vec![defs.iter().find(|d| d.area == area).cloned().unwrap_or_default()]
        } else {
            wings
        };
        for def in builds {
            // The settings' entrance first, then the one of the character's faction (a dungeon
            // with a door for each side), then the one every faction uses.
            let entrance = def
                .entrance
                .map(|e| (e.zone, e.x, e.y))
                .or_else(|| own.get(&area).copied())
                .or(match (zone, x, y) {
                    (Some(z), Some(x), Some(y)) => Some((z, x, y)),
                    _ => None,
                });
            let Some((ez, ex, ey)) = entrance else { continue };
            let Some(pos) = world.to_world(ez, ex, ey) else {
                continue;
            };
            if !reachable.contains(&pos.continent) {
                continue;
            }
            let index = dungeons.len();
            // The first wing of an area stands for the area: what no sub-map places (its zone, the
            // app's list of dungeons) goes there.
            by_area.entry(area).or_insert(index);
            if let Some(wing) = def.wing {
                by_wing.insert((area, wing), index);
            } else {
                let alt: Vec<i64> = alt
                    .clone()
                    .and_then(|a| serde_json::from_str(&a).ok())
                    .unwrap_or_default();
                for a in alt {
                    by_area.insert(a, index);
                }
            }
            let name = def.name.clone().unwrap_or_else(|| name.clone());
            dungeons.push(Dungeon {
                area,
                wing: def.wing,
                entrance: Loc {
                    pos,
                    zone: ez,
                    kind: EntityKind::Dungeon,
                    id: area,
                    name: name.clone(),
                    inside: None,
                    floor: None,
                },
                name,
                min_level: 0,
                max_level: 0,
                minutes: def.minutes.unwrap_or(0.0),
                kills: def.kills.unwrap_or(0.0),
                mob_level: 0,
                content: expansion.map_or_else(|| xp::content_at(pos.continent, ez), |e| e.max(0) as usize),
                needed: false,
                quests: def.quests.clone(),
            });
        }
    }
    let mut inside = HashMap::new();
    let places = crate::memo::rows(conn, "places of spawns", 0, || {
        let mut stmt = conn.prepare("SELECT DISTINCT entity_type, entity_id, zone_id FROM m_spawn")?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    })?;
    for (t, id, zone) in places.iter() {
        let (id, zone) = (*id, *zone);
        if let (Some(&d), Some(kind)) = (by_area.get(&zone), EntityKind::parse(t)) {
            inside.insert((kind, id), d);
        }
    }
    // Bosses no source places but filed under the dungeon (Forever's: The Baron, Ruins of Lordaeron).
    let mut stmt = conn.prepare(
        "SELECT id, zone_id FROM m_npc n WHERE zone_id IS NOT NULL
           AND NOT EXISTS (SELECT 1 FROM m_spawn s WHERE s.entity_type = 'npc' AND s.entity_id = n.id)",
    )?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (id, zone) = row?;
        if let Some(&d) = by_area.get(&zone) {
            inside.entry((EntityKind::Npc, id)).or_insert(d);
        }
    }
    // A wing of a dungeon the game splits into instances: the sub-map a creature or object stands
    // on (`dungeon_spawn`) says which wing it belongs to, and that beats its area's first wing.
    let has_spawns: bool = conn.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'dungeon_spawn'",
        [],
        |r| r.get(0),
    )?;
    if !by_wing.is_empty() && has_spawns {
        let mut stmt = conn.prepare("SELECT entity_type, entity_id, area, ui_map FROM dungeon_spawn")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        })?;
        for row in rows {
            let (t, id, area, ui_map) = row?;
            if let (Some(kind), Some(&d)) = (EntityKind::parse(&t), by_wing.get(&(area, ui_map))) {
                inside.insert((kind, id), d);
            }
        }
    }
    Ok((dungeons, by_area, inside))
}

/// The entrances of a faction's own (zone, x, y) by dungeon area: dungeons with a door for each
/// side (`dungeon_entrance`, from the data overrides). An old database has no such table.
pub(super) fn faction_entrances(conn: &Connection, faction: Faction) -> Result<HashMap<i64, (i64, f64, f64)>> {
    let has_table: bool = conn.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'dungeon_entrance'",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(HashMap::new());
    }
    let mut stmt =
        conn.prepare("SELECT area, zone, x, y FROM dungeon_entrance WHERE faction = ?1 ORDER BY source DESC")?;
    let rows = stmt.query_map([faction.letter()], |r| {
        Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?)))
    })?;
    let mut entrances = HashMap::new();
    for row in rows {
        let (area, at) = row?;
        entrances.insert(area, at);
    }
    Ok(entrances)
}

/// What a dungeon is keyed by: its area, and the sub-map of the area when the game splits it into
/// instances (Scarlet Monastery's four wings), none for the whole area.
pub type DungeonKey = (i64, Option<i64>);

/// A dungeon's level, the range the game's Dungeon Finder allows for it, and its share of its area.
#[derive(Debug, Clone, Copy)]
pub struct DungeonLevel {
    /// The level of its monsters: the middle of the game's range when set (`DungeonDef::levels`),
    /// else the median level of its quests.
    pub mob: i64,
    /// The range a character may queue for it in, when known (`DungeonDef::finder`).
    pub finder: Option<(i64, i64)>,
    /// Its share of its area's spawns (1 for a whole area): the wing of a dungeon the game splits
    /// into instances is that fraction of it, so its run and its kills are that fraction of it.
    pub share: f64,
}

/// The level of each dungeon (AreaTable ID): the middle of the game's range when set
/// (`DungeonDef::levels`), else the median level of its quests: those filed under it, else those
/// with an objective that lives only inside it. The app shows it and the planner runs the dungeon from it
/// (`Params::dungeon_from`, `Params::dungeon_to`). It carries the range the game's Dungeon Finder
/// allows too, which the planner never runs outside, and a wing's share of its area.
pub fn dungeon_levels(conn: &Connection, defs: &[DungeonDef]) -> Result<HashMap<DungeonKey, DungeonLevel>> {
    let filed: HashMap<i64, i64> = HashMap::clone(filed_levels(conn)?.as_ref());
    let mut out: HashMap<DungeonKey, DungeonLevel> = (filed.iter())
        .map(|(&area, &mob)| {
            (
                (area, None),
                DungeonLevel {
                    mob,
                    finder: None,
                    share: 1.0,
                },
            )
        })
        .collect();
    for def in defs {
        let finder = (def.finder).map(|[from, to]| (from.min(to), from.max(to)));
        let area = (filed.get(&def.area).copied()).or_else(|| def.levels.map(|[low, high]| (low + high + 1) / 2));
        // A wing is priced by the share of its area's spawns that stand in it.
        let share = match def.wing {
            Some(wing) => spawn_share(conn, def.area, wing)?,
            None => 1.0,
        };
        match (def.levels, area) {
            (Some([low, high]), _) => {
                out.insert(
                    (def.area, def.wing),
                    DungeonLevel {
                        mob: (low + high + 1) / 2,
                        finder,
                        share,
                    },
                );
            }
            (None, Some(mob)) => {
                let level = out
                    .entry((def.area, def.wing))
                    .or_insert(DungeonLevel { mob, finder, share });
                level.finder = finder;
            }
            (None, None) => {}
        }
    }
    Ok(out)
}

/// The share of `area`'s spawns that stand on the sub-map `wing`.
fn spawn_share(conn: &Connection, area: i64, wing: i64) -> Result<f64> {
    let has_table: bool = conn.query_row(
        "SELECT count(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'dungeon_spawn'",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(1.0);
    }
    let (mine, total): (i64, i64) = conn.query_row(
        "SELECT count(*) FILTER (WHERE ui_map = ?2), count(*) FROM dungeon_spawn WHERE area = ?1",
        [area, wing],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(if total == 0 { 1.0 } else { mine as f64 / total as f64 })
}

/// The median level of the quests filed under, or done only inside, each dungeon: the same at
/// every plan with the same database, so kept (the query takes a third of a second).
fn filed_levels(conn: &Connection) -> Result<std::sync::Arc<HashMap<i64, i64>>> {
    crate::memo::rows(conn, "filed levels", 0, || read_filed_levels(conn))
}

fn read_filed_levels(conn: &Connection) -> Result<HashMap<i64, i64>> {
    let mut stmt = conn.prepare(
        "WITH inside(dungeon, zone) AS (
           SELECT area, area FROM dungeon
           UNION SELECT d.area, j.value FROM dungeon d, json_each(coalesce(d.alt_areas, '[]')) j),
         -- What lives only in one dungeon (nowhere outside it).
         -- Only the creatures and objects with a spawn in a dungeon are looked at.
         within(dungeon, entity_type, entity_id) AS (
           SELECT min(i.dungeon), s.entity_type, s.entity_id
           FROM (SELECT DISTINCT entity_type, entity_id FROM m_spawn WHERE zone_id IN (SELECT zone FROM inside)) e
           JOIN m_spawn s ON s.entity_type = e.entity_type AND s.entity_id = e.entity_id
           LEFT JOIN inside i ON i.zone = s.zone_id
           GROUP BY s.entity_type, s.entity_id HAVING count(i.dungeon) = count(*) AND min(i.dungeon) = max(i.dungeon)),
         filed(dungeon, id, level) AS (
           SELECT i.dungeon, q.id, q.level FROM inside i JOIN m_quest q ON q.zone_or_sort = i.zone
           WHERE q.status = 'available' AND q.level > 0),
         done_inside(dungeon, id, level) AS (
           SELECT w.dungeon, q.id, q.level FROM m_quest_objective o JOIN m_quest q ON q.id = o.quest_id
           JOIN within w ON w.entity_type = CASE o.type WHEN 'object' THEN 'object' ELSE 'npc' END AND w.entity_id = o.target_id
           WHERE q.status = 'available' AND q.level > 0 AND o.type != 'item'
           UNION SELECT w.dungeon, q.id, q.level FROM m_quest_objective o JOIN m_quest q ON q.id = o.quest_id
           JOIN m_item_source i ON i.item_id = o.target_id AND i.from_type IN ('npc', 'object')
           JOIN within w ON w.entity_type = i.from_type AND w.entity_id = i.from_id
           WHERE q.status = 'available' AND q.level > 0 AND o.type = 'item')
         SELECT dungeon, level FROM filed
         UNION ALL SELECT dungeon, level FROM done_inside WHERE dungeon NOT IN (SELECT dungeon FROM filed)",
    )?;
    let mut levels: HashMap<i64, Vec<i64>> = HashMap::new();
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)))? {
        let (dungeon, level) = row?;
        levels.entry(dungeon).or_default().push(level);
    }
    Ok((levels.into_iter())
        .map(|(dungeon, mut l)| {
            l.sort_unstable();
            (dungeon, l[l.len() / 2])
        })
        .collect())
}

/// Each dungeon's level (`dungeon_levels`, else its planned quests' median) and the window it is
/// run in (`window` around it, within the game's levels up to `max_level`; empty when the window
/// leaves none), with the default run time and kills. A dungeon without quests is not planned,
/// unless the player forced it (`forced`, by area and wing) and its level is known: it is run for its
/// monsters (Shadowfang Keep has no quest for an Alliance priest, GitHub #131).
pub(super) fn set_dungeon_levels(
    dungeons: &mut [Dungeon],
    quests: &[Quest],
    levels: &HashMap<DungeonKey, DungeonLevel>,
    forced: impl Fn(i64, Option<i64>) -> bool,
    window: (i64, i64),
    max_level: i64,
) {
    for (d, dungeon) in dungeons.iter_mut().enumerate() {
        let mut own: Vec<i64> = (quests.iter()).filter(|q| q.in_dungeon(d)).map(|q| q.level).collect();
        own.sort_unstable();
        // A wing of a dungeon the game splits into instances carries its own numbers.
        let known = levels.get(&(dungeon.area, dungeon.wing)).copied();
        let mob = known.map(|known| known.mob).or_else(|| own.get(own.len() / 2).copied());
        let Some(mob_level) = mob else {
            dungeon.min_level = i64::MAX;
            continue;
        };
        let finder = known.and_then(|known| known.finder);
        // Its run and its kills are its share of the area's: a wing is not the whole of it.
        let share = known.map_or(1.0, |known| known.share);
        dungeon.mob_level = mob_level;
        // The game's Dungeon Finder refuses a character below or above its own range, so the guide
        // does not run the dungeon there either.
        let (mut low, mut high) = (mob_level + window.0, mob_level + window.1);
        if let Some((from, to)) = finder {
            low = low.max(from);
            high = high.min(to);
            if low > high {
                low = from;
                high = to;
            }
        }
        if own.is_empty() && !forced(dungeon.area, dungeon.wing) {
            // Not planned, but its levels are known when a request forces it (`check_dungeon_levels`).
            dungeon.min_level = i64::MAX;
            dungeon.max_level = high.min(max_level);
            continue;
        }
        // A window above the game's levels is run at its highest one (a level-60 dungeon at 60 when
        // dungeons are run above their monsters' level).
        dungeon.min_level = low.clamp(1, max_level);
        dungeon.max_level = high.min(max_level);
        if dungeon.minutes == 0.0 {
            dungeon.minutes = ((40.0 + dungeon.mob_level as f64).clamp(50.0, 120.0) * share).max(5.0);
        }
        if dungeon.kills == 0.0 {
            dungeon.kills = ((60.0 + 2.0 * dungeon.mob_level as f64) * share).max(1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Pos;

    fn dungeon(area: i64) -> Dungeon {
        Dungeon {
            area,
            wing: None,
            name: format!("Dungeon {area}"),
            entrance: Loc {
                pos: Pos {
                    continent: 0,
                    x: 0.0,
                    y: 0.0,
                    zone: 0,
                    z: None,
                },
                zone: 0,
                kind: EntityKind::Dungeon,
                id: area,
                name: String::new(),
                inside: None,
                floor: None,
            },
            min_level: 0,
            max_level: 0,
            minutes: 0.0,
            kills: 0.0,
            mob_level: 0,
            content: 0,
            needed: false,
            quests: Vec::new(),
        }
    }

    /// A dungeon's level with no dungeon finder range known, the whole of its area.
    fn level(mob: i64) -> DungeonLevel {
        DungeonLevel {
            mob,
            finder: None,
            share: 1.0,
        }
    }

    /// The game's dungeon finder has its own range and a character cannot queue outside it, so the
    /// guide does not run a dungeon there either, whichever progression profile set the window.
    #[test]
    fn a_run_is_never_planned_outside_the_finders_levels() {
        let mut dungeons = vec![dungeon(719)];
        let finder = DungeonLevel {
            mob: 24,
            finder: Some((24, 32)),
            share: 1.0,
        };
        let levels = HashMap::from([((719, None), finder)]);
        set_dungeon_levels(&mut dungeons, &[], &levels, |_, _| true, (-3, 3), 60);
        assert_eq!(
            (dungeons[0].min_level, dungeons[0].max_level),
            (24, 27),
            "the finder's floor wins over the window"
        );
        set_dungeon_levels(&mut dungeons, &[], &levels, |_, _| true, (-5, 2), 60);
        assert_eq!((dungeons[0].min_level, dungeons[0].max_level), (24, 26), "risky");
    }

    /// A dungeon without quests for the character is left out, unless the player forced it: it is
    /// run for its monsters, in the window around their level (GitHub #131).
    #[test]
    fn a_forced_dungeon_without_quests_gets_its_levels() {
        let mut dungeons = vec![dungeon(209), dungeon(717)];
        let levels = HashMap::from([((209, None), level(26)), ((717, None), level(26))]);
        set_dungeon_levels(&mut dungeons, &[], &levels, |area, _| area == 209, (-3, 3), 60);
        assert_eq!((dungeons[0].min_level, dungeons[0].max_level), (23, 29), "forced");
        assert!(dungeons[0].minutes > 0.0 && dungeons[0].kills > 0.0);
        assert_eq!(dungeons[1].min_level, i64::MAX, "not forced: not planned");
        assert_eq!(dungeons[1].max_level, 29, "its levels known for a request forcing it");
    }

    /// A wing of a dungeon the game splits into instances is a fraction of its area: its run and its
    /// kills are that fraction of the area's, or every wing would cost what the whole area costs.
    #[test]
    fn a_wing_costs_its_share_of_its_area() {
        let mut dungeons = vec![dungeon(796), dungeon(796)];
        dungeons[0].wing = Some(302);
        dungeons[1].wing = Some(303);
        let wing = |share: f64| DungeonLevel {
            mob: 34,
            finder: None,
            share,
        };
        let levels = HashMap::from([((796, Some(302)), wing(0.277)), ((796, Some(303)), wing(0.25))]);
        set_dungeon_levels(&mut dungeons, &[], &levels, |_, _| true, (-3, 3), 60);
        assert!(
            (dungeons[0].minutes - 74.0 * 0.277).abs() < 0.5,
            "the Graveyard's run is its share of the monastery's: {}",
            dungeons[0].minutes
        );
        assert!(
            (dungeons[0].kills - 128.0 * 0.277).abs() < 0.5,
            "and its kills: {}",
            dungeons[0].kills
        );
        assert!(
            dungeons[1].minutes < dungeons[0].minutes,
            "the smaller wing is the shorter run"
        );
    }

    /// Each faction gets its own door of a dungeon; a dungeon without one for a faction, and a
    /// database from before the table, give nothing (the shared entrance is used).
    #[test]
    fn a_faction_takes_its_own_door_of_a_dungeon() {
        let conn = Connection::open_in_memory().unwrap();
        assert!(
            faction_entrances(&conn, Faction::Alliance).unwrap().is_empty(),
            "no table"
        );
        conn.execute_batch(
            "CREATE TABLE dungeon_entrance (area, faction, zone, x, y, source);
             INSERT INTO dungeon_entrance VALUES (7, 'A', 36, 14.7, 63.0, 'manual'),
                                                 (7, 'H', 36, 8.46, 59.21, 'manual'),
                                                 (8, 'H', 17, 50.0, 50.0, 'manual');",
        )
        .unwrap();
        let alliance = faction_entrances(&conn, Faction::Alliance).unwrap();
        let horde = faction_entrances(&conn, Faction::Horde).unwrap();
        assert_eq!(alliance.get(&7), Some(&(36, 14.7, 63.0)));
        assert_eq!(horde.get(&7), Some(&(36, 8.46, 59.21)));
        assert_eq!(alliance.get(&8), None, "no door for the Alliance: the shared one");
        assert_eq!(horde.get(&8), Some(&(17, 50.0, 50.0)));
    }
}
