import { expect, test } from "bun:test";
import { parseNativeEvent } from "../src/host.ts";
import { desktopChannel } from "../src/lib/desktop-channel.ts";

const pixel =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPgU/jbAAADFwGsNjMyrAAAAABJRU5ErkJggg==";

function recording() {
  const commands: unknown[] = [];
  const channel = desktopChannel((line) => commands.push(JSON.parse(line)));
  return {
    ...channel,
    commands,
    reply(id: number, result: unknown): void {
      channel.receive({ type: "desktop", id, result });
    },
  };
}

test("window sharing needs explicit native capability and cannot select a source by ID", async () => {
  const announcement = { type: "protocol", nodeId: "root", patches: 1, desktop: 1 } as const;
  for (const windowSharing of [true, false, "true", 1, {}]) {
    const record = { ...announcement, windowSharing };
    expect(parseNativeEvent(JSON.stringify(record))).toEqual(
      windowSharing === true ? record : announcement,
    );
  }
  const { services, commands, announce } = recording();
  const pending = services.shareWindow();
  announce(1);
  await expect(pending).rejects.toMatchObject({ code: "unsupported" });
  expect(commands).toHaveLength(0);
});

test("the system picker can cancel and rejects malformed or foreign session tokens", async () => {
  for (const result of [null, 0, 1, "0", "2", "01", "", {}, "9007199254740992"]) {
    const { services, commands, announce, reply } = recording();
    announce(1, { windowSharing: true });
    const pending = services.shareWindow();
    expect(commands).toEqual([{ desktop: { op: "shareWindow", id: 1 } }]);
    reply(1, result);
    if (result === null) expect(await pending).toBeNull();
    else await expect(pending).rejects.toMatchObject({ code: "protocol" });
  }
});

test("frames are bounded and serialized, and stop suppresses a late result", async () => {
  const { services, commands, announce, reply } = recording();
  announce(1, { windowSharing: true });
  const pending = services.shareWindow();
  reply(1, "1");
  const share = await pending;
  if (!share) throw new Error("Expected a sharing session");
  const frame = share.frame();
  expect(commands.at(-1)).toEqual({ desktop: { op: "shareFrame", session: 1, id: 2 } });
  await expect(share.frame()).rejects.toMatchObject({ code: "unavailable" });
  reply(2, pixel);
  expect(Buffer.from(await frame).toString("base64")).toBe(pixel);
  const malformed = share.frame();
  reply(3, "AAAA");
  await expect(malformed).rejects.toMatchObject({ code: "protocol" });
  const pendingFrame = share.frame();
  const stop = share.stop();
  expect(share.stop()).toBe(stop);
  expect(commands.at(-1)).toEqual({ desktop: { op: "stopSharing", id: 5, session: 1 } });
  reply(5, null);
  await stop;
  reply(4, pixel);
  await expect(pendingFrame).rejects.toMatchObject({ code: "unavailable" });
  await expect(share.frame()).rejects.toMatchObject({ code: "unavailable" });
  await share.stop();
  expect(commands).toHaveLength(5);
});

test("closing a host releases pending window requests", async () => {
  const { services, announce, close } = recording();
  announce(1, { windowSharing: true });
  const pick = services.shareWindow();
  close();
  await expect(pick).rejects.toMatchObject({ code: "unavailable" });
});
