import { NativeApp } from "nsh-sample-native";

export { NativeApp };

/** The one Rust application instance exposed to the TSX layer. */
export const nativeApp = new NativeApp();
