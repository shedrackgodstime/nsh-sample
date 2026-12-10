import { NativeApp } from "nsh-sample-native";

export { NativeApp };
export type {
  BookmarkData,
  BookmarksSnapshot,
  ConnectivityData,
  ConnectivitySnapshot,
  LessonData,
  LessonsSnapshot,
  ProfileData,
  ProfileSnapshot,
  StatusValue,
} from "nsh-sample-native";

/**
 * The one composed native app instance. Its core was loaded
 * store-first at construction; every section snapshot and write
 * goes through it. (Hot reload recreates it — durable state lives
 * in the core's store, not in this handle.)
 */
export const nativeApp = new NativeApp();
