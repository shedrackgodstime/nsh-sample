import { signal, Text, View } from "nsh";
import { Button } from "../ui/button";
import { DataSlot } from "../ui/data-slot";
import type { DiagnosticEvent, UiCopy } from "../generated/wire";
import {
  useBookmarks,
  useConnectivity,
  useCopy,
  useDiagnostics,
  useLessons,
  useProfile,
  usePush,
} from "../generated/sections";

type DiagnosticsTab =
  | "overview"
  | "query"
  | "repository"
  | "runtime"
  | "events"
  | "performance";

// Tab ids for the three category tabs ARE the generated category
// union values: filtering compares typed unions, never literals
// re-declared in TS. Labels come from the core copy section.
const TABS: DiagnosticsTab[] = [
  "overview",
  "query",
  "repository",
  "runtime",
  "events",
  "performance",
];

function tabLabel(copy: UiCopy, id: DiagnosticsTab): string {
  const labels: Record<DiagnosticsTab, string> = {
    overview: copy.tabOverview,
    query: copy.tabQueries,
    repository: copy.tabRepository,
    runtime: copy.tabRuntime,
    events: copy.tabEvents,
    performance: copy.tabPerformance,
  };
  return labels[id];
}

export function Diagnostics(props: { onClose: () => void }) {
  const selected = signal<DiagnosticsTab>("overview");
  const copy = useCopy();
  const diagnostics = useDiagnostics();
  const profile = useProfile();
  const lessons = useLessons();
  const bookmarks = useBookmarks();
  const connectivity = useConnectivity();
  const push = usePush();

  const visibleEvents = (all: ReadonlyArray<DiagnosticEvent>) => {
    const tab = selected();
    const filtered =
      tab === "query" || tab === "repository" || tab === "runtime"
        ? all.filter((event) => event.category === tab)
        : tab === "performance"
          ? all.filter((event) => event.durationMs != null)
          : all;
    return (tab === "overview" ? filtered.slice(-6) : filtered.slice(-40))
      .slice()
      .reverse();
  };

  return (
    <View
      testID="diagnostics-page"
      class="absolute inset-0 z-50 flex-1 gap-4 bg-background p-4"
    >
      <View class="flex-row items-center justify-between gap-4">
        <View class="gap-1">
          <Text class="text-xl font-semibold text-foreground">
            {copy().diagnosticsTitle}
          </Text>
          <Text class="text-xs text-muted-foreground">
            {copy().diagnosticsSubtitle}
          </Text>
        </View>
        <Button
          testID="close-diagnostics"
          variant="secondary"
          size="sm"
          onPress={props.onClose}
        >
          {copy().closeAction}
        </Button>
      </View>

      <View class="flex-row flex-wrap gap-2">
        <Each of={TABS}>
          {(tab) => (
            <Button
              testID={`diagnostics-tab-${tab()}`}
              variant={selected() === tab() ? "primary" : "secondary"}
              size="sm"
              onPress={() => selected.set(tab())}
            >
              {tabLabel(copy(), tab())}
            </Button>
          )}
        </Each>
      </View>

      <If when={selected() === "overview" || selected() === "query"}>
        <View class="gap-2 rounded-lg border border-border p-3">
          <Text class="font-semibold text-foreground">
            {copy().currentQueryState}
          </Text>
          <Text class="text-sm text-muted-foreground">
            {copy().queryStateProfile}: {profile().status}
          </Text>
          <If when={profile().error != null}>
            <Text class="text-sm text-destructive">{profile().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            {copy().queryStateLessons}: {lessons().status}
          </Text>
          <If when={lessons().error != null}>
            <Text class="text-sm text-destructive">{lessons().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            {copy().queryStateBookmarks}: {bookmarks().status}
          </Text>
          <If when={bookmarks().error != null}>
            <Text class="text-sm text-destructive">{bookmarks().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            {copy().queryStateConnectivity}:{" "}
            {connectivity().data?.label ?? connectivity().status}
          </Text>
          <If when={push().data?.token != null}>
            <Text class="text-sm text-muted-foreground">
              {copy().pushTokenRegistered}
            </Text>
          </If>
          <If when={push().data?.registrationError != null}>
            <Text class="text-sm text-destructive">
              {push().data?.registrationError}
            </Text>
          </If>
          <If when={push().data?.lastPress != null}>
            <Text class="text-sm text-muted-foreground">
              {copy().lastPressPrefix}: {push().data?.lastPress?.id}
            </Text>
          </If>
          <If when={push().data?.lastNotification != null}>
            <Text class="text-sm text-muted-foreground">
              {copy().lastNotificationPrefix}:{" "}
              {push().data?.lastNotification?.id}
            </Text>
          </If>
        </View>
      </If>

      <View class="min-h-0 flex-1 gap-2 overflow-y-auto">
        <DataSlot snapshot={diagnostics}>
          {(events) => (
            <View class="gap-2">
              <Each of={() => visibleEvents(events())}>
                {(event) => (
                  <View class="gap-1 rounded-lg border border-border p-3">
                    <Text class="text-sm font-medium text-foreground">
                      #{event().sequence} · {event().category} /{" "}
                      {event().operation}
                    </Text>
                    <Text class="text-xs text-muted-foreground">
                      {event().outcome} · +{event().elapsedMs}{" "}
                      {copy().millisecondsUnit}
                    </Text>
                    <If when={event().durationMs != null}>
                      <Text class="text-xs text-muted-foreground">
                        {copy().durationPrefix}: {event().durationMs}{" "}
                        {copy().millisecondsUnit}
                      </Text>
                    </If>
                    <If when={event().changedKeys.length > 0}>
                      <Text class="text-xs text-muted-foreground">
                        {copy().changedPrefix}:{" "}
                        {event().changedKeys.join(", ")}
                      </Text>
                    </If>
                  </View>
                )}
              </Each>
            </View>
          )}
        </DataSlot>
      </View>
    </View>
  );
}
