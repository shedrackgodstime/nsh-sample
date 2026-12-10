import { computed, signal, Text, View } from "nsh";
import { Button } from "../ui/button";
import {
  useBookmarks,
  useConnectivity,
  useDiagnostics,
  useLessons,
  useProfile,
} from "../services/sections";

type DiagnosticsTab =
  | "overview"
  | "queries"
  | "repository"
  | "runtime"
  | "events"
  | "performance";

const TABS: { id: DiagnosticsTab; label: string }[] = [
  { id: "overview", label: "Overview" },
  { id: "queries", label: "Queries" },
  { id: "repository", label: "Repository" },
  { id: "runtime", label: "Runtime" },
  { id: "events", label: "Events" },
  { id: "performance", label: "Performance" },
];

export function Diagnostics(props: { onClose: () => void }) {
  const selected = signal<DiagnosticsTab>("overview");
  const events = useDiagnostics();
  const profile = useProfile();
  const lessons = useLessons();
  const bookmarks = useBookmarks();
  const connectivity = useConnectivity();

  const visibleEvents = computed(() => {
    const all = events();
    if (all == null) return null;
    const tab = selected();
    const filtered =
      tab === "repository" || tab === "runtime" || tab === "queries"
        ? all.filter((event) => {
            const category =
              tab === "queries"
                ? "query"
                : tab === "repository"
                  ? "repository"
                  : "runtime";
            return event.category === category;
          })
        : tab === "performance"
          ? all.filter((event) => event.durationMs != null)
          : all;
    return (tab === "overview" ? filtered.slice(-6) : filtered.slice(-40))
      .slice()
      .reverse();
  });

  return (
    <View
      testID="diagnostics-page"
      class="absolute inset-0 z-50 flex-1 gap-4 bg-background p-4"
    >
      <View class="flex-row items-center justify-between gap-4">
        <View class="gap-1">
          <Text class="text-xl font-semibold text-foreground">
            Application diagnostics
          </Text>
          <Text class="text-xs text-muted-foreground">
            Bounded app events; no record payloads or raw error text.
          </Text>
        </View>
        <Button
          testID="close-diagnostics"
          variant="secondary"
          size="sm"
          onPress={props.onClose}
        >
          Close
        </Button>
      </View>

      <View class="flex-row flex-wrap gap-2">
        <Each of={TABS}>
          {(tab) => (
            <Button
              testID={`diagnostics-tab-${tab().id}`}
              variant={selected() === tab().id ? "primary" : "secondary"}
              size="sm"
              onPress={() => selected.set(tab().id)}
            >
              {tab().label}
            </Button>
          )}
        </Each>
      </View>

      <If when={selected() === "overview" || selected() === "queries"}>
        <View class="gap-2 rounded-lg border border-border p-3">
          <Text class="font-semibold text-foreground">Current query state</Text>
          <Text class="text-sm text-muted-foreground">
            Profile: {profile().status}
            {profile().error != null ? " (error present)" : ""}
          </Text>
          <Text class="text-sm text-muted-foreground">
            Lessons: {lessons().status}
            {lessons().error != null ? " (error present)" : ""}
          </Text>
          <Text class="text-sm text-muted-foreground">
            Bookmarks: {bookmarks().status}
            {bookmarks().error != null ? " (error present)" : ""}
          </Text>
          <Text class="text-sm text-muted-foreground">
            Connectivity: {connectivity().data?.label ?? connectivity().status}
          </Text>
        </View>
      </If>

      <If when={selected() === "overview"}>
        <Text class="text-sm text-muted-foreground">
          {events() == null
            ? "Diagnostics feed initializing."
            : `${events()!.length} recent event(s) retained.`}
        </Text>
      </If>

      <View class="min-h-0 flex-1 gap-2 overflow-y-auto">
        <If when={visibleEvents() == null}>
          <Text class="text-sm text-muted-foreground">
            Diagnostics feed is initializing.
          </Text>
        </If>
        <If when={visibleEvents() != null && visibleEvents()!.length === 0}>
          <Text class="text-sm text-muted-foreground">
            No events recorded for this view yet.
          </Text>
        </If>
        <If when={visibleEvents() != null}>
          <Each of={visibleEvents()!}>
            {(event) => (
              <View class="gap-1 rounded-lg border border-border p-3">
                <Text class="text-sm font-medium text-foreground">
                  #{event().sequence} · {event().category} / {event().operation}
                </Text>
                <Text class="text-xs text-muted-foreground">
                  {event().outcome} · +{event().elapsedMs} ms
                  {event().durationMs == null
                    ? ""
                    : ` · ${event().durationMs} ms`}
                </Text>
                <If when={event().changedKeys.length > 0}>
                  <Text class="text-xs text-muted-foreground">
                    Changed: {event().changedKeys.join(", ")}
                  </Text>
                </If>
              </View>
            )}
          </Each>
        </If>
      </View>
    </View>
  );
}
