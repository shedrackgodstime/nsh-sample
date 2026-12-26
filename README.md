# nsh-sample

A Rust-first sample application hosted by NSH — and the worked example
of building an app on `app-model`, the reusable application-state
crate in this workspace. The Rust crates own the application;
`ext/nsh-sample-native` adapts its API and host capabilities to
NSH, while TSX presents the resulting state.

```text
crates/
├── app-model/        reusable app-state infrastructure (query, command,
│                     readiness, delivery, composition, lifecycle, …):
│                     the publishable crate this sample is built on
├── domain/           application data types
├── storage/          store abstraction and current sample implementation
└── core/             the sample app: thin host wiring over app-model
    └── src/
        ├── app/
        │   ├── mod.rs         public API exports
        │   ├── application.rs application facade
        │   ├── composition.rs dependency-injected app builder
        │   └── demo.rs        explicit sample bootstrap and fake remote
        ├── repository/        sole store reader/writer (publish after commit)
        ├── services.rs        user-intent writes
        ├── runtime.rs         background refreshes
        └── ports.rs           host capability types/traits
ext/
└── nsh-sample-native/
    └── src/
        ├── host.rs   NSH capability setup
        └── ...       NSH bindings and host capability adapters
src/                  TSX presentation and NSH state subscriptions
App.tsx               the NSH entry
nsh.json              registers the native adapter
```

All generic machinery — observable queries, change bus, query
manager, snapshot lifecycles (availability/activity/problem/…) —
lives in `app-model`. Core supplies only what a host supplies:
the repository/source, change keys, query definitions, writes,
and capability ports.

`sample-core` owns application behavior and exposes `compose_with(store, remote)`.
Its explicitly named `compose_demo()` is only the sample bootstrap: it selects
an in-memory store, starter records, and a fake remote. That seed is not
production data; the in-memory store is the source of truth while the app runs
and resets on restart. A production host calls `compose_with` with its persistent
store and real remote. The NSH adapter depends only on the app API and translates
it to JS and NSH platform capabilities.

`scripts/check-boundaries.sh` enforces the layer boundaries, including a
single-function, branch-free, 40-line limit for core composition.

Rule 0 of that script is the prevention ratchet over `docs/PROBLEMS.md`:
known defects are listed in `scripts/prevention-baseline.txt` and print as
`KNOWN VIOLATION [P-xx]`; unlisted recurrence, stale baselines, and state
inventory drift fail CI until the ledger tells the truth.

The root Cargo workspace contains only pure Rust crates, so their tests do not
require the NSH toolchain. The NSH extension is an independent nshm crate.

```sh
nsh run                      # this machine's backend; --target ios, android, web, macos, linux, windows or gpui
nsh check                    # type checks App.tsx against the declarations generated from it
nsh test                     # App.test.tsx, headless (cargo test in ext/<crate> for the Rust); --target to run it on a platform
nsh package --target web     # or ios, android, macos, linux, windows
```

`nsh` describes the crate's exports with a small program of the crate and builds the app's hosts with it linked in.
TSX edits are hot updates; Rust edits rebuild and restart the app. The first build writes the crate's TypeScript declarations into
`.nsh/types/nsh-sample-native.d.ts`, doc comments included.

The extension exports `NativeApp` as the TSX bridge to the application facade.
Its methods delegate operations, and its subscriptions translate Rust query
snapshots to JS values. NSH-specific reactive effects and platform services stay
in the adapter; app workflows stay in Rust crates.

## Extending the app

Every new section, operation, or capability follows the same path — no
layer invents its own version:

1. **Core first** (`crates/core`): define the `Query` (dependencies,
   `execute`, empty/ready messages) or the service operation
   (validate via `execute()`, decide, write via the repository —
   publication after commit is automatic). Add core tests.
2. **Facade** (`core/src/app/application.rs`): forward it on
   `ApplicationWith`. Hosts depend only on `sample_core::app`.
3. **Ext**: snapshot type + converter in `snapshots.rs`; subscription
   via the one `subscribe_section` helper; operation = one-line
   delegation in `operations.rs`; capability implementations in
   `platform/<capability>.rs` behind a core-owned port
   (`ports.rs` first, ext implements).
4. **TSX**: hook in `src/services/sections.ts` (seeded from
   `initial_*`, mirrored from posts), `DataSlot` in `src/pages/`,
   intents via the `ui/action` runner. No status branching,
   fallback copy, timers, or fetches in pages.
5. **CI**: `scripts/check-boundaries.sh` fails layer violations;
   cargo tests, `nsh check`, and a headless UI test per new flow
   must pass.

Frozen by design: query lifecycle states (`app-model`'s query snapshot
contract), write-via-repository publish-after-commit, capability
ports in core, and DataSlot's per-section display policy. Changing
any of these is a breaking change — do it deliberately, with tests.

## Debugging

Use NSH's tooling for host and rendering diagnostics: `nsh run -v` for detailed
logs, `nsh run --trace` or `nsh test --trace` for native-view commit timings,
and `adb logcat -s nsh` for Android logs. `nsh test` is the headless real-engine
UI test suite; the existing CI workflow runs it alongside `cargo test` and the
architecture boundary check.

Debug builds also show a floating **Debug** button. Its diagnostics page
surfaces current query states and the most recent 200 app-level query,
repository, and refresh events, including durations and changed section keys.
The feed intentionally excludes stored records, identifiers, remote error
text, and other payloads. It complements NSH logs and traces; it does not
inspect NSH internals or replace platform-specific debugging tools.

## A title bar of your own

The window keeps the system's title bar. To draw your own in its place (the window's background up to its top edge,
your controls beside the window's), hide the system's and lay out a `TitleBar` row at the top: it moves the window
and keeps its content clear of the window controls where it meets them, so a bar over each pane of a split view only
steps aside on the pane at the window's edge.

```tsx
import { mount, Text, View } from "nsh";
import { TitleBar } from "nsh/base";
import { Window } from "nsh/desktop";

mount(() => (
  <Window id="main" titleBar={{ style: "hidden" }}>
    <View class="flex-1">
      <TitleBar class="h-11 border-b border-border">
        <Text class="px-3 font-semibold">nsh-sample</Text>
      </TitleBar>
    </View>
  </Window>
));
```

Its own padding goes on a view inside it; see [TitleBar](https://nsh.dev/elements/title-bar).

NSH-generated files stay in `.nsh/`: runner sources in `.nsh/rust/` and default packages in `.nsh/out/`.
Cargo keeps its normal `target/` directory and respects your existing `CARGO_TARGET_DIR`.

We recommend building with [huacnlee/cargo](https://github.com/huacnlee/cargo), the Cargo NSH is developed with: a
drop-in fork that builds each dependency once for all your projects and Git worktrees and keeps its build directory
under a size limit on its own, with nothing to configure. It builds under `~/.cargo/targets/` and still puts the
binaries in `target/`; it replaces `~/.cargo/bin/cargo`, and its README says how to put rustup's back.

```sh
curl -fsSL https://huacnlee.github.io/cargo/install.sh | sh     # Windows: irm https://huacnlee.github.io/cargo/install.ps1 | iex
```
