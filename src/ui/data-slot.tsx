import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button } from "./button";
import type { Snapshot } from "../generated/wire";
import { useCopy } from "../generated/sections";

/**
 * The one section renderer. Policy lives here and nowhere else,
 * and every word it shows comes from the core snapshot.
 *
 * The snapshot type is generated from the core `QueryState<T>`
 * schema; `data` is a core fact. `Ready` hands the non-null data
 * to the render prop, so pages never see `T | null` and never
 * invent a fallback (`?.`, `?? []`).
 */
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
 * - unresolved/loading → skeleton in the section's own shell,
 *   plus the core message when present
 * - ready → children with non-null data, plus refreshing
 *   indicator and inline error from the snapshot — data never
 *   blanks
 * - empty → the core message (plus the refreshing indicator)
 * - error → core error text, and a ghost Retry only when the
 *   snapshot says a manual retry applies (`canRetry`)
 *
 * Features supply only: snapshot accessor, ready content, an
 * optional skeleton shape, and the retry intent.
 */
export function DataSlot<T>(props: {
  snapshot: () => Snapshot<T>;
  skeleton?: JSX.Element;
  onRetry?: () => void;
  testID?: string;
  class?: string;
  children: (data: () => T) => JSX.Element;
}) {
  const copy = useCopy();
  const view = () => props.snapshot();
  const status = () => view().status;
  // Core guarantees Ready carries data. One assertion, in the one
  // status owner, hands pages a non-null reactive accessor.
  const ready = () => view().data!;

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
                {copy().retryAction}
              </Button>
            </View>
          ) : null}
        </View>
      </If>

      <If when={status() === "ready"}>
        <View class={`${SHELL} gap-2`}>
          {props.children(ready)}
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
