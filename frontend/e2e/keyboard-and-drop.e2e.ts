import { expect, test } from "@playwright/test";

test("an interactive resource dialog opens from the keyboard and returns focus on Escape", async ({ page }) => {
  await page.goto("/dev/a2ui.html");
  const source = page.getByLabel("Resource source");
  const doc = JSON.parse(await source.inputValue());
  doc.messages[0].createSurface.components = [
    { id: "root", component: "Modal", trigger: "trigger", content: "details" },
    { id: "trigger", component: "Text", text: "Show details" },
    { id: "details", component: "Text", text: "Report details" },
  ];
  delete doc.views;
  await source.fill(JSON.stringify(doc));
  const trigger = page.getByRole("button", { name: "Show details" }).last();
  await trigger.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Interactive dialog" });
  await expect(dialog).toContainText("Report details");
  await page.keyboard.press("Escape");
  await expect(dialog).toHaveCount(0);
  await expect(trigger).toBeFocused();
});

test("the composer accepts a plain Cheers URI and leaves ordinary text drops native", async ({ page }) => {
  await page.goto("/dev/message-composer.html");
  const composer = page.getByRole("group", { name: "Message composer", exact: true });
  const drop = (text: string) => composer.evaluate((element, value) => {
    const dataTransfer = new DataTransfer();
    dataTransfer.setData("text/plain", value);
    const event = new DragEvent("drop", { bubbles: true, cancelable: true, dataTransfer });
    element.dispatchEvent(event);
    return event.defaultPrevented;
  }, text);
  expect(await drop("ordinary text")).toBe(false);
  expect(await drop("cheers:artifact/00000000-0000-4000-8000-000000000001")).toBe(true);
});
