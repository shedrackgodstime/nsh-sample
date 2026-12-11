import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { Diagnostics } from "./src/pages/Diagnostics";
import { nativeApp } from "./src/services/native";
import { useSession, useCopy } from "./src/generated/sections";
import { Button } from "./src/ui/button";
import { SessionGate } from "./src/ui/session-gate";

// The shell owns no state policy: SessionGate maps the core session
// snapshot to a page, and each section owns its own DataSlot.
mount(() => {
  const session = useSession();
  const copy = useCopy();
  const diagnosticsOpen = signal(false);
  const diagnosticsEnabled = nativeApp.diagnosticsEnabled();

  return (
    <Window id="main">
      <View class="relative flex-1">
        <SessionGate session={session} />
        <If when={diagnosticsEnabled && !diagnosticsOpen()}>
          <Button
            testID="open-diagnostics"
            class="absolute bottom-4 right-4 z-40 shadow-lg"
            variant="secondary"
            onPress={() => diagnosticsOpen.set(true)}
          >
            {copy().debugAction}
          </Button>
        </If>
        <If when={diagnosticsOpen()}>
          <Diagnostics onClose={() => diagnosticsOpen.set(false)} />
        </If>
      </View>
    </Window>
  );
});
