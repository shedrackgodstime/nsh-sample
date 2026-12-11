//! Generate every truth surface from the Rust declarations.
//!
//! Run with no arguments to rewrite the generated files; run with
//! `--check` to verify the committed files match the schema (CI gate).
//!
//! Inputs are the core wire types (`serde` + `schemars`) and the section
//! table in `sample_core::for_each_section!`.
//!
//! Outputs:
//! - `ext/nsh-sample-native/src/generated.rs` — `Wire` aliases + the
//!   TypeScript declarations the ext adapter injects into `.nsh/types`.
//! - `src/generated/wire.ts` — re-exports those types and the structural
//!   `Snapshot<T>` view.
//! - `src/generated/sections.ts` — the only TS section mirror/hook.
//! - `docs/generated/FACTS.md` — the fact registry.

use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

struct Section {
    key: &'static str,
    title: &'static str,
    data_ts: &'static str,
    snapshot_ts: &'static str,
    hook: &'static str,
    initial: &'static str,
    subscribe: &'static str,
    async_subscribe: bool,
    always_ready: bool,
    schema: Value,
}

macro_rules! collect_sections {
    ($( $name:ident {
        key: $key:literal,
        title: $title:literal,
        data_ts: $data_ts:literal,
        snapshot_ts: $snapshot_ts:literal,
        hook: $hook:literal,
        initial: $initial:literal,
        subscribe: $subscribe:literal,
        async_subscribe: $async_subscribe:literal,
        always_ready: $always_ready:literal,
        schema: $ty:ty,
    } )*) => {
        vec![$(
            Section {
                key: $key,
                title: $title,
                data_ts: $data_ts,
                snapshot_ts: $snapshot_ts,
                hook: $hook,
                initial: $initial,
                subscribe: $subscribe,
                async_subscribe: $async_subscribe,
                always_ready: $always_ready,
                schema: serde_json::to_value(schemars::schema_for!($ty))
                    .expect("wire schema serialises"),
            }
        ),*]
    };
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates/")
        .parent()
        .expect("repo root")
        .to_path_buf();

    let sections = sample_core::for_each_section!(collect_sections);
    let generated = generate(&sections);

    let operations = root.join("ext/nsh-sample-native/src/operations.rs");
    let ops_source = std::fs::read_to_string(&operations).unwrap_or_default();
    if let Err(error) = verify_ext_surface(&sections, &ops_source) {
        eprintln!("truth-gen: {error}");
        std::process::exit(1);
    }

    let check = std::env::args().any(|arg| arg == "--check");
    let mut dirty = Vec::new();
    for (path, contents) in [
        (
            root.join("ext/nsh-sample-native/src/generated.rs"),
            generated.rust,
        ),
        (root.join("src/generated/wire.ts"), generated.wire_ts),
        (root.join("src/generated/sections.ts"), generated.sections_ts),
        (root.join("docs/generated/FACTS.md"), generated.facts_md),
    ] {
        if check {
            match std::fs::read_to_string(&path) {
                Ok(current) if current == contents => {}
                Ok(_) => dirty.push(path),
                Err(_) => dirty.push(path),
            }
        } else {
            write(&path, &contents);
        }
    }

    if check {
        if dirty.is_empty() {
            println!("truth: generated artifacts match the Rust schema");
        } else {
            for path in &dirty {
                eprintln!(
                    "truth: STALE {} — run `cargo run -p truth-gen` and commit the result",
                    path.display()
                );
            }
            std::process::exit(1);
        }
    } else {
        println!("truth: wrote {} section(s)", sections.len());
    }
}

fn verify_ext_surface(sections: &[Section], operations: &str) -> Result<(), String> {
    if operations.is_empty() {
        return Err("ext operations.rs is missing".into());
    }
    for section in sections {
        for method in [section.initial, section.subscribe] {
            if !operations.contains(&format!("fn {method}(")) {
                return Err(format!(
                    "section `{}` declares ext method `{method}`, but ext/.../operations.rs has no such function",
                    section.key
                ));
            }
        }
        if !operations.contains(section.snapshot_ts) {
            return Err(format!(
                "section `{}`: ext operations.rs never names generated type `{}`",
                section.key, section.snapshot_ts
            ));
        }
    }
    Ok(())
}

fn write(path: &Path, contents: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap_or_else(|error| {
            panic!("cannot create {}: {error}", parent.display());
        });
    }
    std::fs::write(path, contents)
        .unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
}

struct Generated {
    rust: String,
    wire_ts: String,
    sections_ts: String,
    facts_md: String,
}

fn generate(sections: &[Section]) -> Generated {
    let mut defs: BTreeMap<String, Value> = BTreeMap::new();
    let mut roots: Vec<(String, Value)> = Vec::new();

    for section in sections {
        let mut root = section.schema.clone();
        if let Some(object) = root.as_object_mut() {
            if let Some(Value::Object(local)) = object.remove("$defs") {
                for (name, schema) in local {
                    merge_def(&mut defs, &name, schema);
                }
            }
        }
        roots.push((section.snapshot_ts.to_string(), root));
    }

    let mut declarations: BTreeMap<String, String> = BTreeMap::new();
    for (name, schema) in &defs {
        declarations.insert(name.clone(), declare_named(name, schema));
    }
    for (name, schema) in &roots {
        declarations.insert(name.clone(), declare_snapshot(name, schema));
    }

    Generated {
        rust: rust_source(sections, &declarations),
        wire_ts: wire_ts(&defs, &roots, &declarations),
        sections_ts: sections_ts(sections, &defs),
        facts_md: facts_md(sections, &defs),
    }
}

fn merge_def(defs: &mut BTreeMap<String, Value>, name: &str, schema: Value) {
    if let Some(previous) = defs.get(name) {
        if previous != &schema {
            panic!("two different wire schemas are both named `{name}`");
        }
    } else {
        defs.insert(name.to_string(), schema);
    }
}

fn ref_name(schema: &Value) -> Option<&str> {
    schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|reference| reference.strip_prefix("#/$defs/"))
}

fn ts_type(schema: &Value) -> String {
    if let Some(name) = ref_name(schema) {
        return name.to_string();
    }
    if let Some(value) = schema.get("const") {
        return literal(value);
    }
    if let Some(values) = schema.get("enum").and_then(Value::as_array) {
        let mut parts: Vec<String> = values.iter().map(literal).collect();
        parts.dedup();
        return parts.join(" | ");
    }
    for key in ["anyOf", "oneOf"] {
        if let Some(values) = schema.get(key).and_then(Value::as_array) {
            let mut parts: Vec<String> = Vec::new();
            for value in values {
                let part = ts_type(value);
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
            return parts.join(" | ");
        }
    }
    if let Some(values) = schema.get("allOf").and_then(Value::as_array) {
        let parts: Vec<String> = values.iter().map(ts_type).collect();
        return parts.join(" & ");
    }
    match schema.get("type") {
        Some(Value::String(kind)) => ts_kind(kind, schema),
        Some(Value::Array(kinds)) => {
            let mut parts: Vec<String> = Vec::new();
            for kind in kinds.iter().filter_map(Value::as_str) {
                let part = ts_kind(kind, schema);
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
            parts.join(" | ")
        }
        None if schema.get("properties").is_some() => ts_object(schema),
        None if schema.get("additionalProperties").is_some() => ts_object(schema),
        None => "unknown".to_string(),
        _ => "unknown".to_string(),
    }
}

fn ts_kind(kind: &str, schema: &Value) -> String {
    match kind {
        "string" => "string".to_string(),
        "integer" | "number" => "number".to_string(),
        "boolean" => "boolean".to_string(),
        "null" => "null".to_string(),
        "array" => {
            let item = schema.get("items").map(ts_type).unwrap_or_else(|| "unknown".into());
            format!("ReadonlyArray<{item}>")
        }
        "object" => ts_object(schema),
        other => panic!("unsupported schema type `{other}`"),
    }
}

fn ts_object(schema: &Value) -> String {
    let properties = schema.get("properties").and_then(Value::as_object);
    let additional = schema.get("additionalProperties");
    if properties.map(Map::is_empty).unwrap_or(true) {
        return match additional {
            Some(extra) => format!("Readonly<Record<string, {}>>", ts_type(extra)),
            None => "Readonly<Record<string, unknown>>".to_string(),
        };
    }
    let mut fields = String::new();
    for (name, property) in properties.unwrap() {
        let _ = write!(fields, " readonly {name}: {};", ts_type(property));
    }
    format!("Readonly<{{{fields} }}>")
}

fn literal(value: &Value) -> String {
    match value {
        Value::String(text) => serde_json::to_string(text).expect("string escapes"),
        Value::Null => "null".to_string(),
        Value::Bool(true) => "true".to_string(),
        Value::Bool(false) => "false".to_string(),
        Value::Number(number) => number.to_string(),
        other => serde_json::to_string(other).expect("literal serialises"),
    }
}

fn declare_named(name: &str, schema: &Value) -> String {
    format!("export type {name} = {};", ts_type(schema))
}

fn declare_snapshot(name: &str, schema: &Value) -> String {
    format!(
        "declare const {name}Brand: unique symbol;\n\
         export type {name} = {} & {{ readonly [{name}Brand]: never }};",
        ts_type(schema)
    )
}

fn rust_source(sections: &[Section], declarations: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by `cargo run -p truth-gen`. Do not edit.\n\
         //!\n\
         //! One `Wire` alias per section. The alias carries the TS type name\n\
         //! that `Wire::ts_type` declares; operations.rs only names these.\n\n\
         use crate::wire::{Wire, WireKind};\n\
         use sample_core::app::*;\n\n",
    );
    for section in sections {
        let kind = format!("{}Kind", section.snapshot_ts);
        let _ = write!(
            out,
            "pub enum {kind} {{}}\n\
             impl WireKind for {kind} {{\n    const NAME: &'static str = \"{}\";\n}}\n\
             pub type {} = Wire<{}, {kind}>;\n\n",
            section.snapshot_ts, section.snapshot_ts, query_type(section),
        );
    }
    out.push_str("/// Every named wire type, declared once in `.nsh/types`.\n");
    out.push_str("pub const TS_DECLS: &[(&str, &str)] = &[\n");
    for (name, declaration) in declarations {
        let _ = write!(out, "    ({name:?}, r##\"{declaration}\"##),\n");
    }
    out.push_str("];\n");
    out
}

fn query_type(section: &Section) -> &'static str {
    match section.key {
        "session" => "QueryState<Session>",
        "profile" => "QueryState<Profile>",
        "lessons" => "QueryState<Vec<LessonView>>",
        "bookmarks" => "QueryState<Vec<Bookmark>>",
        "connectivity" => "QueryState<Connectivity>",
        "diagnostics" => "QueryState<Vec<DiagnosticEvent>>",
        "push" => "QueryState<PushState>",
        "copy" => "QueryState<UiCopy>",
        other => panic!("no Rust query type for section `{other}`"),
    }
}

fn wire_ts(
    defs: &BTreeMap<String, Value>,
    roots: &[(String, Value)],
    declarations: &BTreeMap<String, String>,
) -> String {
    let mut out = String::new();
    out.push_str(
        "// @generated by `cargo run -p truth-gen`. Do not edit.\n\
         // The wire is the core types: ext declares these names from the same\n\
         // Rust schema, so this file adds no second snapshot shape.\n\n\
         import type { Status } from \"nsh-sample-native\";\n\n",
    );
    let names: Vec<&String> = declarations.keys().collect();
    out.push_str("export type {\n");
    for name in &names {
        let _ = writeln!(out, "  {name},");
    }
    out.push_str("} from \"nsh-sample-native\";\n\n");

    let root = roots.first().map(|(_, schema)| schema).expect("a section");
    let mut fields = String::new();
    if let Some(properties) = root.get("properties").and_then(Value::as_object) {
        for (name, property) in properties {
            if name == "data" {
                let _ = write!(fields, "  readonly data: T | null;\n");
            } else {
                let _ = write!(fields, "  readonly {name}: {};\n", ts_type(property));
            }
        }
    }
    let _ = write!(
        out,
        "/** The structural view every generated hook returns; `data` is a core fact. */\n\
         export type Snapshot<T> = Readonly<{{\n{fields}}}>;\n\n\
         /** What `DataSlot` hands its render prop: a present, usable value. */\n\
         export type Ready<T> = Readonly<{{ data: T }}>;\n"
    );
    let _ = defs;
    out
}

fn sections_ts(sections: &[Section], defs: &BTreeMap<String, Value>) -> String {
    let mut used: BTreeSet<String> = BTreeSet::new();
    for section in sections {
        used.insert(section.snapshot_ts.to_string());
        for word in words(section.data_ts) {
            used.insert(word);
        }
    }
    used.insert("Snapshot".to_string());
    // Keep only names the schema actually declares; `Snapshot` is local.
    used.retain(|name| name == "Snapshot" || defs.contains_key(name) || sections.iter().any(|s| s.snapshot_ts == name));

    let mut out = String::new();
    out.push_str(
        "// @generated by `cargo run -p truth-gen`. Do not edit.\n\
         // The only TS section mirror: one signal per core query, seeded from\n\
         // the real core snapshot and replaced by every posted snapshot.\n\n\
         import { cleanup, computed, resource, signal } from \"nsh\";\n\
         import { nativeApp } from \"../services/native\";\n\
         import type {\n",
    );
    for name in &used {
        let _ = writeln!(out, "  {name},");
    }
    out.push_str("} from \"./wire\";\n\n");

    for section in sections {
        if section.always_ready {
            let _ = writeln!(
                out,
                "export function {}(): () => {} {{",
                section.hook, section.data_ts
            );
        } else {
            let _ = writeln!(
                out,
                "export function {}(): () => Snapshot<{}> {{",
                section.hook, section.data_ts
            );
        }
        let _ = writeln!(
            out,
            "  const snap = signal<{}>(nativeApp.{}());",
            section.snapshot_ts,
            camel(section.initial)
        );
        if section.async_subscribe {
            let _ = writeln!(
                out,
                "  // `{}` needs a reactive runtime, so it returns a promise.\n\
                 \x20 const stopHandle = resource(async () =>\n\
                 \x20   nativeApp.{}((s) => snap.set(s)),\n\
                 \x20 );\n\
                 \x20 cleanup(() => {{\n\
                 \x20   stopHandle()?.();\n\
                 \x20 }});",
                camel(section.subscribe),
                camel(section.subscribe)
            );
        } else {
            let _ = writeln!(
                out,
                "  const stop = nativeApp.{}((s) => snap.set(s));\n\
                 \x20 cleanup(() => stop());",
                camel(section.subscribe)
            );
        }
        if section.always_ready {
            out.push_str("  // Core loads this section with every other one; Ready is a fact.\n");
            out.push_str("  return () => snap().data!;\n}\n\n");
        } else {
            out.push_str("  return computed(() => snap());\n}\n\n");
        }
    }
    out
}

fn camel(name: &str) -> String {
    let mut out = String::new();
    let mut upper = false;
    for ch in name.chars() {
        if ch == '_' {
            upper = true;
        } else if upper {
            out.extend(ch.to_uppercase());
            upper = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() || ch == '_' {
            current.push(ch);
        } else if !current.is_empty() {
            if current
                .chars()
                .next()
                .map(char::is_uppercase)
                .unwrap_or(false)
            {
                out.push(std::mem::take(&mut current));
            } else {
                current.clear();
            }
        }
    }
    if current
        .chars()
        .next()
        .map(char::is_uppercase)
        .unwrap_or(false)
    {
        out.push(current);
    }
    out
}

fn facts_md(sections: &[Section], defs: &BTreeMap<String, Value>) -> String {
    let mut out = String::new();
    out.push_str(
        "<!-- @generated by `cargo run -p truth-gen`; do not edit. -->\n\
         # Generated fact registry\n\n\
         Every fact this app observes is declared once in\n\
         `crates/core/src/truth.rs` (`for_each_section!`). The wire types live\n\
         only in Rust (`serde` + `schemars`); `ext` serialises them generically,\n\
         and TypeScript receives generated names. A second snapshot shape cannot\n\
         be added here without changing the Rust declaration and regenerating.\n\n\
         ## Sections\n\n\
         | Section | Title | Hook | Data | Snapshot | Ext subscribe | Ext initial |\n\
         |---------|-------|------|------|----------|---------------|-------------|\n",
    );
    for section in sections {
        let _ = writeln!(
            out,
            "| `{}` | {} | `{}` | `{}` | `{}` | `{}` | `{}` |",
            section.key, section.title, section.hook, section.data_ts, section.snapshot_ts, section.subscribe, section.initial
        );
    }
    out.push_str(
        "\n## Wire types\n\n\
         | Type | Shape (JSON Schema) |\n\
         |------|---------------------|\n",
    );
    for (name, schema) in defs {
        let shape = schema
            .get("type")
            .and_then(Value::as_str)
            .or_else(|| {
                if schema.get("enum").is_some() {
                    Some("enum")
                } else if schema.get("anyOf").is_some() || schema.get("oneOf").is_some() {
                    Some("union")
                } else if schema.get("allOf").is_some() {
                    Some("intersection")
                } else {
                    None
                }
            })
            .unwrap_or("object");
        let _ = writeln!(out, "| `{name}` | `{shape}` |");
    }
    out.push_str(
        "\n## Generated artifacts\n\n\
         - `ext/nsh-sample-native/src/generated.rs`\n\
         - `src/generated/wire.ts`\n\
         - `src/generated/sections.ts`\n\
         - `docs/generated/FACTS.md`\n\n\
         `cargo run -p truth-gen -- --check` fails when any of these is stale.\n",
    );
    out
}
