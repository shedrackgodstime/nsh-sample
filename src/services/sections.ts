import { cleanup, computed, resource, signal } from "nsh";
import { nativeApp } from "./native";
import type { SectionStatus, SectionView } from "../ui/data-slot";
import type {
  BookmarkData,
  BookmarksSnapshot,
  ConnectivityData,
  ConnectivitySnapshot,
  LessonData,
  LessonsSnapshot,
  ProfileData,
  ProfileSnapshot,
} from "./native";

/**
 * Section accessors: the TS mirror of each core query. The mirror
 * starts `undefined` (DataSlot renders that as Unresolved) and is
 * replaced by every posted snapshot, replay first. Subscription
 * lives exactly as long as the calling component (cleanup).
 */
interface RawSnapshot<D> {
  status: SectionStatus;
  refreshing: boolean;
  error?: string | null;
  message?: string | null;
  data?: D | null;
}

function toView<D>(s: RawSnapshot<D> | undefined): SectionView<D> {
  if (!s) {
    return {
      status: "unresolved",
      refreshing: false,
      error: null,
      message: null,
      data: null,
    };
  }
  return {
    status: s.status,
    refreshing: s.refreshing,
    error: s.error ?? null,
    message: s.message ?? null,
    data: s.data ?? null,
  };
}

export function useProfile(): () => SectionView<ProfileData> {
  const snap = signal<ProfileSnapshot | undefined>(undefined);
  const stop = nativeApp.onProfile((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<ProfileData>(snap()));
}

export function useLessons(): () => SectionView<LessonData[]> {
  const snap = signal<LessonsSnapshot | undefined>(undefined);
  const stop = nativeApp.onLessons((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<LessonData[]>(snap()));
}

export function useConnectivity(): () => SectionView<ConnectivityData> {
  const snap = signal<ConnectivitySnapshot | undefined>(undefined);
  // onConnectivity takes cx on the Rust side (starting the network
  // effect needs a reactive runtime), so it returns a Promise:
  // load the stop handle once via resource, unsubscribe on cleanup.
  const stopHandle = resource(async () =>
    nativeApp.onConnectivity((s) => snap.set(s)),
  );
  cleanup(() => {
    stopHandle()?.();
  });
  return computed(() => toView<ConnectivityData>(snap()));
}

export function useBookmarks(): () => SectionView<BookmarkData[]> {
  const snap = signal<BookmarksSnapshot | undefined>(undefined);
  const stop = nativeApp.onBookmarks((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<BookmarkData[]>(snap()));
}
