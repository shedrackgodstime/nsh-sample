import { computed, signal, Text, View } from "nsh";
import { Button } from "../ui/button";
import { DataSlot } from "../ui/data-slot";
import {
  useBookmarks,
  useConnectivity,
  useDiagnostics,
  useLessons,
  useProfile,
  usePush,
} from "../services/sections";

type DiagnosticsTab =
  | "overview"
  | "query"
  | "repository"
  | "runtime"
  | "events"
  | "performance";

// Tab ids for the three category tabs ARE the generated category
// union values: filtering compares typed unions, never literals
// re-declared in TS.
const TABS: { id: DiagnosticsTab; label: string }[] = [
  { id: "overview", label: "Overview" },
  { id: "query", label: "Queries" },
  { id: "repository", label: "Repository" },
  { id: "runtime", label: "Runtime" },
  { id: "events", label: "Events" },
  { id: "performance", label: "Performance" },
];

export function Diagnostics(props: { onClose: () => void }) {
  const selected = signal<DiagnosticsTab>("overview");
  const diagnostics = useDiagnostics();
  const profile = useProfile();
  const lessons = useLessons();
  const bookmarks = useBookmarks();
  const connectivity = useConnectivity();
  const push = usePush();

  const visibleEvents = computed(() => {
    const all = diagnostics().data ?? [];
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

      <If when={selected() === "overview" || selected() === "query"}>
        <View class="gap-2 rounded-lg border border-border p-3">
          <Text class="font-semibold text-foreground">Current query state</Text>
          <Text class="text-sm text-muted-foreground">
            Profile: {profile().status}
          </Text>
          <If when={profile().error != null}>
            <Text class="text-sm text-destructive">{profile().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            Lessons: {lessons().status}
          </Text>
          <If when={lessons().error != null}>
            <Text class="text-sm text-destructive">{lessons().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            Bookmarks: {bookmarks().status}
          </Text>
          <If when={bookmarks().error != null}>
            <Text class="text-sm text-destructive">{bookmarks().error}</Text>
          </If>
          <Text class="text-sm text-muted-foreground">
            Connectivity: {connectivity().data?.label ?? connectivity().status}
          </Text>
          <If when={push().data?.token != null}>
            <Text class="text-sm text-muted-foreground">
              Push token registered
            </Text>
          </If>
          <If when={push().data?.registrationError != null}>
            <Text class="text-sm text-destructive">
              {push().data?.registrationError}
            </Text>
          </If>
          <If when={push().data?.lastPress != null}>
            <Text class="text-sm text-muted-foreground">
              Last press: {push().data?.lastPress?.id}
            </Text>
          </If>
          <If when={push().data?.lastNotification != null}>
            <Text class="text-sm text-muted-foreground">
              Last notification: {push().data?.lastNotification?.id}
            </Text>
          </If>
        </View>
      </If>

      <If when={selected() === "overview"}>
        <If when={(diagnostics().data?.length ?? 0) > 0}>
          <Text class="text-sm text-muted-foreground">
            {diagnostics().data!.length} recent event(s) retained.
          </Text>
        </If>
      </If>

      <View class="min-h-0 flex-1 gap-2 overflow-y-auto">
        <DataSlot snapshot={diagnostics}>
          <View class="gap-2">
            <Each of={visibleEvents()}>
              {(event) => (
                <View class="gap-1 rounded-lg border border-border p-3">
                  <Text class="text-sm font-medium text-foreground">
                    #{event().sequence} · {event().category} /{" "}
                    {event().operation}
                  </Text>
                  <Text class="text-xs text-muted-foreground">
                    {event().outcome} · +{event().elapsedMs} ms
                  </Text>
                  <If when={event().durationMs != null}>
                    <Text class="text-xs text-muted-foreground">
                      Duration: {event().durationMs} ms
                    </Text>
                  </If>
                  <If when={event().changedKeys.length > 0}>
                    <Text class="text-xs text-muted-foreground">
                      Changed: {event().changedKeys.join(", ")}
                    </Text>
                  </If>
                </View>
              )}
            </Each>
          </View>
        </DataSlot>
      </View>
    </View>
  );
}
