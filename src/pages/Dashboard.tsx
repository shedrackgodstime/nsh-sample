import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { DataSlot } from "../ui/data-slot";
import { useActionError } from "../ui/action";
import { nativeApp } from "../services/native";
import {
  useBookmarks,
  useConnectivity,
  useLessons,
  useProfile,
  useCopy,
} from "../generated/sections";

/**
 * Sample dashboard proving the tunnel: each core query feeds one
 * generated section hook through DataSlot. Screens contain no
 * status logic and no fallbacks — loading/refreshing/empty/error
 * policy is DataSlot's; messages are core's; `Ready` data is
 * non-null by type.
 */
export function Dashboard() {
  const profile = useProfile();
  const lessons = useLessons();
  const bookmarks = useBookmarks();
  const connectivity = useConnectivity();
  const copy = useCopy();
  const name = signal("");
  // Operation failures are reported next to the control that
  // caused them (core's message verbatim); query failures live
  // in the section snapshot. Shared runner: see ui/action.ts.
  const { opError, act } = useActionError();

  return (
    <View class="flex-1 gap-6 bg-background p-6">
      <View class="flex-row items-center justify-between gap-2">
        <Text class="text-2xl font-semibold text-foreground">
          {copy().todayTitle}
        </Text>
        <Button
          variant="ghost"
          size="sm"
          testID="sign-out"
          onPress={() => act(() => nativeApp.signOut())}
        >
          {copy().signOutAction}
        </Button>
      </View>

      <DataSlot testID="connectivity-section" snapshot={connectivity}>
        {(current) => (
          <Text class="text-sm text-muted-foreground">{current().label}</Text>
        )}
      </DataSlot>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">
          {copy().profileTitle}
        </Text>
        <DataSlot
          testID="profile-section"
          snapshot={profile}
          onRetry={() => act(() => nativeApp.refreshProfile())}
          skeleton={
            <View class="gap-2">
              <View class="h-6 w-1/3 rounded bg-muted" />
              <View class="h-4 w-1/2 rounded bg-muted" />
            </View>
          }
        >
          {(value) => (
            <Text class="text-lg text-foreground">{value().name}</Text>
          )}
        </DataSlot>
        <View class="flex-row items-center gap-2">
          <Input
            testID="name-input"
            value={name()}
            onChange={({ value }) => name.set(value)}
            placeholder={copy().newNamePlaceholder}
          />
          <Button
            testID="save-name"
            size="sm"
            onPress={() => act(() => nativeApp.saveProfile(name()))}
          >
            {copy().saveNameAction}
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">
          {copy().lessonsTitle}
        </Text>
        <DataSlot
          testID="lessons-section"
          snapshot={lessons}
          onRetry={() => act(() => nativeApp.refreshLessons())}
        >
          {(items) => (
            <View class="gap-2">
              <Each of={items}>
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
                      {lesson().bookmarked
                        ? copy().unbookmarkAction
                        : copy().bookmarkAction}
                    </Button>
                  </View>
                )}
              </Each>
            </View>
          )}
        </DataSlot>
        <View class="flex-row">
          <Button
            variant="secondary"
            size="sm"
            testID="refresh-lessons"
            disabled={lessons().refreshing}
            onPress={() => act(() => nativeApp.refreshLessons())}
          >
            {copy().refreshLessonsAction}
          </Button>
        </View>
      </View>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">
          {copy().bookmarksTitle}
        </Text>
        <DataSlot testID="bookmarks-section" snapshot={bookmarks}>
          {(items) => (
            <View class="gap-1">
              <Each of={items}>
                {(bookmark) => (
                  <Text class="text-foreground">{bookmark().lessonId}</Text>
                )}
              </Each>
            </View>
          )}
        </DataSlot>
      </View>

      <If when={opError() != null}>
        <Text class="text-sm text-destructive">{opError()}</Text>
      </If>
    </View>
  );
}
