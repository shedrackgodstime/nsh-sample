// Headless proof for the template skin: generic Rust `Section`
// components placed by opaque core id render their static titles,
// and signed-out sections show no data (no row text reaches the skin).
import { expect, open, test } from "nsh/test";

test("skin places generic sections by id with static titles", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Lessons");
  expect(app.texts()).toContain("Profile");
  expect(app.texts()).toContain("Bookmarks");
});

test("signed-out sections render no data rows", async () => {
  const app = await open("./App.tsx");
  await app.waitFor("text:Lessons");
  expect(app.texts()).not.toContain("Lesson a");
  expect(app.texts()).not.toContain("Amina");
});
