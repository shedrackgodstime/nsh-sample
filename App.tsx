import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { Dashboard } from "./src/pages/Dashboard";
import { Diagnostics } from "./src/pages/Diagnostics";
import { nativeApp } from "./src/services/native";
import { Button } from "./src/ui/button";

mount(() => {
  const diagnosticsOpen = signal(false);
  const diagnosticsEnabled = nativeApp.diagnosticsEnabled();

  return (
    <Window id="main">
      <View class="relative flex-1">
        <Dashboard />
        <If when={diagnosticsEnabled && !diagnosticsOpen()}>
          <Button
            testID="open-diagnostics"
            class="absolute bottom-4 right-4 z-40 shadow-lg"
            variant="secondary"
            onPress={() => diagnosticsOpen.set(true)}
          >
            Debug
          </Button>
        </If>
        <If when={diagnosticsOpen()}>
          <Diagnostics onClose={() => diagnosticsOpen.set(false)} />
        </If>
      </View>
    </Window>
  );
});
