import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Screen } from "nsh-sample-native";
import { Button } from "../ui/button";
import { DataSlot, toSectionState } from "../ui/data-slot";
import { useActionError } from "../ui/action";
import { nativeApp } from "../services/native";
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
  // Operation failures are reported next to the control that
  // caused them (core's message verbatim); query failures live
  // in the section snapshot. Shared runner: see ui/action.ts.
  const { opError, act } = useActionError();

  const sections = () => [
    toSectionState(connectivity()),
    toSectionState(profile()),
    toSectionState(lessons()),
    toSectionState(bookmarks()),
  ];

  return (
    <View class="flex-1 gap-6 bg-background p-6">
      <View class="flex-row items-center justify-between gap-2">
        <Text class="text-2xl font-semibold text-foreground">Today</Text>
        <Button
          variant="ghost"
          size="sm"
          testID="sign-out"
          onPress={() => act(() => nativeApp.signOut())}
        >
          Sign out
        </Button>
      </View>

      <Screen sections={sections()}>
      <DataSlot testID="connectivity-section" snapshot={connectivity}>
        <Text class="text-sm text-muted-foreground">
          {connectivity().data?.label}
        </Text>
      </DataSlot>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Profile</Text>
        <DataSlot
          testID="profile-section"
          snapshot={profile}
          actionLabel="Refresh"
          onAction={() => act(() => nativeApp.refreshProfile())}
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
            onPress={() => act(() => nativeApp.saveProfile(name()))}
          >
            Save name
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Lessons</Text>
        <DataSlot
          testID="lessons-section"
          snapshot={lessons}
          actionLabel="Refresh"
          onAction={() => act(() => nativeApp.refreshLessons())}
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
                    onPress={() =>
                      act(() => nativeApp.toggleBookmark(lesson().id))
                    }
                  >
                    {lesson().bookmarked ? "Remove" : "Bookmark"}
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
            onPress={() => act(() => nativeApp.refreshLessons())}
          >
            Refresh lessons
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Bookmarks</Text>
        <DataSlot testID="bookmarks-section" snapshot={bookmarks}>
          <View class="gap-1">
            <Each of={bookmarks().data ?? []}>
              {(bookmark) => (
                <Text class="text-foreground">{bookmark().lessonId}</Text>
              )}
            </Each>
          </View>
        </DataSlot>
      </View>

      <If when={opError() != null}>
        <Text class="text-sm text-muted-foreground">{opError()}</Text>
      </If>
      </Screen>
    </View>
  );
}
