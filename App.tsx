import { mount, View } from "nsh";
import { Window } from "nsh/desktop";
import { Home } from "./src/pages/Home";

/**
 * Starter skin entry.
 *
 * Skin rules (template contract):
 * - This file owns layout/static labels only.
 * - No data, no state, no error/fallback/loading logic, no intents wired here.
 * - Data-bound generic components belong in the frozen Rust native extension;
 *   section content/intents are registered in core by opaque id.
 *
 * See `src/examples/` for quarantined demo screens (not the template pattern).
 */
mount(() => {
  return (
    <Window id="main">
      <View class="relative flex-1">
        <Home />
      </View>
    </Window>
  );
});
