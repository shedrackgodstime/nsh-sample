import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { useActionError } from "../ui/action";
import { nativeApp } from "../services/native";

/**
 * The no-session page. Draft credentials stay local; submitting an
 * intent to core sign-in. Validation failures come back as the
 * intent's error, shown by the shared action runner. No status
 * logic here: the shell mounts this page iff the session snapshot
 * has no data. (Session load failures are typed problems on the
 * snapshot — snapshots carry no raw error text; a load failure
 * lands here as the sign-in form, recovery being automatic.)
 */
export function LoginPage() {
  const name = signal("");
  const { opError, act } = useActionError();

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
          onPress={() => act(() => nativeApp.signIn(name()))}
        >
          Sign in
        </Button>
        <If when={opError() != null}>
          <Text class="text-sm text-muted-foreground">{opError()}</Text>
        </If>
      </View>
    </View>
  );
}
