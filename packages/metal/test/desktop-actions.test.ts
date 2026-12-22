import { expect, test } from "bun:test";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

function host(actions = true) {
  const sent: unknown[] = [];
  const channel = desktopChannel((line) => sent.push(JSON.parse(line).desktop));
  channel.announce(1, { desktopActions: actions });
  const result = (id: number, result: unknown = null) =>
    channel.receive({ type: "desktop", id, result });
  return { ...channel, sent, result };
}

test("new actions stay off older hosts while basic notifications still work", async () => {
  const { sent, services, result } = host(false);
  for (const call of [
    () => services.confirm("Discard?"),
    () => services.notify("Ready", "", () => {}),
    () => services.setTray({ title: "Ready", icon: "app", menu: true }),
    () => services.setBadge(2),
    () => services.idleSeconds(),
  ])
    await expect(call()).rejects.toMatchObject({ code: "unsupported" });
  const pending = services.notify("Ready", "");
  expect(sent).toEqual([{ id: 1, op: "notify", title: "Ready", body: "" }]);
  result(1);
  await pending;
});

test("an actionable notification accepts a single click on its own live host after acknowledgement", async () => {
  const a = host();
  const b = host();
  let count = 0;
  const message = a.services.notify("Ready", "Document", () => {
    count++;
  });
  const click = { type: "notification", id: 1 };
  a.receive(click);
  expect(count).toBe(0);
  a.result(1);
  expect(count).toBe(1);
  await message;
  a.receive(click);
  const next = a.services.notify("Ready", "", () => {
    count++;
  });
  a.result(2);
  await next;
  b.receive({ ...click, id: 2 });
  a.receive({ ...click, id: 2, extra: true });
  expect(count).toBe(1);
  a.close();
  a.receive({ ...click, id: 2 });
  expect(count).toBe(1);
});

test("a failed submission or a superseded notification cannot activate", async () => {
  const a = host();
  let count = 0;
  const send = () =>
    a.services.notify("Ready", "", () => {
      count++;
    });
  const failed = send();
  a.receive({ type: "notification", id: 1 });
  a.receive({ type: "desktop", id: 1, error: "unavailable" });
  await expect(failed).rejects.toMatchObject({ code: "unavailable" });
  for (let id = 2; id <= 66; id++) {
    const delivered = send();
    a.result(id);
    await delivered;
  }
  for (const id of [1, 2, 66]) a.receive({ type: "notification", id });
  expect(count).toBe(1);
});

test("confirm and badge reject malformed requests and replies", async () => {
  const { sent, services, result } = host();
  await expect(services.confirm(" ")).rejects.toMatchObject({ code: "invalid" });
  await expect(services.confirm("OK?", "\0")).rejects.toMatchObject({ code: "invalid" });
  for (const n of [-1, 1.1, 2 ** 32, Number.NaN])
    await expect(services.setBadge(n)).rejects.toMatchObject({ code: "invalid" });
  const cancel = services.confirm("Revert?");
  const invalid = services.confirm("Confirm");
  const clear = services.setBadge(null);
  expect(sent).toEqual([
    { id: 1, op: "confirm", message: "Revert?", detail: "" },
    { id: 2, op: "confirm", message: "Confirm", detail: "" },
    { id: 3, op: "setBadge", count: null },
  ]);
  result(1, false);
  result(2, 1);
  result(3);
  expect(await cancel).toBe(false);
  await expect(invalid).rejects.toMatchObject({ code: "protocol" });
  await clear;
});

test("tray quit is opt-in and removed when the host clears the menu", async () => {
  const { services, receive, result } = host();
  let quit = 0;
  services.onTrayQuit(() => {
    quit++;
  });
  const click = () => receive({ type: "tray", action: "quit" });
  const set = services.setTray({ title: "App", icon: "app", menu: true });
  click();
  result(1);
  await set;
  click();
  const remove = services.setTray(null);
  result(2);
  await remove;
  click();
  expect(quit).toBe(1);
});

test("idle monitoring validates seconds and unsubscribes without leaving a timer", async () => {
  const { services, result, close } = host();
  const seen: (boolean | null)[] = [];
  await expect(services.watchIdle(0, () => {})).rejects.toMatchObject({ code: "invalid" });
  const subscription = services.watchIdle(8, (value) => seen.push(value));
  result(1, 8);
  const unsubscribe = await subscription;
  expect(seen).toEqual([true]);
  unsubscribe();
  const invalid = services.idleSeconds();
  result(2, -1);
  await expect(invalid).rejects.toMatchObject({ code: "protocol" });
  close();
});

test("overlapping jobs share the guard with a manual request and always release it", async () => {
  const { services, sent, result } = host();
  const manual = services.preventIdleSleep(true);
  let started = 0;
  const job = services.withIdleSleepPrevented(async () => {
    started++;
    return await services.withIdleSleepPrevented(() => 42);
  });
  expect(started).toBe(0);
  result(1);
  await manual;
  expect(await job).toBe(42);
  expect(started).toBe(1);
  expect(sent).toHaveLength(1);
  const release = services.preventIdleSleep(false);
  result(2);
  await release;
  const failure = services.withIdleSleepPrevented(() => {
    throw new Error("cancelled");
  });
  result(3);
  await Bun.sleep(0);
  expect(sent.at(-1)).toEqual({ id: 4, op: "preventIdleSleep", enabled: false });
  result(4);
  await expect(failure).rejects.toThrow("cancelled");
});
