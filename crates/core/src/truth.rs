//! The single declaration of the app's observable sections.
//!
//! `for_each_section!` is expanded twice:
//!
//! 1. by `truth-gen`, to derive the wire schema, the TypeScript hook
//!    surface, the generated ext Rust bindings and the fact registry;
//! 2. by anything else that needs the section list, with its own
//!    callback macro.
//!
//! Adding, removing or renaming a section therefore happens here, in one
//! visible place. It cannot be done in TS, in `ext`, or by hand-writing a
//! second snapshot DTO: those files are generated and checked.

/// Expand `$callback!` with every observable section.
///
/// Each entry is:
/// `key` (registry id), `title` (human label), `data_ts` (the TypeScript
/// data type), `snapshot_ts` (the generated branded snapshot type name),
/// `hook` (generated TS hook), `initial`/`subscribe` (the ext method
/// names), `async_subscribe` (whether `subscribe` returns a promise) and
/// `schema` (the concrete `QueryState<T>` wire type).
#[macro_export]
macro_rules! for_each_section {
    ($callback:ident) => {
        $callback! {
            session {
                key: "session",
                title: "Session",
                data_ts: "Session",
                snapshot_ts: "SessionSnapshot",
                hook: "useSession",
                initial: "initial_session",
                subscribe: "on_session",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<$crate::app::Session>,
            }
            profile {
                key: "profile",
                title: "Profile",
                data_ts: "Profile",
                snapshot_ts: "ProfileSnapshot",
                hook: "useProfile",
                initial: "initial_profile",
                subscribe: "on_profile",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<$crate::app::Profile>,
            }
            lessons {
                key: "lessons",
                title: "Lessons",
                data_ts: "ReadonlyArray<LessonView>",
                snapshot_ts: "LessonsSnapshot",
                hook: "useLessons",
                initial: "initial_lessons",
                subscribe: "on_lessons",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<Vec<$crate::app::LessonView>>,
            }
            bookmarks {
                key: "bookmarks",
                title: "Bookmarks",
                data_ts: "ReadonlyArray<Bookmark>",
                snapshot_ts: "BookmarksSnapshot",
                hook: "useBookmarks",
                initial: "initial_bookmarks",
                subscribe: "on_bookmarks",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<Vec<$crate::app::Bookmark>>,
            }
            connectivity {
                key: "connectivity",
                title: "Connectivity",
                data_ts: "Connectivity",
                snapshot_ts: "ConnectivitySnapshot",
                hook: "useConnectivity",
                initial: "initial_connectivity",
                subscribe: "on_connectivity",
                async_subscribe: true,
                always_ready: false,
                schema: $crate::app::QueryState<$crate::app::Connectivity>,
            }
            diagnostics {
                key: "diagnostics",
                title: "Diagnostics",
                data_ts: "ReadonlyArray<DiagnosticEvent>",
                snapshot_ts: "DiagnosticsSnapshot",
                hook: "useDiagnostics",
                initial: "initial_diagnostics",
                subscribe: "on_diagnostics",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<Vec<$crate::app::DiagnosticEvent>>,
            }
            push {
                key: "push",
                title: "Push",
                data_ts: "PushState",
                snapshot_ts: "PushSnapshot",
                hook: "usePush",
                initial: "initial_push",
                subscribe: "on_push",
                async_subscribe: false,
                always_ready: false,
                schema: $crate::app::QueryState<$crate::app::PushState>,
            }
            copy {
                key: "copy",
                title: "Copy",
                data_ts: "UiCopy",
                snapshot_ts: "CopySnapshot",
                hook: "useCopy",
                initial: "initial_copy",
                subscribe: "on_copy",
                async_subscribe: false,
                always_ready: true,
                schema: $crate::app::QueryState<$crate::app::UiCopy>,
            }
        }
    };
}
