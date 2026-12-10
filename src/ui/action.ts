import { signal } from "nsh";

/**
 * The one intent runner every screen uses. Runs a core intent
 * (sync throw or async rejection, both carrying core's message),
 * clears the previous operation error on success, and shows the
 * caught message verbatim next to the control. Non-Error throws
 * are rethrown — never dressed up with invented copy.
 */
export function useActionError() {
  const opError = signal<string | null>(null);

  // Return values are ignored by design: intent results arrive
  // as updated snapshots, never as values to render from.
  const act = (fn: () => unknown) => {
    const show = (e: unknown) => {
      if (e instanceof Error) {
        opError.set(e.message);
      } else {
        throw e;
      }
    };
    try {
      const result = fn();
      if (result instanceof Promise) {
        void result.then(
          () => opError.set(null),
          (e) => show(e),
        );
      } else {
        opError.set(null);
      }
    } catch (e) {
      show(e);
    }
  };

  return { opError, act };
}
