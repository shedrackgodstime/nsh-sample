#!/usr/bin/env bash
# Layer boundaries: crates own the app; ext/ adapts; src/ displays.
#   crates/  — pure Rust application, no NSH knowledge
#   ext/     — NSH bindings and host capability adapters only
#   src/     — presentation only: no status branching outside ui/,
#              no polling, no fetching, no imports beyond nsh +
#              the ext specifier + relative paths
set -uo pipefail
cd "$(dirname "$0")/.."
fail=0

violation() {
  echo "BOUNDARY VIOLATION: $1"
  fail=1
}

# 0. Prevention ratchet (docs/PROBLEMS.md): known defects are listed in
#    scripts/prevention-baseline.txt and print as KNOWN VIOLATION. Anything
#    matching a red-ledger pattern without a baseline line is a NEW
#    VIOLATION and fails; a baseline line that no longer matches is STALE
#    and fails until the ledger row is updated in the same commit as the
#    fix. Inventory counts drift-fail in either direction.
ledger=docs/PROBLEMS.md
baseline_file=scripts/prevention-baseline.txt
if [ ! -f "$ledger" ] || [ ! -f "$baseline_file" ]; then
  violation "prevention ledger or baseline missing (docs/PROBLEMS.md, scripts/prevention-baseline.txt)"
fi
declare -A BASELINE=() USED=() COUNT_BASE=() COUNT_ID=()
while IFS="$(printf '\t')" read -r f1 f2 f3 f4; do
  case "$f1" in
    ''|'#'*) continue ;;
    COUNT) COUNT_BASE["$f2"]="$f3"; COUNT_ID["$f2"]="$f4" ;;
    *) BASELINE["$f1"]="$f2" ;;
  esac
done < "$baseline_file" 2>/dev/null
for pid in $(printf '%s\n' "${BASELINE[@]}" "${COUNT_ID[@]}" | sort -u); do
  grep -q "$pid" "$ledger" 2>/dev/null || violation "baseline id $pid has no row in $ledger"
done
candidate() {
  local key="$1"
  if [ -n "${BASELINE[$key]:-}" ]; then
    echo "KNOWN VIOLATION [${BASELINE[$key]}] $key (see $ledger)"
    USED["$key"]=1
  else
    violation "NEW VIOLATION $key — fix it, or classify it in $ledger + $baseline_file in this commit"
  fi
}
count_check() {
  local metric="$1" actual="$2"
  local want="${COUNT_BASE[$metric]:-}"
  if [ -z "$want" ]; then
    violation "INVENTORY DRIFT $metric actual=$actual has no baseline — classify it in $ledger"
  elif [ "$actual" != "$want" ]; then
    violation "INVENTORY DRIFT $metric actual=$actual baseline=$want [${COUNT_ID[$metric]}] — classify the change in $ledger and update $baseline_file"
  else
    echo "inventory ok $metric=$actual"
  fi
}
# Pattern candidates: each fires only while its red-ledger defect exists.
grep -q '"u1"' crates/core/src/services.rs 2>/dev/null && candidate "hardcoded-identity:crates/core/src/services.rs"
while IFS= read -r f; do [ -n "$f" ] && candidate "root-import:$f"; done <<< "$(grep -rnE "use sample_core::[A-Za-z]" ext/nsh-sample-native/src 2>/dev/null | grep -v "sample_core::app" | cut -d: -f1 | sort -u)"
if grep -q "pub struct DiagnosticsSnapshot" ext/nsh-sample-native/src/snapshots/mod.rs 2>/dev/null && ! sed -n '/pub struct DiagnosticsSnapshot/,/^}/p' ext/nsh-sample-native/src/snapshots/mod.rs | grep -q "pub availability"; then
  candidate "diagnostics-shape:ext/nsh-sample-native/src/snapshots/mod.rs"
fi
grep -q "if !cfg!(debug_assertions)" crates/core/src/lib.rs 2>/dev/null && candidate "release-diagnostics-off:crates/core/src/lib.rs"
if ! grep -q "observe_push" crates/core/src/lib.rs 2>/dev/null || ! grep -rq "on_push" ext/nsh-sample-native/src/bindings 2>/dev/null; then
  candidate "push-invisible:crates/core/src/lib.rs"
fi
grep -qi "offline" crates/core/tests/application.rs 2>/dev/null || candidate "facade-offline-proof:crates/core/tests/application.rs"
grep -qi "timeout" crates/core/src/app/application.rs 2>/dev/null || candidate "no-timeout:crates/core/src/app/application.rs"
for phrase in "(error present)" "Diagnostics feed initializing." "recent event(s) retained." "Diagnostics feed is initializing." "No events recorded for this view yet."; do
  grep -qF "$phrase" src/examples/Diagnostics.tsx 2>/dev/null && candidate "diag-copy:$phrase"
done
for key in "${!BASELINE[@]}"; do
  [ -z "${USED[$key]:-}" ] && violation "STALE BASELINE $key [${BASELINE[$key]}] no longer matches — the fix landed: remove the baseline line and set its row FIXED-PROVEN in $ledger"
done
# Inventory counts: new state copies cannot land unclassified.
# src/examples/ is quarantined demo code (not template skin); exclude it.
signal_sites=$(grep -rnE "signal(<|\()" src App.tsx --include="*.ts" --include="*.tsx" 2>/dev/null | grep -v "\.test\." | grep -v "^src/examples/" | wc -l | tr -d ' ')
mutex_options=$(grep -rn "Mutex<Option<" crates/core/src --include="*.rs" 2>/dev/null | wc -l | tr -d ' ')
pending_fetchers=$(grep -c "Option<Arc<dyn Fn" crates/core/src/lib.rs 2>/dev/null || true)
count_check "signal-sites" "$signal_sites"
count_check "mutex-option-core" "$mutex_options"
count_check "pending-fetchers" "$pending_fetchers"

# 1. crates must not depend on or use NSH.
if grep -rn "nsh-core\|nsh-base" crates/domain/Cargo.toml crates/storage/Cargo.toml crates/core/Cargo.toml; then
  violation "crates Cargo.toml depends on NSH"
fi
if grep -rn "nsh_core::\|nsh_base::\|use nsh_" crates/domain/src crates/storage/src crates/core/src; then
  violation "crates source uses NSH APIs"
fi

# 2. ext depends on the Rust application facade, never lower-level crates.
if grep -rn "sample-domain\|sample-storage" ext/nsh-sample-native/Cargo.toml; then
  violation "ext depends on lower-level app crates instead of sample-core"
fi
if grep -rn "sample_domain::\|sample_storage::" ext/nsh-sample-native/src; then
  violation "ext reaches below the application crate"
fi

# 3. src pages/shell must not branch on snapshot state —
#    DataSlot (ui/) owns all state policy. (services/ is the
#    mechanical mirror layer: it may derive display booleans from
#    core fields, but decides no policy.)
if grep -rnE "(status|availability|activity|problem|recovery) (===|!==)" src/pages App.tsx; then
  violation "pages/shell branch on snapshot state (belongs in the Rust DataSlot)"
fi

# 4. No polling or networking in the UI layer.
if grep -rn "setTimeout\|setInterval" src | grep -v "^src/examples/"; then
  violation "UI polls with timers (refresh lives in core runtime/ext)"
fi
if grep -rn "fetch(" src/pages src/ui src/services; then
  violation "UI fetches network directly (ext/runtime owns fetching)"
fi

# 5b. No fallback copy in DataSlot/pages: every displayed string
#     comes from a core snapshot (error/message fields) verbatim.
#     (Design-system defaults in ui/button.tsx are not copy.)
if grep -rnE '\?\? "[^"]' src/pages src/services --include="*.tsx" --include="*.ts"; then
  violation "UI layer invents fallback copy (messages are core-owned)"
fi

# 5c. ext operations/platform compose no strings: conversion and
#     forwarding only (sample composition in lib.rs is allowlisted).
if grep -rn "format!" ext/nsh-sample-native/src/bindings/mod.rs ext/nsh-sample-native/src/platform; then
  violation "ext composes strings (copy is core's; ext converts only)"
fi
if grep -rnE "(warn|info|error|debug|trace)!" ext/nsh-sample-native/src/bindings/mod.rs ext/nsh-sample-native/src/platform; then
  violation "ext logs composed strings (no copy in ext, logs included)"
fi

# 6. Every ext subscription goes through the one helper in
#    bindings (subscribe_section) — no per-section variants.
count=$(grep -rc "subscribe_local(" ext/nsh-sample-native/src/bindings 2>/dev/null | awk -F: '{s+=$2} END {print s+0}')
if [ "$count" != "1" ]; then
  violation "ext subscriptions must all use subscribe_section (found $count subscribe_local calls)"
fi

# 7. bindings/mod.rs (generic plumbing) contains no decisions.
if grep -nE "^[[:space:]]*(if|match)[[:space:](]" ext/nsh-sample-native/src/bindings/mod.rs; then
  violation "ext generic bindings contain decisions (logic lives in crates)"
fi

# 8. Snapshot converters copy core fields only — no invented defaults.
if grep -rn "unwrap_or" ext/nsh-sample-native/src/snapshots/mod.rs; then
  violation "snapshot converters invent defaults (copy core fields only)"
fi

# 9. NSH operations delegate workflows to the application facade.
if grep -nE "begin_.*refresh|commit_.*refresh|fail_.*refresh|crate::demo" ext/nsh-sample-native/src/bindings/mod.rs; then
  violation "bindings/mod.rs orchestrates application workflows"
fi

# 10. platform/ knows no app sections: no domain type names there
#     (ports/capability types only — how a capability is used is
#     decided in crates, wired in host adapters).
if grep -rn "Lesson\|Profile\|Bookmark" ext/nsh-sample-native/src/platform; then
  violation "platform/ knows app sections (it must stay generic capability plumbing)"
fi

# 11. Ext never names a concrete store outside host composition;
#     application composition owns store choice.
if grep -rn "sample_storage" ext/nsh-sample-native/src | grep -v "host/mod.rs"; then
  violation "ext names a concrete store outside host/mod.rs (composition lives in crates/core)"
fi

# Core composition is a deliberately small dependency builder:
#     the injected builder (compose_with) plus the neutral sample
#     factory (compose_app delegating to it with demo fixtures),
#     no branching, hard size limit. Feature logic and demo DATA
#     belong in their owning modules (demo.rs supplies fixtures;
#     composition only wires them).
composition=crates/core/src/app/composition.rs
composition_lines=$(wc -l < "$composition")
composition_functions=$(grep -Ec '^[[:space:]]*((pub(\([^)]*\))?)[[:space:]]+)?(async[[:space:]]+)?fn[[:space:]]+' "$composition" || true)
compose_with_count=$(grep -Ec '^[[:space:]]*pub[[:space:]]+fn[[:space:]]+compose_with[[:space:]]*<' "$composition" || true)
compose_app_count=$(grep -Ec '^[[:space:]]*pub[[:space:]]+fn[[:space:]]+compose_app[[:space:]]*\(' "$composition" || true)
if [ "$composition_lines" -gt 40 ] || [ "$composition_functions" != "2" ] || [ "$compose_with_count" != "1" ] || [ "$compose_app_count" != "1" ]; then
  violation "core composition must stay <=40 lines and define only compose_with + compose_app"
fi
if grep -nE '^[[:space:]]*(if|match|for|while|loop)[[:space:](]' "$composition"; then
  violation "core composition branches or loops (put policy in its owning module)"
fi
if grep -nE 'MemoryStore::seeded|Profile[[:space:]]*\{|Lesson[[:space:]]*\{|Bookmark[[:space:]]*\{' "$composition"; then
  violation "core composition contains concrete demo data (fixtures live in demo.rs)"
fi

# 11. Pages never import the ext specifier directly — services/
#     is the only TS importer of native surfaces.
if grep -rn "nsh-sample-native" src/pages App.tsx; then
  violation "pages import ext directly (go through services/native)"
fi

# 11. No state wording literals in pages/DataSlot: state text
#     comes from core snapshots (message/error/label fields).
if grep -rnE '"(Online|Offline|Loading|Refreshing|Nothing|Something)' src/pages App.tsx; then
  violation "UI layer composes state wording (core owns all state text)"
fi

# 12. bindings/mod.rs contains no transport/demo details: no timers,
#     no demo content literals — bindings only.
if grep -rn "Duration\|timer(" ext/nsh-sample-native/src/bindings/mod.rs; then
  violation "bindings/mod.rs contains transport timing (belongs in demo/platform)"
fi
if grep -rn '"Amina"\|"Lesson' ext/nsh-sample-native/src/bindings/mod.rs; then
  violation "bindings/mod.rs contains demo content literals"
fi

# 13. Vocabularies cross as generated PropEnum unions, never raw
#     String fields (connectivity kind, diagnostics category/
#     outcome/changed keys) — TS compares typed unions, and the
#     Rust converters are exhaustive over core enums.
if grep -rnE "pub (kind|category|outcome): String|changed_keys: Vec<String>" ext/nsh-sample-native/src/snapshots/mod.rs; then
  violation "snapshot vocabularies must be PropEnum unions, not String"
fi

# 13b. The snapshot vocabularies have one declaration (generated
#      PropEnum unions); hand-written unions in TS are drift.
if grep -rnE '(AvailabilityValue|FreshnessValue|ActivityValue|ProblemValue|RecoveryValue|OriginValue|StatusValue|SectionStatus) = "' src; then
  violation "snapshot vocabulary re-declared in TS (alias the generated unions)"
fi

# 14. platform/ enumerates no NSH variants: facts cross by name
#     into core-owned types (LinkKind::parse), keeping platform
#     version-tolerant plumbing.
if grep -rn "NetworkKind::" ext/nsh-sample-native/src/platform; then
  violation "platform enumerates NSH NetworkKind variants (use name()/parse bridge)"
fi

# 15. src imports only NSH, the ext specifier, or relative paths.
# src/examples/ is quarantined demo code; template skin/app stays strict.
if grep -rhn "from \"" src/pages App.tsx src/services --include="*.ts" --include="*.tsx" \
  | grep -vE 'from "(nsh|nsh/|nsh-sample-native|\./|\.\./)' ; then
  violation "src imports outside nsh + ext specifier + relative"
fi

# 16. Ext reaches core only through the application facade.
if grep -rnE "AppCore|sample_core::(DataKey|Repository|Store|QueryManager)" ext/nsh-sample-native/src; then
  violation "ext bypasses the application facade (use sample_core::app)"
fi

# 17. Ext never references demo/sample fixtures: sample composition
#     is core-internal behind compose_app(); ext calls only the
#     neutral factory and composed type.
if grep -rni "demo" ext/nsh-sample-native/src; then
  violation "ext references demo (sample fixtures belong inside core composition)"
fi

# 18. host/mod.rs stays thin composition: size cap, no branching.
host_lines=$(wc -l < ext/nsh-sample-native/src/host/mod.rs)
if [ "$host_lines" -gt 30 ]; then
  violation "host/mod.rs grows beyond thin composition (<=30 lines)"
fi
if grep -nE "^[[:space:]]*(if|match)[[:space:](]" ext/nsh-sample-native/src/host/mod.rs; then
  violation "host/mod.rs branches (composition only, no policy)"
fi

# 19. Pages/services never gate rendering on snapshot data
#     presence (that collapses Error into signed-out/empty and
#     hides failures). State policy belongs to DataSlot; the
#     App.tsx shell's page selection by data presence is the one
#     sanctioned mapping point, with Error presentation owned by
#     the page it lands on (LoginPage retry affordance).
if grep -rnE '\.data != null|\.data == null' src/pages src/services; then
  violation "pages/services gate on data presence (state policy belongs in DataSlot/shell mapping)"
fi

# 20. Core vocabularies are compared as generated typed unions,
#     never as re-declared string literals.
# Page-local tab ids narrowing (tab === "...") is page vocabulary,
# not category comparison; category fields must compare typed.
if grep -rnE '=== "(query|repository|runtime)"' src \
  | grep -vE 'tab ===|selected\(\) ===|^src/examples/'; then
  violation "core category vocabulary re-declared as TS literals (compare the generated union)"
fi

# 21. No ternary copy literals on the diagnostics surface or the
#     shell: displayed sentences come from core snapshots
#     (style-variant values like "primary" are not copy).
# src/examples/ is quarantined demo code; App.tsx/template skin stays strict.
if grep -rnE '\? "[A-Z(]' App.tsx src/pages; then
  violation "UI invents ternary copy (messages are core-owned)"
fi

# 22. Examples are quarantined: template skin/app must not import them.
#     Examples are reference-only demos, not copy-source for template screens.
if grep -rnE "from \"(\./|\.\./).*examples/|from \".*src/examples" App.tsx src/pages src/services; then
  violation "template imports src/examples (examples are quarantined demos)"
fi
if grep -rnE "/examples/" src/pages; then
  violation "pages reference examples (examples are quarantined demos)"
fi

# 23. Template native surface is skin-safe only (no data/types/app instance).
if grep -nE "nativeApp|NativeApp|Snapshot|export type|Data\\b" src/services/native.ts; then
  violation "src/services/native.ts must export skin-safe components only (demo surface belongs in src/examples/native.ts)"
fi

# 24. ext internal shape (static): keep modules role-pure and size-bounded.
# snapshots/bindings are drift magnets; force split before they become dumps.
snap_lines=$(wc -l < ext/nsh-sample-native/src/snapshots/mod.rs)
bind_lines=$(wc -l < ext/nsh-sample-native/src/bindings/mod.rs)
if [ "$snap_lines" -gt 800 ]; then
  violation "snapshots/mod.rs is too large (${snap_lines} lines) — split by domain/concern (vocab, envelope, outcomes, per-domain converters)"
fi
if [ "$bind_lines" -gt 260 ]; then
  violation "bindings/mod.rs is too large (${bind_lines} lines) — split by concern (subscriptions, actions, construction)"
fi
# Generic contract files must not contain sample-app domain nouns.
if grep -nE "Lesson|Bookmark|ProfileData|SessionData|sign_in|sign_out|refresh_profile|refresh_lessons|toggle_bookmark|save_profile" ext/nsh-sample-native/src/snapshots/contract.rs ext/nsh-sample-native/src/bindings/mod.rs ext/nsh-sample-native/src/components/*.rs; then
  violation "generic ext contract files contain app-specific domain nouns (move to sample.rs)"
fi
if grep -rn "use crate::components" ext/nsh-sample-native/src/snapshots ext/nsh-sample-native/src/platform ext/nsh-sample-native/src/host; then
  violation "snapshots/platform/host must not depend on components"
fi
if grep -rn "use crate::bindings" ext/nsh-sample-native/src/snapshots ext/nsh-sample-native/src/platform ext/nsh-sample-native/src/components; then
  violation "snapshots/platform/components must not depend on bindings"
fi
if grep -rn "use crate::platform" ext/nsh-sample-native/src/snapshots ext/nsh-sample-native/src/components; then
  violation "snapshots/components must not depend on platform"
fi

if [ "$fail" -ne 0 ]; then
  exit 1
fi
echo "boundaries ok"
