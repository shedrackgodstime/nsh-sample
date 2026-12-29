import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { ActionNotice, nativeApp } from "../services/native";

/**
 * The no-session page. Draft credentials stay local; submitting an
 * intent to core sign-in. Outcomes come back typed from Rust and
 * render via the Rust ActionNotice. No status
 * logic here: the shell mounts this page iff the session snapshot
 * has no data. (Session load failures are typed problems on the
 * snapshot — snapshots carry no raw error text; a load failure
 * lands here as the sign-in form, recovery being automatic.)
 */
export function LoginPage() {
  const name = signal("");
  const action = nativeApp.newAction();

  return (
    <View class="flex-1 items-center justify-center gap-4 bg-background p-6">
      <Text class="text-2xl font-semibold text-foreground">Sign in</Text>
      <View class="w-full max-w-sm gap-3">
        <Input
          testID="login-name"
          value={name()}
          onChange={({ value }) => name.set(value)}
          placeholder="Display name"
        />
        <Button
          testID="sign-in"
          onPress={() => { void action.run(() => nativeApp.signIn(name())); }}
        >
          Sign in
        </Button>
        <ActionNotice state={action.state()} messageKey={action.messageKey() ?? undefined} />
      </View>
    </View>
  );
}
