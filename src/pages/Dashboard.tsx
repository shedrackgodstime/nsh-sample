import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { DataSlot } from "../ui/data-slot";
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
  const opError = signal<string | null>(null);

  // Operation failures (writes) are reported next to the control
  // that caused them; query failures live in the section snapshot.
  const act = (fn: () => void) => {
    try {
      fn();
      opError.set(null);
    } catch (e) {
      opError.set(e instanceof Error ? e.message : String(e));
    }
  };

  return (
    <View class="flex-1 gap-6 bg-background p-6">
      <Text class="text-2xl font-semibold text-foreground">Today</Text>

      <DataSlot testID="connectivity-section" snapshot={connectivity}>
        <Text class="text-sm text-muted-foreground">
          {connectivity().data?.online
            ? `Online · ${connectivity().data?.kind}`
            : "Offline"}
        </Text>
      </DataSlot>

      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Profile</Text>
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
          onRetry={() => act(() => nativeApp.refreshLessons())}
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
                      act(() => {
                        const bookmarked = bookmarks().data?.some(
                          (b) => b.lessonId === lesson().id,
                        );
                        if (bookmarked) {
                          nativeApp.removeBookmark(lesson().id);
                        } else {
                          nativeApp.bookmarkLesson(lesson().id);
                        }
                      })
                    }
                  >
                    {bookmarks().data?.some((b) => b.lessonId === lesson().id)
                      ? "Remove"
                      : "Bookmark"}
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
            <Text class="text-sm text-muted-foreground">
              {`${bookmarks().data?.length ?? 0} bookmark(s)`}
            </Text>
            <Each of={bookmarks().data ?? []}>
              {(bookmark) => (
                <Text class="text-foreground">{bookmark().lessonId}</Text>
              )}
            </Each>
          </View>
        </DataSlot>
      </View>

      <If when={opError() != null}>
        <Text class="text-sm text-destructive">{opError()}</Text>
      </If>
    </View>
  );
}
