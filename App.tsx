import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { Home } from "./src/pages/Home";
import { Login } from "./src/pages/Login";
import { SectionGate } from "./src/services/native";

/**
 * Starter skin entry.
 *
 * Skin rules (template contract):
 * - This file owns layout/static labels only.
 * - No data, no state, no error/fallback/loading logic, no intents wired here.
 * - Page selection is core state: the frozen Rust SectionGate shows
 *   Home iff the core "session" section has usable content, else Login.
 * - Data-bound generic components belong in the frozen Rust native extension;
 *   section content/intents are registered in core by opaque id.
 */
mount(() => {
  return (
    <Window id="main">
      <View class="relative flex-1">
        <SectionGate id="session" present={<Home />} absent={<Login />} />
      </View>
    </Window>
  );
});
