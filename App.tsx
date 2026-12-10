import { mount } from "nsh";
import { Window } from "nsh/desktop";
import { Dashboard } from "./src/screens/Dashboard";

mount(() => (
  <Window id="main">
    <Dashboard />
  </Window>
));
