import { NativeApp } from "nsh-sample-native";

export { NativeApp };
export type {
  BookmarkData,
  BookmarksSnapshot,
  ConnectivityData,
  ConnectivitySnapshot,
  DiagnosticEventData,
  DiagnosticsSnapshot,
  LessonData,
  LessonsSnapshot,
  ProfileData,
  ProfileSnapshot,
  PushData,
  PushNotificationData,
  PushSnapshot,
  SessionData,
  SessionSnapshot,
  StatusValue,
} from "nsh-sample-native";

/** The one Rust application instance exposed to the TSX layer. */
export const nativeApp = new NativeApp();
