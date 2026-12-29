import { Text, View } from "nsh";
import { createNavStack, NavPage, NavStack } from "nsh/base";
import { Field, Section } from "../services/native";

type Route =
  | { kind: "home" }
  | { kind: "detail"; id: string; title: string };

/**
 * Template skin screen (example).
 *
 * Navigation is skin-owned: this file owns the NavStack, routes
 * and page composition. Section content/state/intents come from
 * core by opaque id; a row's nav target is an opaque section id
 * emitted by the frozen Section component and forwarded here as a
 * route. No routes, no navigation state, and no data live in core.
 */
export function Home() {
  const nav = createNavStack<Route>([{ kind: "home" }]);

  return (
    <NavStack state={nav}>
      {(route: Route) => {
        if (route.kind === "detail") {
          return (
            <NavPage title={route.title}>
              <View class="flex-1 gap-6 bg-background p-6">
                <Section id={route.id} testID="detail-section" />
              </View>
            </NavPage>
          );
        }
        return (
          <NavPage>
            <View class="flex-1 gap-6 bg-background p-6">
              <Text class="text-2xl font-semibold text-foreground">Today</Text>
              <Section
                id="lessons"
                title="Lessons"
                testID="lessons-section"
                onNavigate={(e: { value: string }) =>
                  nav.push({ kind: "detail", id: e.value, title: "Detail" })
                }
              />
              <Section id="profile" title="Profile" testID="profile-section" />
              <Section id="bookmarks" title="Bookmarks" testID="bookmarks-section" />
              <View class="gap-2">
                <Text class="text-base font-semibold text-foreground">Settings</Text>
                <Field form="settings" id="notifications" kind="toggle" label="Notifications" />
                <Field form="settings" id="digest" kind="toggle" label="Weekly digest" />
              </View>
            </View>
          </NavPage>
        );
      }}
    </NavStack>
  );
}
