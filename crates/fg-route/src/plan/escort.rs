//! The last pass on a route: an escort is done in one go. Once the player takes one the escort
//! walks its way and the player goes with it: quests the search planned in between (another quest
//! taken, an objective done on the way) are not done during it in game.

use super::Planner;
use super::state::{Kind, Stop};

impl Planner<'_> {
    /// `route` with each escort taken and done before anything else: the stops of the other quests
    /// planned between taking it and its last objective are moved out of there, or the escort's own
    /// objectives are brought to just after taking it, whichever keeps the route shortest. Its
    /// turn-in may wait: the escort is over by then, and it is often where the player goes anyway.
    pub(crate) fn route_escorts(&self, route: Vec<Stop>) -> Vec<Stop> {
        let mut route = route;
        let mut escorts: Vec<u32> = Vec::new();
        for stop in &route {
            if stop.is_quest() && self.quest(stop.index).escort && !escorts.contains(&stop.index) {
                escorts.push(stop.index);
            }
        }
        for quest in escorts {
            let Some(taken) = route
                .iter()
                .position(|s| s.index == quest && matches!(s.kind, Kind::Accept))
            else {
                continue;
            };
            let Some(last) = (taken + 1..route.len())
                .rev()
                .find(|&k| route[k].index == quest && matches!(route[k].kind, Kind::Objective(_)))
            else {
                continue;
            };
            if (taken..=last).all(|k| route[k].index == quest) {
                continue;
            }
            let candidates = [
                Self::escort_outside(&route, quest, taken, last, true),
                Self::escort_outside(&route, quest, taken, last, false),
                Self::escort_beside(&route, quest, taken, last),
            ];
            if let Some((_, shortest)) = candidates
                .into_iter()
                .filter_map(|candidate| self.simulate(&candidate, None).map(|t| (t, candidate)))
                .min_by(|a, b| a.0.total_cmp(&b.0))
            {
                route = shortest;
            }
        }
        route
    }

    /// `route` with the stops of the other quests planned between taking the escort `quest` at
    /// `taken` and its last objective at `last` moved `after` the escort ends, or before it is
    /// taken: they are not done during the escort.
    fn escort_outside(route: &[Stop], quest: u32, taken: usize, last: usize, after: bool) -> Vec<Stop> {
        let inside = taken + 1..=last;
        let others: Vec<Stop> = inside
            .clone()
            .filter(|&k| route[k].index != quest)
            .map(|k| route[k])
            .collect();
        let mut moved = route.to_vec();
        for k in inside.rev() {
            if moved[k].index != quest {
                moved.remove(k);
            }
        }
        // Where the escorts' own steps now end, or where the escort is taken.
        let at = if after { last + 1 - others.len() } else { taken };
        for (n, stop) in others.into_iter().enumerate() {
            moved.insert(at + n, stop);
        }
        moved
    }

    /// `route` with the escort's own steps brought to just after taking it (`taken`): the stops of
    /// the other quests between them are left where they are, after the escort.
    fn escort_beside(route: &[Stop], quest: u32, taken: usize, last: usize) -> Vec<Stop> {
        let inside = taken + 1..=last;
        let own: Vec<Stop> = inside
            .clone()
            .filter(|&k| route[k].index == quest)
            .map(|k| route[k])
            .collect();
        let mut moved = route.to_vec();
        for k in inside.rev().filter(|&k| route[k].index == quest) {
            moved.remove(k);
        }
        for (n, stop) in own.into_iter().enumerate() {
            moved.insert(taken + 1 + n, stop);
        }
        moved
    }
}
