import type { JSX } from "nsh";
import { split, Text } from "nsh";
import { Button as BaseButton, type ButtonProps as BaseButtonProps } from "nsh/base";

export type ButtonVariant = "primary" | "secondary" | "ghost";
export type ButtonSize = "sm" | "md";

type ButtonProps = Omit<BaseButtonProps, "class" | "children"> & {
  variant?: ButtonVariant;
  size?: ButtonSize;
  class?: string;
  children?: JSX.Element | string;
};

const variantClasses: Record<ButtonVariant, string> = {
  primary:
    "border border-primary/30 bg-primary text-primary-foreground active:bg-primary/80 disabled:opacity-50",
  secondary:
    "border border-border bg-secondary text-secondary-foreground active:bg-accent disabled:opacity-50",
  ghost:
    "border border-transparent bg-transparent text-foreground active:bg-accent disabled:opacity-50",
};

const labelClasses: Record<ButtonVariant, string> = {
  primary: "text-primary-foreground",
  secondary: "text-secondary-foreground",
  ghost: "text-foreground",
};

const sizeClasses: Record<ButtonSize, string> = {
  sm: "min-h-9 px-3 text-sm",
  md: "min-h-10 px-4 text-sm",
};

/**
 * The app's one button: styled `nsh/base` Button. Features take
 * variant/size/pressed/disabled from here — never restyle locally.
 */
export function Button(props: ButtonProps) {
  const [style, rest] = split(props, ["variant", "size", "class", "children"]);
  const variant = style.variant ?? "primary";
  return (
    <BaseButton
      {...rest}
      class={`inline-flex items-center justify-center rounded-lg font-medium focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring ${variantClasses[variant]} ${sizeClasses[style.size ?? "md"]} ${style.class ?? ""}`}
    >
      {typeof style.children === "string" ? (
        <Text class={labelClasses[variant]}>{style.children}</Text>
      ) : (
        style.children
      )}
    </BaseButton>
  );
}
