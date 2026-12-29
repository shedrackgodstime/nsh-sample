import type { JSX } from "nsh";
import { DataSlot as RustDataSlot } from "nsh-sample-native";
import type {
  ActivityValue,
  AvailabilityValue,
  FreshnessValue,
  OriginValue,
  ProblemValue,
  RecoveryValue,
} from "nsh-sample-native";

export type { ActivityValue, AvailabilityValue, ProblemValue, RecoveryValue };

export type EmptyKindValue = "noData" | "noResults" | "notConfigured";

export interface SectionStateSummary {
  hasUsableData: boolean;
  loadingInitial: boolean;
  empty: boolean;
  locked: boolean;
  offlineUnavailable: boolean;
  unavailable: boolean;
}

/** Mechanical mapping only (no policy/UI decisions beyond contract classification). */
export function toSectionState<T>(
  snapshot: SectionView<T>,
  opts?: { locked?: boolean },
): SectionStateSummary {
  const locked = opts?.locked ?? false;
  const hasUsableData =
    snapshot.data != null &&
    (snapshot.availability === "full" || snapshot.availability === "partial");
  const loadingInitial =
    !locked && !hasUsableData && snapshot.availability === "none" && snapshot.problem === "none";
  const empty = !locked && !hasUsableData && snapshot.availability === "empty";
  const offlineUnavailable =
    !locked &&
    !hasUsableData &&
    snapshot.availability === "none" &&
    snapshot.problem === "offlineNoLocalData";
  const unavailable =
    !locked &&
    !hasUsableData &&
    ((snapshot.availability === "none" && snapshot.problem !== "none" && snapshot.problem !== "offlineNoLocalData") ||
      snapshot.availability === "full" ||
      snapshot.availability === "partial");
  return { hasUsableData, loadingInitial, empty, locked, offlineUnavailable, unavailable };
}

/**
 * TS mirror of a core query snapshot (no policy). Rendering policy lives in the
 * Rust `DataSlot` component exported by `nsh-sample-native`.
 */
export interface SectionView<T> {
  availability: AvailabilityValue;
  freshness: FreshnessValue;
  activity: ActivityValue;
  problem: ProblemValue;
  recovery: RecoveryValue;
  origin: OriginValue;
  messageKey: string | null;
  /** Derived in the services mirror: a load/refresh is running. */
  refreshing: boolean;
  data: T | null;
}

/**
 * Thin adapter (NO POLICY): maps a SectionView snapshot to the Rust DataSlot.
 * All rendering decisions are in Rust. No raw error / no retry-default / no
 * content-blanking paths exist here.
 */
export function DataSlot<T>(props: {
  snapshot: () => SectionView<T>;
  /** Host classification when the snapshot is authoritatively empty. */
  emptyKind?: EmptyKindValue;
  /** Prerequisite/permission/setup gate (calm locked state, not error). */
  locked?: boolean;
  lockedReasonKey?: string;
  /** Contextual recovery action label. Shown only by Rust when recovery is userActionSafe. */
  actionLabel?: string;
  onAction?: () => void;
  testID?: string;
  class?: string;
  children: JSX.Element;
}) {
  const view = () => props.snapshot();
  const hasData = () =>
    view().data != null &&
    (view().availability === "full" || view().availability === "partial");

  return (
    <RustDataSlot
      availability={view().availability}
      activity={view().activity}
      problem={view().problem}
      recovery={view().recovery}
      messageKey={view().messageKey ?? undefined}
      refreshing={view().refreshing}
      hasData={hasData()}
      emptyKind={props.emptyKind ?? "noData"}
      locked={props.locked ?? false}
      lockedReasonKey={props.lockedReasonKey}
      actionLabel={props.actionLabel}
      onAction={props.onAction}
    >
      {props.children}
    </RustDataSlot>
  );
}
