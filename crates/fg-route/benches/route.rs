//! What a generation costs and what it comes out with: one full plan per seed, through the same
//! entry point the app uses (`job::plan`), so a change to the planner shows in both its wall time
//! and the guide's total time.
//!
//! Greedy construction, which is the app's default and the only one measured: `regions` never
//! inserts a dungeon run (see `.scratch/BRANCHES.md`). `cargo bench -p fg-route --bench route`
//! plans three seeds to level 25; `<to_level> <seeds>` after `--` change that, `RACE` and `CLASS`
//! the character.

#![expect(clippy::unwrap_used, reason = "a bench that cannot load its data fails")]
use fg_route::job::{self, Overrides, PlanRequest};
use fg_route::params::Construction;
use fg_route::xp::Edition;
use rusqlite::Connection;
use std::path::PathBuf;
use std::time::Instant;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The Forever database, unpacked next to the packed one when missing or older.
fn database() -> Connection {
    let (path, packed) = (
        repo().join("data/forever.sqlite"),
        repo().join("data/forever.sqlite.zst"),
    );
    let modified = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if !path.exists() || modified(&packed) > modified(&path) {
        let data = zstd::decode_all(std::fs::File::open(&packed).unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
    }
    Connection::open(path).unwrap()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let to_level: i64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(25);
    let seeds: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(3);
    let race = std::env::var("RACE").unwrap_or_else(|_| "skyborne_horde".to_owned());
    let class = std::env::var("CLASS").unwrap_or_else(|_| "hunter".to_owned());

    let conn = database();
    let overrides = Overrides::load_edition(&repo().join("overrides"), Edition::Forever).unwrap();
    println!("{race} {class}, levels 1 to {to_level}, {seeds} seeds, greedy");
    let (mut totals, mut walls) = (Vec::new(), Vec::new());
    for k in 0..seeds {
        let mut request: PlanRequest = serde_json::from_value(serde_json::json!({
            "race": race, "class": class, "from_level": 1, "to_level": to_level,
            "required_class_quests": [], "start": {"level": 1}
        }))
        .unwrap();
        let mut params = overrides.params.clone();
        params.seed = params.seed.wrapping_add(k);
        params.construction = Construction::Greedy;
        let seed = params.seed;
        request.params = Some(params);

        let started = Instant::now();
        let outcome = job::plan(&conn, &overrides, &request, &|_| {}).unwrap();
        let wall = started.elapsed().as_secs_f64();
        let route = &outcome.route;
        println!(
            "seed {} {:>8}  {:5.1}s wall, {:3} steps, {:3} quests, {} dungeon runs",
            seed,
            fg_route::plan::fmt_time(route.total_time),
            wall,
            route.steps.len(),
            route.quests,
            route.breakdown.dungeon_runs
        );
        totals.push(route.total_time);
        walls.push(wall);
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    totals.sort_by(f64::total_cmp);
    walls.sort_by(f64::total_cmp);
    println!(
        "plan total: mean {}, median {}, best {}, worst {}",
        fg_route::plan::fmt_time(mean(&totals)),
        fg_route::plan::fmt_time(totals[totals.len() / 2]),
        fg_route::plan::fmt_time(totals[0]),
        fg_route::plan::fmt_time(totals[totals.len() - 1])
    );
    println!("wall: mean {:.1}s, median {:.1}s", mean(&walls), walls[walls.len() / 2]);
}
