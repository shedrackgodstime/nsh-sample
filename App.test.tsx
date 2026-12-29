// Headless proof for the template skin flow: the frozen Rust
// TextForm signs in through core, the SectionGate flips to the
// Home sections, and a generic row button toggles its label —
// TSX holds no state, data, or messages at any point.
import { expect, open, test } from "nsh/test";

test("empty login shows the core validation message", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Sign in");
  await app.type("id:login-input", "   ");
  await app.press("id:login-submit");
  await app.waitFor("text:name must not be empty");
});

test("login unlocks sections and row toggle flips its label", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Sign in");
  await app.type("id:login-input", "Amina");
  await app.press("id:login-submit");

  // Seeded lessons + profile render through generic Sections.
  await app.waitFor("text:Lesson a");
  expect(app.texts()).toContain("Amina");

  // Row action dispatches by opaque id; the label re-derives in core.
  await app.waitFor("text:Bookmark");
  await app.press("id:row-action-a");
  await app.waitFor("text:Remove");
});
