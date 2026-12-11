#!/usr/bin/env bash
# Fail when any generated truth artifact is stale relative to the Rust
# schema. This is the gate that makes a hand edit to a generated file (or a
# new core field without regeneration) impossible to land silently.
set -euo pipefail
cd "$(dirname "$0")/.."
exec cargo run -q -p truth-gen -- --check
