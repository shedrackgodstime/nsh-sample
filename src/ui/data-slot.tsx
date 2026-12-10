import type { JSX } from "nsh";
import { Text, View } from "nsh";
import { Button } from "./button";

/**
 * One section's complete display snapshot, as core publishes it.
 * `data` is present in every Ready state (including while
 * `refreshing` or after a failed refresh, when `error` is also set).
 */
export type SectionStatus = "unresolved" | "loading" | "ready" | "empty" | "error";

export interface SectionView<T> {
  status: SectionStatus;
  refreshing: boolean;
  error: string | null;
  message: string | null;
  data: T | null;
}

const UNRESOLVED: SectionView<never> = {
  status: "unresolved",
  refreshing: false,
  error: null,
  message: null,
  data: null,
};

function DefaultSkeleton() {
  return (
    <View class="gap-2" role="progressbar" accessibilityLabel="Loading">
      <View class="h-4 w-full rounded bg-muted" />
      <View class="h-4 w-5/6 rounded bg-muted" />
      <View class="h-4 w-2/3 rounded bg-muted" />
    </View>
  );
}

/**
 * The one section renderer. Policy lives here and nowhere else:
 *
 * - unresolved/loading → skeleton (shape may be passed, timing may not)
 * - ready → children, plus a refreshing row while refreshing and an
 *   inline error line when a refresh failed — data never blanks
 * - empty → the Rust-owned message, nothing else
 * - error (no usable data) → the Rust error message + Retry
 *
 * Features supply only: the section's snapshot accessor, the ready
 * content, an optional skeleton shape, and the retry action.
 * There are deliberately no loading/empty/error override slots:
 * divergent per-section policy was the utmelab failure mode.
 */
export function DataSlot<T>(props: {
  snapshot: () => SectionView<T> | undefined;
  skeleton?: JSX.Element;
  onRetry?: () => void;
  testID?: string;
  class?: string;
  children: JSX.Element;
}) {
  const view = () => props.snapshot() ?? (UNRESOLVED as SectionView<T>);
  const status = () => view().status;

  return (
    <View testID={props.testID} class={props.class ?? ""}>
      <If when={status() === "unresolved" || status() === "loading"}>
        {props.skeleton ?? <DefaultSkeleton />}
      </If>

      <If when={status() === "empty"}>
        <View class="rounded-lg border border-dashed border-border p-4">
          <Text class="text-sm text-muted-foreground">
            {view().message ?? "Nothing here yet"}
          </Text>
        </View>
      </If>

      <If when={status() === "error"}>
        <View
          role="alert"
          class="gap-3 rounded-lg border border-destructive/20 bg-destructive/5 p-4"
        >
          <Text class="text-sm text-foreground">
            {view().error ?? view().message ?? "Something went wrong"}
          </Text>
          {props.onRetry ? (
            <View class="flex-row">
              <Button
                variant="secondary"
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
        <View class="gap-2">
          {props.children}
          <If when={view().refreshing}>
            <View
              class="flex-row items-center gap-2"
              accessibilityLabel="Refreshing"
            >
              <View class="size-2 rounded-full bg-primary" />
              <Text class="text-sm text-muted-foreground">Refreshing</Text>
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
