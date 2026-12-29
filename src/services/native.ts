import { ActionNotice, DataSlot, Gate, NativeApp, Screen } from "nsh-sample-native";

export { ActionNotice, DataSlot, Gate, NativeApp, Screen };
export type {
  ActionOutcome,
  EmptyKindValue,
  ActionOutcomeKind,
  ActivityValue,
  AvailabilityValue,
  BookmarkData,
  BookmarksSnapshot,
  ConnectivityData,
  ConnectivitySnapshot,
  DiagnosticEventData,
  DiagnosticsSnapshot,
  FreshnessValue,
  LessonData,
  LessonsSnapshot,
  OriginValue,
  ProblemValue,
  ProfileData,
  ProfileSnapshot,
  PushData,
  PushNotificationData,
  PushSnapshot,
  RecoveryValue,
  SessionData,
  SessionSnapshot,
} from "nsh-sample-native";

/** The one Rust application instance exposed to the TSX layer. */
export const nativeApp = new NativeApp();
