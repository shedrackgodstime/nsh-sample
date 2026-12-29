import { signal } from "nsh";

export type ActionNoticeState =
  | "idle"
  | "submitting"
  | "success"
  | "successPendingSync"
  | "inlineFix"
  | "staleIgnored"
  | "connectivityRequired"
  | "failed"
  | "needsReview";

/**
 * Intent runner for UI actions.
 *
 * Contract: never surface raw/dev error strings to users. Unknown failures map
 * to a calm typed state; details belong in diagnostics/logs, not the UI.
 */
export function useAction() {
  const state = signal<ActionNoticeState>("idle");
  const messageKey = signal<string | null>(null);

  const act = (fn: () => unknown) => {
    state.set("submitting");
    messageKey.set(null);
    const fail = (e: unknown) => {
      // Never show raw error text. Keep it for diagnostics only.
      console.warn("action failed", e);
      state.set("failed");
      messageKey.set("Couldn't complete that right now.");
    };
    try {
      const result = fn();
      if (result instanceof Promise) {
        void result.then(
          () => {
            state.set("success");
            messageKey.set(null);
          },
          (e) => fail(e),
        );
      } else {
        state.set("success");
        messageKey.set(null);
      }
    } catch (e) {
      fail(e);
    }
  };

  return { state, messageKey, act };
}

// Back-compat name (migration shim). Prefer useAction().
export function useActionError() {
  const a = useAction();
  return {
    opError: () => (a.messageKey() ?? (a.state() === "failed" ? "Couldn't complete that right now." : null)),
    act: a.act,
  };
}
