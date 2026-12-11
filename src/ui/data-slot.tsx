import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button } from "./button";

/**
 * One section's complete display snapshot, as core publishes it.
 * `data` is present in every Ready state (including while
 * `refreshing` or after a failed refresh, when `error` is also
 * set). `message` is core's text for the current state (empty
 * explanation, loading/refreshing label) — rendered verbatim.
 */
// Single declaration of the status vocabulary: generated from
// core's Status enum via ext's PropEnum. Never re-declare it here.
import type { StatusValue } from "nsh-sample-native";

export type SectionStatus = StatusValue;

export interface SectionView<T> {
  status: SectionStatus;
  refreshing: boolean;
  canRetry: boolean;
  error: string | null;
  message: string | null;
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
 * - unresolved/loading → skeleton in the section's own shell
 *   (shape supplied by caller to match the ready layout, so the
 *   section neither grows nor collapses when data lands), plus
 *   the core message when present
 * - ready → children, plus refreshing indicator and inline error
 *   line from the snapshot — data never blanks
 * - empty → the core message (plus the refreshing indicator while
 *   a refresh runs — empty-with-refreshing must stay visible)
 * - error (no usable data) → core error text, and a small ghost
 *   Retry *only* when the snapshot says a manual retry applies
 *   (`canRetry`) — offline/auto-recovered failures never show one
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
  const status = () => view().status;

  return (
    <View testID={props.testID} class={props.class ?? ""}>
      <If when={status() === "unresolved" || status() === "loading"}>
        <View
          class={`${SHELL} gap-2`}
          role="progressbar"
          accessibilityLabel={view().message ?? undefined}
        >
          {props.skeleton ?? <DefaultSkeleton />}
          <If when={view().message != null}>
            <Text class="text-sm text-muted-foreground">{view().message}</Text>
          </If>
        </View>
      </If>

      <If when={status() === "empty"}>
        <View class={`${SHELL} gap-2`}>
          <If when={!view().refreshing && view().message != null}>
            <Text class="text-sm text-muted-foreground">{view().message}</Text>
          </If>
          <If when={view().refreshing}>
            <View class="flex-row items-center gap-2">
              <View class="size-2 rounded-full bg-primary" />
              <If when={view().message != null}>
                <Text class="text-sm text-muted-foreground">
                  {view().message}
                </Text>
              </If>
            </View>
          </If>
          <If when={view().error != null}>
            <Text class="text-sm text-destructive">{view().error}</Text>
          </If>
        </View>
      </If>

      <If when={status() === "error"}>
        <View
          role="alert"
          class={`${SHELL} border-destructive/20 bg-destructive/5 gap-3`}
        >
          <If when={view().error != null}>
            <Text class="text-sm text-foreground">{view().error}</Text>
          </If>
          <If when={view().message != null}>
            <Text class="text-sm text-muted-foreground">{view().message}</Text>
          </If>
          {props.onRetry && view().canRetry ? (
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

      <If when={status() === "ready"}>
        <View class={`${SHELL} gap-2`}>
          {props.children}
          <If when={!view().refreshing && view().message != null}>
            <Text class="text-sm text-muted-foreground">{view().message}</Text>
          </If>
          <If when={view().refreshing}>
            <View class="flex-row items-center gap-2">
              <View class="size-2 rounded-full bg-primary" />
              <If when={view().message != null}>
                <Text class="text-sm text-muted-foreground">
                  {view().message}
                </Text>
              </If>
            </View>
          </If>
          <If when={view().error != null}>
            <Text class="text-sm text-destructive">{view().error}</Text>
          </If>
        </View>
      </If>
    </View>
  );
}
