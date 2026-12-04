//! What a finished guide does that its score does not see.
//!
//! The simulator charges a stop where it happens, so a giver walked past twice, a quest accepted
//! on the way and handed in hours later, or a zone entered only to accept something all read as
//! nearly free. In the game they are trips. These rules find those shapes after the fact and say
//! what they cost, so a bad guide is caught instead of read.

use super::Planner;
use super::state::{Kind, Stop, fmt_time};
use crate::world::Pos;
use std::collections::{HashMap, HashSet};

/// Yards within which the character stood close enough to have done it then.
const NEAR: f64 = 150.0;
/// Seconds under which a zone visit did nothing there.
const GLANCE: f64 = 120.0;

/// One step of a simulated route, in the terms the rules need.
pub(crate) struct Step {
    pub(crate) kind: Kind,
    /// Quest index for quest stops, `u32::MAX` for the others.
    pub(crate) quest: u32,
    pub(crate) name: String,
    pub(crate) pos: Pos,
    pub(crate) zone: i64,
    /// Seconds of play before the step.
    pub(crate) time: f64,
}

/// A shape in a route worth a second look: the rule, what it costs, and the line to show.
#[derive(Debug)]
pub(crate) struct Complaint {
    pub(crate) rule: &'static str,
    pub(crate) seconds: f64,
    pub(crate) text: String,
}

impl std::fmt::Display for Complaint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "guide check {} ({}): {}",
            self.rule,
            fmt_time(self.seconds),
            self.text
        )
    }
}

impl Planner<'_> {
    /// What the guide built from `route` gets wrong that its total time does not show, worst first.
    pub(crate) fn complaints(&self, route: &[Stop]) -> Vec<Complaint> {
        let Some(run) = self.run(route) else {
            return Vec::new();
        };
        let places = self.places();
        // A run stops at the target level, so it has fewer states than the route has stops: the
        // checks are for the stops the guide's player actually walks.
        let steps = (route.iter().zip(&run.states))
            .map(|(&stop, state)| {
                let quest = if stop.is_quest() { stop.index } else { u32::MAX };
                Step {
                    kind: stop.kind,
                    quest,
                    name: if stop.is_quest() {
                        self.model.quests[stop.index as usize].name.clone()
                    } else {
                        String::new()
                    },
                    pos: places.pos(state, stop),
                    zone: state.zone,
                    time: state.time,
                }
            })
            .collect::<Vec<_>>();
        review(&steps)
    }
}

impl Planner<'_> {
    /// The lines to show for the guide built from `route`: the worst few of each rule, then how
    /// many more that rule found, so a long list stays readable.
    pub(crate) fn complaint_notes(&self, route: &[Stop], most: usize) -> Vec<String> {
        let found = self.complaints(route);
        let mut shown: Vec<&Complaint> = Vec::new();
        let mut more: Vec<(&'static str, usize)> = Vec::new();
        let mut rules: Vec<&'static str> = Vec::new();
        for complaint in &found {
            if !rules.contains(&complaint.rule) {
                rules.push(complaint.rule);
            }
        }
        for rule in rules {
            let of_rule: Vec<&Complaint> = found.iter().filter(|c| c.rule == rule).collect();
            shown.extend(of_rule.iter().take(most).copied());
            if of_rule.len() > most {
                more.push((rule, of_rule.len() - most));
            }
        }
        shown.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
        let mut out: Vec<String> = shown.iter().map(ToString::to_string).collect();
        for (rule, count) in more {
            out.push(format!("guide check {rule}: {count} more of the same, less costly"));
        }
        out
    }
}

/// Every hazard in `steps`, worst first.
pub(crate) fn review(steps: &[Step]) -> Vec<Complaint> {
    let windows = windows(steps);
    let mut out = Vec::new();
    out.extend(objective_before_accept(steps));
    out.extend(turn_in_deferred(steps, &ready(steps)));
    out.extend(visit_that_only_accepts(steps, &windows));
    out.extend(pass_through(steps, &windows));
    out.extend(back_and_forth(steps, &windows));
    out.extend(hearth_that_turns_in_nothing(steps, &windows));
    out.sort_by(|a, b| b.seconds.total_cmp(&a.seconds));
    out
}

/// A stop-by-stop span in one zone: `steps[start..=end]` all stand in `zone`.
fn windows(steps: &[Step]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        match out.last_mut() {
            Some(last) if steps[last.0].zone == step.zone => last.1 = k,
            _ => out.push((k, k)),
        }
    }
    out
}

fn near(a: &Pos, b: &Pos) -> bool {
    a.continent == b.continent && (a.x - b.x).hypot(a.y - b.y) <= NEAR
}

fn is_objective(kind: Kind) -> bool {
    matches!(kind, Kind::Objective(_))
}

fn is_quest(kind: Kind) -> bool {
    matches!(kind, Kind::Accept | Kind::Objective(_) | Kind::TurnIn)
}

/// An objective worked on before the quest was accepted: nothing can credit it there.
fn objective_before_accept(steps: &[Step]) -> Vec<Complaint> {
    let mut accepted: HashMap<u32, usize> = HashMap::new();
    for (k, step) in steps.iter().enumerate() {
        if matches!(step.kind, Kind::Accept) {
            accepted.entry(step.quest).or_insert(k);
        }
    }
    let mut reported: HashSet<u32> = HashSet::new();
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        let Some(&at) = accepted.get(&step.quest) else {
            continue;
        };
        if !is_objective(step.kind) || k >= at || !reported.insert(step.quest) {
            continue;
        }
        out.push(Complaint {
            rule: "objective-before-accept",
            seconds: steps[at].time - step.time,
            text: format!(
                "{} (quest {}) is worked on at step {}, {} before it is accepted at step {}",
                step.name,
                step.quest,
                k + 1,
                fmt_time(steps[at].time - step.time),
                at + 1
            ),
        });
    }
    out
}

/// The step after which each quest could have been handed in: its accept, or its last objective
/// when that comes later. A turn-in before it was not possible, so it is no complaint.
fn ready(steps: &[Step]) -> HashMap<u32, usize> {
    let mut out: HashMap<u32, usize> = HashMap::new();
    for (k, step) in steps.iter().enumerate() {
        match step.kind {
            Kind::Accept | Kind::Objective(_) => {
                let at = out.entry(step.quest).or_insert(k);
                *at = (*at).max(k);
            }
            _ => {}
        }
    }
    out
}

/// A turn-in done long after the route stood at its giver able to hand it in.
fn turn_in_deferred(steps: &[Step], ready: &HashMap<u32, usize>) -> Vec<Complaint> {
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        if !matches!(step.kind, Kind::TurnIn) {
            continue;
        }
        let ready = ready.get(&step.quest).copied().unwrap_or(k);
        let Some(j) = steps[..k].iter().enumerate().position(|(j, s)| {
            j > ready && is_quest(s.kind) && s.quest != step.quest && s.zone == step.zone && near(&s.pos, &step.pos)
        }) else {
            continue;
        };
        let seconds = step.time - steps[j].time;
        if seconds < GLANCE {
            continue;
        }
        out.push(Complaint {
            rule: "turn-in-deferred",
            seconds,
            text: format!(
                "{} (quest {}) is handed in at step {}, {} after standing at its giver at step {}",
                step.name,
                step.quest,
                k + 1,
                fmt_time(seconds),
                j + 1
            ),
        });
    }
    out
}

/// A visit outside the start where the only quest work is accepting: the objectives wait for a
/// later visit that has to be paid for twice.
fn visit_that_only_accepts(steps: &[Step], windows: &[(usize, usize)]) -> Vec<Complaint> {
    let mut out = Vec::new();
    for (n, &(start, end)) in windows.iter().enumerate() {
        let visit = &steps[start..=end];
        let accepts: Vec<&Step> = visit.iter().filter(|s| matches!(s.kind, Kind::Accept)).collect();
        if accepts.is_empty()
            || visit.iter().any(|s| matches!(s.kind, Kind::TurnIn))
            || !visit
                .iter()
                .filter(|s| is_quest(s.kind))
                .all(|s| matches!(s.kind, Kind::Accept))
        {
            continue;
        }
        // A visit worth its name: the zone is left and comes back for the rest.
        let returns = windows[n + 1..]
            .iter()
            .any(|&(s, _)| steps[s].zone == steps[start].zone);
        if !returns {
            continue;
        }
        let arrived = windows
            .get(n.wrapping_sub(1))
            .map_or(visit[0].time, |&(_, e)| steps[e].time);
        let names: Vec<&str> = accepts.iter().map(|s| s.name.as_str()).collect();
        out.push(Complaint {
            rule: "visit-only-to-accept",
            seconds: steps[end].time - arrived,
            text: format!(
                "the visit at steps {}-{} only takes {} and leaves, the rest is done on a later visit",
                start + 1,
                end + 1,
                names.join(", ")
            ),
        });
    }
    out
}

/// A zone entered and left within two minutes, turning nothing in.
fn pass_through(steps: &[Step], windows: &[(usize, usize)]) -> Vec<Complaint> {
    let mut out = Vec::new();
    for &(start, end) in windows {
        let seconds = steps[end].time - steps[start].time;
        if start == 0
            || end == start
            || seconds > GLANCE
            || steps[start..=end].iter().any(|s| matches!(s.kind, Kind::TurnIn))
        {
            continue;
        }
        out.push(Complaint {
            rule: "pass-through",
            seconds,
            text: format!(
                "the route crosses steps {}-{} in under two minutes to reach somewhere else",
                start + 1,
                end + 1
            ),
        });
    }
    out
}

/// Out to a zone and back within one step of the way: two crossings of the same border.
fn back_and_forth(steps: &[Step], windows: &[(usize, usize)]) -> Vec<Complaint> {
    let mut out = Vec::new();
    for pair in windows.windows(3) {
        let (a, b, c) = (pair[0], pair[1], pair[2]);
        if steps[a.0].zone != steps[c.0].zone || steps[a.0].zone == steps[b.0].zone {
            continue;
        }
        out.push(Complaint {
            rule: "back-and-forth",
            seconds: steps[c.0].time - steps[a.1].time,
            text: format!(
                "steps {}-{} are out to another zone and back, {} away",
                a.0 + 1,
                c.1 + 1,
                fmt_time(steps[c.0].time - steps[a.1].time)
            ),
        });
    }
    out
}

/// A hearthstone spent on a visit that turns nothing in.
fn hearth_that_turns_in_nothing(steps: &[Step], windows: &[(usize, usize)]) -> Vec<Complaint> {
    let mut out = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        if !matches!(step.kind, Kind::Hearth) {
            continue;
        }
        let next = k + 1;
        let Some(&(start, end)) = windows.iter().find(|&&(s, e)| (s..=e).contains(&next)) else {
            continue;
        };
        if steps[start..=end].iter().any(|s| matches!(s.kind, Kind::TurnIn)) {
            continue;
        }
        out.push(Complaint {
            rule: "hearth-to-nothing",
            seconds: steps[end].time - step.time,
            text: format!(
                "the hearthstone at step {} goes to a visit (steps {}-{}) that turns nothing in",
                k + 1,
                start + 1,
                end + 1
            ),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Pos {
        Pos {
            continent: 0,
            x,
            y,
            zone: 0,
            z: None,
        }
    }

    fn step(kind: Kind, quest: u32, x: f64, y: f64, zone: i64, time: f64) -> Step {
        Step {
            kind,
            quest,
            name: format!("Quest {quest}"),
            pos: at(x, y),
            zone,
            time,
        }
    }

    #[test]
    fn an_objective_before_its_accept_is_reported() {
        let steps = [
            step(Kind::Objective(0), 7, 10.0, 10.0, 1, 0.0),
            step(Kind::Accept, 7, 900.0, 900.0, 2, 600.0),
            step(Kind::TurnIn, 7, 900.0, 900.0, 2, 700.0),
        ];
        let found = review(&steps);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].rule, "objective-before-accept");
        assert_eq!(found[0].seconds, 600.0);
    }

    #[test]
    fn a_turn_in_walked_past_is_reported() {
        let steps = [
            step(Kind::Accept, 2, 100.0, 100.0, 1, 0.0),
            step(Kind::Accept, 1, 160.0, 100.0, 1, 900.0),
            step(Kind::TurnIn, 2, 100.0, 100.0, 1, 1800.0),
        ];
        let found = review(&steps);
        let found: Vec<&Complaint> = found
            .iter()
            .filter(|c| c.rule == "turn-in-deferred")
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].seconds, 900.0, "60 yd away, fifteen minutes before");
    }

    #[test]
    fn a_visit_that_only_accepts_is_reported() {
        let steps = [
            step(Kind::Accept, 1, 100.0, 100.0, 1, 0.0),
            step(Kind::TurnIn, 1, 100.0, 100.0, 1, 100.0),
            step(Kind::Accept, 2, 110.0, 100.0, 2, 600.0),
            step(Kind::Accept, 3, 120.0, 100.0, 2, 660.0),
            step(Kind::Objective(0), 2, 500.0, 100.0, 1, 900.0),
            step(Kind::TurnIn, 2, 110.0, 100.0, 2, 1200.0),
        ];
        let found = review(&steps);
        let found: Vec<&Complaint> = found
            .iter()
            .filter(|c| c.rule == "visit-only-to-accept")
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1, "the visit to zone 2 only accepts");
        assert_eq!(found[0].seconds, 560.0, "from leaving the start to leaving zone 2");
    }

    #[test]
    fn out_to_a_zone_and_back_is_reported() {
        let steps = [
            step(Kind::Accept, 1, 100.0, 100.0, 1, 0.0),
            step(Kind::Accept, 2, 900.0, 100.0, 2, 300.0),
            step(Kind::Accept, 3, 100.0, 100.0, 1, 420.0),
        ];
        let found = review(&steps);
        let found: Vec<&Complaint> = found.iter().filter(|c| c.rule == "back-and-forth").collect::<Vec<_>>();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].seconds, 420.0, "the whole excursion and back");
    }

    #[test]
    fn a_hearthstone_that_turns_nothing_in_is_reported() {
        let steps = [
            step(Kind::Accept, 1, 100.0, 100.0, 1, 0.0),
            step(Kind::Hearth, u32::MAX, 100.0, 100.0, 1, 100.0),
            step(Kind::Accept, 2, 120.0, 100.0, 2, 200.0),
            step(Kind::Accept, 3, 130.0, 100.0, 2, 240.0),
        ];
        let found = review(&steps);
        let found: Vec<&Complaint> = found
            .iter()
            .filter(|c| c.rule == "hearth-to-nothing")
            .collect::<Vec<_>>();
        assert_eq!(found.len(), 1);
    }
}
