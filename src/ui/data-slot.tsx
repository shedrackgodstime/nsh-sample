import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button } from "./button";

/**
 * One section's complete display snapshot, as core publishes it
 * (`app-model` query-state contract). `data` is present whenever usable
 * content exists — including while refreshing or after a deferred
 * refresh (then `problem` carries the typed outcome; there is no
 * raw error string to show). `messageKey` is core's text for the
 * current state (empty explanation, ready count line) — rendered
 * verbatim.
 */
// Single declaration of the snapshot vocabularies: generated from
// core's enums via ext's PropEnum. Never re-declare them here.
import type {
  ActivityValue,
  AvailabilityValue,
  FreshnessValue,
  OriginValue,
  ProblemValue,
  RecoveryValue,
} from "nsh-sample-native";

export type { ActivityValue, AvailabilityValue, ProblemValue, RecoveryValue };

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

const SHELL = "rounded-lg border border-border p-4";

function DefaultSkeleton() {
  return (
    <View class="gap-2">
      <View class="h-4 w-full rounded bg-muted" />
      <View class="h-4 w-5/6 rounded bg-muted" />
      <View class="h-4 w-2/3 rounded bg-muted" />
    </View>
  );
}

/**
 * The one section renderer. Policy lives here and nowhere else,
 * and every word it shows comes from the core snapshot:
 *
 * - no data yet, no problem (unresolved/loading) → skeleton in the
 *   section's own shell (shape supplied by caller to match the
 *   ready layout, so the section neither grows nor collapses when
 *   data lands), plus the core message when present
 * - usable data → children, plus refreshing indicator while a
 *   refresh runs and the core message when idle — data never blanks
 * - authoritatively empty → the core message (plus the refreshing
 *   indicator while a refresh runs — empty-with-refreshing must
 *   stay visible)
 * - no data with a typed problem → calm unavailable panel with
 *   the core message when present; a Retry affordance only when
 *   the snapshot's recovery says a user action is the safe path
 *   (`userActionSafe`) — auto-recovery states never show one
 *
 * Features supply only: snapshot accessor, ready content, an
 * optional skeleton shape, and the retry intent. There are no
 * loading/empty/error override slots and no fallback copy.
 * "Retry" is presentation chrome (the user intent's label), not
 * an app message — the only literal this file owns.
 */
export function DataSlot<T>(props: {
  snapshot: () => SectionView<T>;
  skeleton?: JSX.Element;
  onRetry?: () => void;
  testID?: string;
  class?: string;
  children: JSX.Element;
}) {
  const view = () => props.snapshot();
  const hasData = () =>
    view().data != null &&
    (view().availability === "full" || view().availability === "partial");
  const isLoading = () =>
    view().availability === "none" && view().problem === "none";
  const isUnavailable = () =>
    view().availability === "none" && view().problem !== "none";

  return (
    <View testID={props.testID} class={props.class ?? ""}>
      <If when={isLoading()}>
        <View
          class={`${SHELL} gap-2`}
          role="progressbar"
          accessibilityLabel={view().messageKey ?? undefined}
        >
          {props.skeleton ?? <DefaultSkeleton />}
          <If when={view().messageKey != null}>
            <Text class="text-sm text-muted-foreground">
              {view().messageKey}
            </Text>
          </If>
        </View>
      </If>

      <If when={view().availability === "empty"}>
        <View class={`${SHELL} gap-2`}>
          <If when={!view().refreshing && view().messageKey != null}>
            <Text class="text-sm text-muted-foreground">
              {view().messageKey}
            </Text>
          </If>
          <If when={view().refreshing}>
            <View class="flex-row items-center gap-2">
              <View class="size-2 rounded-full bg-primary" />
              <If when={view().messageKey != null}>
                <Text class="text-sm text-muted-foreground">
                  {view().messageKey}
                </Text>
              </If>
            </View>
          </If>
        </View>
      </If>

      <If when={isUnavailable()}>
        <View
          role="alert"
          class={`${SHELL} border-destructive/20 bg-destructive/5 gap-3`}
        >
          <If when={view().messageKey != null}>
            <Text class="text-sm text-foreground">{view().messageKey}</Text>
          </If>
          {props.onRetry && view().recovery === "userActionSafe" ? (
            <View class="flex-row">
              <Button
                variant="ghost"
                size="sm"
                disabled={view().refreshing}
                onPress={() => props.onRetry?.()}
              >
                Retry
              </Button>
            </View>
          ) : null}
        </View>
      </If>

      <If when={hasData()}>
        <View class={`${SHELL} gap-2`}>
          {props.children}
          <If when={view().activity === "idle" && view().messageKey != null}>
            <Text class="text-sm text-muted-foreground">
              {view().messageKey}
            </Text>
          </If>
          <If when={view().refreshing}>
            <View class="flex-row items-center gap-2">
              <View class="size-2 rounded-full bg-primary" />
            </View>
          </If>
        </View>
      </If>
    </View>
  );
}
