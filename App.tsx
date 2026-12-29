import { mount, signal, View } from "nsh";
import { Window } from "nsh/desktop";
import { Dashboard } from "./src/pages/Dashboard";
import { Diagnostics } from "./src/pages/Diagnostics";
import { LoginPage } from "./src/pages/Login";
import { Gate, nativeApp } from "./src/services/native";
import { useSession } from "./src/services/sections";
import { Button } from "./src/ui/button";

// The shell owns no startup sequencing: it mounts immediately and
// the Rust Gate selects the page from the session snapshot
// (usable session data → main sections, otherwise → login).
mount(() => {
  const session = useSession();
  const diagnosticsOpen = signal(false);
  const diagnosticsEnabled = nativeApp.diagnosticsEnabled();

  return (
    <Window id="main">
      <View class="relative flex-1">
        <Gate snapshot={session()} present={<Dashboard />} absent={<LoginPage />} />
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
