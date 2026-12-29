/**
 * Skin-owned navigation state (example).
 *
 * The route stack is created once and imported where pages
 * navigate. Navigation is TSX-owned; core/ext hold no routes.
 */
import { createNavStack } from "nsh/base";

export type Route =
  | { kind: "home" }
  | { kind: "detail"; id: string; title: string };

export const nav = createNavStack<Route>([{ kind: "home" }]);
