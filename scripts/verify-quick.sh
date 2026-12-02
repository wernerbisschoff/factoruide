#!/bin/sh
# The loop to run while a change is still being written: minutes, no network, no release build.
# scripts/check.sh is the one to run before pushing (release tests, frontend build, cargo deny soon).
#
#   scripts/verify-quick.sh
#
# Format, lint and test the crates a planner or data change touches, then the addon suite. A planner
# change also wants the routes compared (scripts/route-compare.sh) and the plans measured
# (scripts/measure.sh): a green suite says nothing about whether the guides got better.
set -eu
cd "$(dirname "$0")/.."

cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --profile fast -p fg-route -p fg-contrib -p fg
scripts/addon-test.sh >/dev/null
echo "quick checks passed"
