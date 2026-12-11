import { View } from "nsh";
import { Dashboard } from "../pages/Dashboard";
import { LoginPage } from "../pages/Login";
import type { Session, Snapshot } from "../generated/wire";

/**
 * The one session policy point. The shell hands it the session
 * snapshot; it decides which page owns the state, exhaustively:
 *
 * - `ready` → the signed-in dashboard (core guarantees data)
 * - everything else → the login page, which renders core's
 *   unresolved/loading/empty/error text and its retry intent
 *
 * Pages never see the session status; they receive only the
 * core-owned facts they display.
 */
export function SessionGate(props: { session: () => Snapshot<Session> }) {
  const signedIn = () => props.session().status === "ready";
  return (
    <View class="relative flex-1">
      <If when={signedIn()}>
        <Dashboard />
      </If>
      <If when={!signedIn()}>
        <LoginPage />
      </If>
    </View>
  );
}
