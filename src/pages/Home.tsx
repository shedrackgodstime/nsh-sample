import { Text, View } from "nsh";
import { Field, Section } from "../services/native";

/**
 * Template skin screen.
 *
 * This file owns layout and static labels only. Sections are
 * generic Rust components placed by opaque core id: all data,
 * state policy (loading/empty/unavailable), row rendering and
 * intents live in core + the frozen native components. This page
 * reads no data, holds no state, and invents no messages.
 */
export function Home() {
  return (
    <View class="flex-1 gap-6 bg-background p-6">
      <Text class="text-2xl font-semibold text-foreground">Today</Text>
      <Section id="lessons" title="Lessons" testID="lessons-section" />
      <Section id="profile" title="Profile" testID="profile-section" />
      <Section id="bookmarks" title="Bookmarks" testID="bookmarks-section" />
      <View class="gap-2">
        <Text class="text-base font-semibold text-foreground">Settings</Text>
        <Field form="settings" id="notifications" kind="toggle" label="Notifications" />
        <Field form="settings" id="digest" kind="toggle" label="Weekly digest" />
      </View>
    </View>
  );
}
