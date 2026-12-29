/**
 * Demo/example-only native surface.
 * NOT template skin: exposes data types and the raw app instance for reference demos.
 * Template skin should use `src/services/native.ts` (components only).
 */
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

/** Demo-only raw app instance (examples may use; skin must not). */
export const nativeApp = new NativeApp();
