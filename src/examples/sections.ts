import { cleanup, computed, resource, signal } from "nsh";
import { nativeApp } from "./native";
import type {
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
  PushSnapshot,
  RecoveryValue,
  SessionData,
  SessionSnapshot,
} from "./native";

/**
 * TS mirror of a core query snapshot. Every field is populated in Rust
 * converters; TS computes nothing. This type lives here (with the
 * mirrors), not in a UI wrapper — rendering policy is the Rust
 * DataSlot's, which accepts this object as its envelope untouched.
 */
export interface SectionView<T> {
  availability: AvailabilityValue;
  freshness: FreshnessValue;
  activity: ActivityValue;
  problem: ProblemValue;
  recovery: RecoveryValue;
  origin: OriginValue;
  messageKey: string | null;
  hasData: boolean;
  refreshing: boolean;
  data: T | null;
}

/**
 * Section accessors: the TS mirror of each core query, seeded
 * synchronously from the real core snapshot (`initial_*`) and
 * replaced by every posted snapshot after. No fabricated initial
 * state exists in TS — the mirror always starts as a core fact.
 * Subscription lives exactly as long as the calling component.
 */
interface RawSnapshot<D> {
  availability: AvailabilityValue;
  freshness: FreshnessValue;
  activity: ActivityValue;
  problem: ProblemValue;
  recovery: RecoveryValue;
  origin: OriginValue;
  messageKey?: string | null;
  hasData: boolean;
  refreshing: boolean;
  data?: D | null;
}

function toView<D>(s: RawSnapshot<D>): SectionView<D> {
  return {
    availability: s.availability,
    freshness: s.freshness,
    activity: s.activity,
    problem: s.problem,
    recovery: s.recovery,
    origin: s.origin,
    messageKey: s.messageKey ?? null,
    // Pass-through: hasData/refreshing are populated in Rust.
    hasData: s.hasData,
    refreshing: s.refreshing,
    data: s.data ?? null,
  };
}

export function useSession(): () => SectionView<SessionData> {
  const snap = signal<SessionSnapshot>(nativeApp.initialSession());
  const stop = nativeApp.onSession((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<SessionData>(snap()));
}

export function useProfile(): () => SectionView<ProfileData> {
  const snap = signal<ProfileSnapshot>(nativeApp.initialProfile());
  const stop = nativeApp.onProfile((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<ProfileData>(snap()));
}

export function useLessons(): () => SectionView<LessonData[]> {
  const snap = signal<LessonsSnapshot>(nativeApp.initialLessons());
  const stop = nativeApp.onLessons((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<LessonData[]>(snap()));
}

export function useConnectivity(): () => SectionView<ConnectivityData> {
  const snap = signal<ConnectivitySnapshot>(nativeApp.initialConnectivity());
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
  const snap = signal<BookmarksSnapshot>(nativeApp.initialBookmarks());
  const stop = nativeApp.onBookmarks((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<BookmarkData[]>(snap()));
}

export function useDiagnostics(): () => SectionView<DiagnosticEventData[]> {
  const snap = signal<DiagnosticsSnapshot>(nativeApp.initialDiagnostics());
  const stop = nativeApp.onDiagnostics((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => {
    const s = snap();
    return {
      ...toView<DiagnosticEventData[]>(s),
      data: s.events ?? null,
    };
  });
}

export function usePush(): () => SectionView<PushData> {
  const snap = signal<PushSnapshot>(nativeApp.initialPush());
  const stop = nativeApp.onPush((s) => snap.set(s));
  cleanup(() => stop());
  return computed(() => toView<PushData>(snap()));
}
