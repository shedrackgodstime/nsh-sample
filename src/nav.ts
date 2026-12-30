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

function sameRouteValue(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (a == null || b == null) return a === b;
  if (typeof a !== "object" || typeof b !== "object") return false;
  if (Array.isArray(a) || Array.isArray(b)) {
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) return false;
    for (let i = 0; i < a.length; i++) {
      if (!sameRouteValue(a[i], b[i])) return false;
    }
    return true;
  }
  const ak = Object.keys(a as object);
  const bk = Object.keys(b as object);
  if (ak.length !== bk.length) return false;
  for (const k of ak) {
    if (!Object.prototype.hasOwnProperty.call(b, k)) return false;
    if (!sameRouteValue((a as Record<string, unknown>)[k], (b as Record<string, unknown>)[k])) return false;
  }
  return true;
}

/** Guard against double-tap pushes: ignore when the top route is the same. */
export function guardedNav<T>(nav: T): T {
  const n = nav as { routes(): readonly unknown[]; push(route: unknown): void };
  const basePush = n.push.bind(n);
  (n as { push(route: unknown): void }).push = (route: unknown) => {
    const routes = n.routes();
    if (sameRouteValue(routes[routes.length - 1], route)) return;
    basePush(route);
  };
  return nav;
}

export const nav = guardedNav(createNavStack<Route>([{ kind: "home" }]));
