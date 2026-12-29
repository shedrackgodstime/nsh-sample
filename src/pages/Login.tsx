import { Text, View } from "nsh";
import { TextForm } from "../services/native";

/**
 * Login skin: static labels + one generic form placed by core id.
 * The field value, validation, and sign-in outcome are owned by
 * the frozen Rust TextForm component and core — this page holds
 * no state and invents no messages.
 */
export function Login() {
  return (
    <View class="flex-1 items-center justify-center bg-background p-6">
      <View class="w-full max-w-sm gap-4">
        <Text class="text-2xl font-semibold text-foreground">Sign in</Text>
        <TextForm
          id="login"
          label="Name"
          placeholder="Your name"
          submitLabel="Sign in"
        />
      </View>
    </View>
  );
}
