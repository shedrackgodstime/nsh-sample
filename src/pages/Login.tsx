import { signal, Text, View } from "nsh";
import { Input } from "nsh/base";
import { Button } from "../ui/button";
import { useActionError } from "../ui/action";
import { nativeApp } from "../services/native";
import { useSession, useCopy } from "../generated/sections";

/**
 * The no-session page. Draft credentials stay local; submitting an
 * intent to core sign-in. Session load failures show core's
 * message verbatim; validation failures come back as the intent's
 * error, shown by the shared action runner. No status logic here:
 * the shell mounts this page iff the session snapshot has no data.
 * A session load Error is presented here too — core's error text
 * plus its Retry intent when the snapshot says a manual retry
 * applies — never silently collapsed into the sign-in form.
 */
export function LoginPage() {
  const session = useSession();
  const copy = useCopy();
  const name = signal("");
  const { opError, act } = useActionError();

  return (
    <View class="flex-1 items-center justify-center gap-4 bg-background p-6">
      <Text class="text-2xl font-semibold text-foreground">
        {copy().signInTitle}
      </Text>
      <View class="w-full max-w-sm gap-3">
        <Input
          testID="login-name"
          value={name()}
          onChange={({ value }) => name.set(value)}
          placeholder={copy().displayNamePlaceholder}
        />
        <Button
          testID="sign-in"
          onPress={() => act(() => nativeApp.signIn(name()))}
        >
          {copy().signInAction}
        </Button>
        <If when={opError() != null}>
          <Text class="text-sm text-destructive">{opError()}</Text>
        </If>
        <If when={session().error != null}>
          <Text class="text-sm text-destructive">{session().error}</Text>
        </If>
        <If when={session().canRetry}>
          <Button
            testID="retry-session"
            variant="secondary"
            onPress={() => act(() => nativeApp.retrySession())}
          >
            {copy().retryAction}
          </Button>
        </If>
      </View>
    </View>
  );
}
