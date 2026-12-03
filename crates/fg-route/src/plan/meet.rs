//! Where a group meets: the stop among the route's first ones that is cheapest for the whole
//! group to walk to. The route costs only the planned character's own trips, so what a mate walks
//! to its first stop is time nobody counted: the guide assumed they were already together.

use super::Planner;
use super::state::Stop;
use crate::world::Pos;

/// How many of the route's first stops are looked at. Far enough that a group in another zone
/// finds a stop on its way, near enough that the meeting stays the start of the guide.
const MEET_STOPS: usize = 8;

/// A player of the guide: who it is and where it stands when the guide starts.
pub struct Player {
    pub name: String,
    pub level: i64,
    pub pos: Pos,
    pub zone: i64,
}

/// The place a group meets, and what each player's trip there costs.
pub struct Meeting {
    /// Where it is in the route (0-based).
    pub stop: usize,
    /// What the stop is called.
    pub place: String,
    /// The trip of each player, in the order the members were given.
    pub each: Vec<(String, f64)>,
}

impl Planner<'_> {
    /// The stop whose longest trip is the shortest: the cheapest place for the group to meet
    /// before following the guide. None without a group, or when a member's position is unknown
    /// (the guide cannot say what a walk from nowhere costs).
    pub(crate) fn meeting(&self, route: &[Stop], members: &[Player]) -> Option<Meeting> {
        if members.len() < 2 {
            return None;
        }
        let sim = self.sim();
        let states: Vec<_> = (members.iter())
            .map(|m| {
                let mut s = sim.initial_state();
                s.level = m.level.max(1);
                s.pos = m.pos;
                s.zone = m.zone;
                s
            })
            .collect();
        let mut best: Option<(f64, usize)> = None;
        for (k, &stop) in route.iter().take(MEET_STOPS).enumerate() {
            let target = self.places().pos(&states[0], stop);
            let longest = (states.iter())
                .map(|s| self.trips().fastest(s, &target).0)
                .fold(0.0, f64::max);
            if !longest.is_finite() {
                continue;
            }
            if best.is_none_or(|(best, _)| longest < best) {
                best = Some((longest, k));
            }
        }
        let (_, stop) = best?;
        let target = self.places().pos(&states[0], route[stop]);
        let each = (states.iter().zip(members))
            .map(|(s, m)| (m.name.clone(), self.trips().fastest(s, &target).0))
            .collect();
        Some(Meeting {
            stop,
            place: self.stop_place(route[stop]),
            each,
        })
    }

    /// What a stop is called in a note: the quest it is about, or what it is.
    fn stop_place(&self, stop: Stop) -> String {
        match self.model.quests.get(stop.index as usize) {
            Some(q) if stop.is_quest() => q.name.clone(),
            _ => format!("step {}", stop.index + 1),
        }
    }
}
