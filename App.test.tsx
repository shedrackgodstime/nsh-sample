// Headless tunnel proof: core snapshots reach the right sections,
// background writes update them without a restart, and each
// section's state stays its own.
import { expect, open, test } from "nsh/test";

// Placeholder login: any non-empty name signs in through core.
async function signIn(app: Awaited<ReturnType<typeof open>>) {
  await app.type("id:login-name", "Amina");
  await app.press("id:sign-in");
  await app.waitFor("text:Amina");
}

test("shows seeded store data first in each section", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.waitFor("text:Amina");
  expect(app.texts()).toContain("Lesson a");
  expect(app.texts()).toContain("1 bookmark(s)");
});

test("bookmark toggle updates the bookmarks section immediately", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.waitFor("text:Lesson a");
  await app.press("id:bookmark-a");
  await app.waitFor("text:2 bookmark(s)");
});

test("renaming the profile updates its section without a restart", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.type("id:name-input", "Bello");
  await app.press("id:save-name");
  await app.waitFor("text:Bello");
});

test("connectivity section follows reported network state", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.waitFor("text:Online");
  app.setNetworkState({ kind: "none" });
  await app.waitFor("text:Offline");
});

test("empty name is rejected by core with its message", async () => {
  const app = await open("./App.tsx");
  await app.type("id:login-name", "   ");
  await app.press("id:sign-in");
  await app.waitFor("text:name must not be empty");
});

test("signing out returns to the login page", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.press("id:sign-out");
  await app.waitFor("text:Sign in");
});

test("refreshing lessons brings the newly published lesson", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.press("id:refresh-lessons");
  await app.waitFor("text:Lesson c");
});

test("developer diagnostics shows repository events and current query state", async () => {
  const app = await open("./App.tsx");
  await signIn(app);
  await app.waitFor("text:Amina");
  await app.type("id:name-input", "Diagnostics");
  await app.press("id:save-name");
  await app.waitFor("text:Diagnostics");
  await app.press("id:open-diagnostics");
  await app.waitFor("text:Application diagnostics");
  await app.waitFor("text:Current query state");

  await app.press("id:diagnostics-tab-repository");
  // Event line combines sequence/category/operation in one Text.
  await app.waitFor("text:/save_profile/");
});
