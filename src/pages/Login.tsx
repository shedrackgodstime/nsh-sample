import { Text, View } from "nsh";
import { Field, Form, FormSubmit } from "../services/native";

/**
 * Login skin: static labels + generic Form/Field components placed
 * by core id. Values, validation, and sign-in outcome are owned by
 * the frozen Rust components and core — this page holds no state.
 */
export function Login() {
  return (
    <View class="flex-1 items-center justify-center bg-background p-6">
      <View class="w-full max-w-sm gap-4">
        <Text class="text-2xl font-semibold text-foreground">Sign in</Text>
        <Form id="login">
          <Field id="name" label="Name" placeholder="Your name" />
          <Field
            id="password"
            kind="password"
            label="Password"
            placeholder="Password"
          />
          <FormSubmit label="Sign in" />
        </Form>
      </View>
    </View>
  );
}
