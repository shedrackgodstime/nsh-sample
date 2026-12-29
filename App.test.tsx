// Headless proof for the template skin flow: the frozen Rust
// Form/Field/Section components collect values and dispatch to core,
// whose per-field validation errors render on the fields; login
// flips the SectionGate to Home, a row button toggles its label,
// navigation is owned by TSX (NavStack) while the destination is a
// generic parameterized Section by opaque id, and standalone
// settings fields commit instantly. TSX holds no data/state/error
// meaning at any point.
import { expect, open, test } from "nsh/test";

test("empty login shows core per-field validation errors", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Sign in");
  await app.press("id:login-submit");
  await app.waitFor("text:name must not be empty");
  expect(app.texts()).toContain("password must not be empty");
});

test("login unlocks sections, row toggle flips, settings commit instantly", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Sign in");
  await app.type("id:login-name-input", "Amina");
  await app.type("id:login-password-input", "secret");
  await app.press("id:login-submit");

  // Seeded lessons + profile render through generic Sections.
  await app.waitFor("text:Lesson a");
  expect(app.texts()).toContain("Amina");

  // Row action dispatches by opaque id; the label re-derives in core.
  await app.waitFor("text:Bookmark");
  await app.press("id:row-action-a");
  await app.waitFor("text:Remove");

  // Standalone toggle field commits instantly through core:
  // notifications starts On, pressing it leaves no "On" on screen.
  expect(app.texts()).toContain("On");
  await app.press("id:settings-notifications-toggle");
  expect(app.texts()).not.toContain("On");
});

test("navigable row pushes a detail section by opaque id (tsx-owned nav)", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Sign in");
  await app.type("id:login-name-input", "Amina");
  await app.type("id:login-password-input", "secret");
  await app.press("id:login-submit");
  await app.waitFor("text:Lesson a");

  // Row nav emits to skin; skin pushes NavStack route; detail is a
  // generic Section resolved by core from the opaque id.
  await app.press("id:row-nav-a");
  await app.waitFor("text:Detail for Lesson a");
  expect(app.texts()).toContain("Lesson a");
});
