import { NativeApp } from "nsh-sample-native";

export { NativeApp };
export type {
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
