import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { ActionNotice, DataSlot, nativeApp, Screen } from "../services/native";
import {
  useBookmarks,
  useConnectivity,
  useLessons,
  useProfile,
} from "../services/sections";

/**
 * Sample dashboard proving the tunnel: three independent sections,
 * each fed by one core query snapshot through DataSlot. Screens
 * contain no status logic — loading/refreshing/empty/error policy
 * is DataSlot's; messages are core's.
 */
export function Dashboard() {
  const profile = useProfile();
  const lessons = useLessons();
  const bookmarks = useBookmarks();
  const connectivity = useConnectivity();
  const name = signal("");
  // Intent lifecycle is Rust-owned (ActionRunner signals); TSX only
  // calls it and renders the Rust ActionNotice from its accessors.
  const action = nativeApp.newAction();

  return (
    <View class="flex-1 gap-6 bg-background p-6">
      <View class="flex-row items-center justify-between gap-2">
        <Text class="text-2xl font-semibold text-foreground">Today</Text>
        <Button
          variant="ghost"
          size="sm"
          testID="sign-out"
          onPress={() => { void action.run(() => nativeApp.signOut()); }}
        >
          Sign out
        </Button>
      </View>

      <Screen sections={[connectivity(), profile(), lessons(), bookmarks()]}>
      <DataSlot testID="connectivity-section" snapshot={connectivity()}>
        <Text class="text-sm text-muted-foreground">
          {connectivity().data?.label}
        </Text>
      </DataSlot>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Profile</Text>
        <DataSlot
          testID="profile-section"
          snapshot={profile()}
          actionLabel="Refresh"
          onAction={() => { void action.run(() => nativeApp.refreshProfile()); }}
        >
          <Text class="text-lg text-foreground">{profile().data?.name}</Text>
        </DataSlot>
        <View class="flex-row items-center gap-2">
          <Input
            testID="name-input"
            value={name()}
            onChange={({ value }) => name.set(value)}
            placeholder="New name"
          />
          <Button
            testID="save-name"
            size="sm"
            onPress={() => { void action.run(() => nativeApp.saveProfile(name())); }}
          >
            Save name
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Lessons</Text>
        <DataSlot
          testID="lessons-section"
          snapshot={lessons()}
          actionLabel="Refresh"
          onAction={() => { void action.run(() => nativeApp.refreshLessons()); }}
        >
          <View class="gap-2">
            <Each of={lessons().data ?? []}>
              {(lesson) => (
                <View class="flex-row items-center justify-between gap-2">
                  <Text class="text-foreground">{lesson().title}</Text>
                  <Button
                    variant="ghost"
                    size="sm"
                    testID={`bookmark-${lesson().id}`}
                    onPress={() => {
                      void action.run(() => nativeApp.toggleBookmark(lesson().id));
                    }}
                  >
                    {lesson().actionLabel}
                  </Button>
                </View>
              )}
            </Each>
          </View>
        </DataSlot>
        <View class="flex-row">
          <Button
            variant="secondary"
            size="sm"
            testID="refresh-lessons"
            disabled={lessons().refreshing}
            onPress={() => { void action.run(() => nativeApp.refreshLessons()); }}
          >
            Refresh lessons
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Bookmarks</Text>
        <DataSlot testID="bookmarks-section" snapshot={bookmarks()}>
          <View class="gap-1">
            <Each of={bookmarks().data ?? []}>
              {(bookmark) => (
                <Text class="text-foreground">{bookmark().lessonId}</Text>
              )}
            </Each>
          </View>
        </DataSlot>
      </View>

      <ActionNotice state={action.state()} messageKey={action.messageKey() ?? undefined} />
      </Screen>
    </View>
  );
}
