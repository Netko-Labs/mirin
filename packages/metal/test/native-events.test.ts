import { describe, expect, test } from "bun:test";
import { parseNativeEvent } from "../src/host.ts";

describe("host event boundaries", () => {
  test("only an explicit true enables native read-only fields", () => {
    const protocol = { type: "protocol", nodeId: "root", patches: 1 } as const;
    const event = (readOnly: unknown) =>
      parseNativeEvent(JSON.stringify({ ...protocol, readOnly }));
    expect(event("true")).toEqual(protocol);
    expect(event(true)).toEqual({ ...protocol, readOnly: true });
  });

  test("keeps only known capabilities set to true, including keepsFocus", () => {
    const protocol = { type: "protocol", nodeId: "root", patches: 1 } as const;
    const advertised = { ...protocol, keepsFocus: true, future: true, focusGap: "yes" };
    expect(parseNativeEvent(JSON.stringify(advertised))).toEqual({ ...protocol, keepsFocus: true });
    expect(parseNativeEvent(JSON.stringify({ ...protocol, keepsFocus: false }))).toEqual(protocol);
  });

  test("root events cannot be sent on behalf of a child", () => {
    expect(
      parseNativeEvent('{"type":"chrome","nodeId":"4","titleBar":"standard","controls":null}'),
    ).toBeNull();
    expect(parseNativeEvent('{"type":"layout","nodeId":"4","nodes":[]}')).toBeNull();
  });

  test("protocol versions and field offsets must be nonnegative integers", () => {
    expect(parseNativeEvent('{"type":"protocol","nodeId":"root","patches":-1}')).toBeNull();
    expect(parseNativeEvent('{"type":"selection","nodeId":"4","start":1.5,"end":2}')).toBeNull();
    expect(parseNativeEvent('{"type":"runpress","nodeId":"4","run":1,"offset":0.5}')).toBeNull();
  });

  test("field hashes may be absent but must fit the host's unsigned 32-bit value", () => {
    expect(
      parseNativeEvent('{"type":"selection","nodeId":"4","start":1,"end":2,"textHash":4294967296}'),
    ).toBeNull();
    expect(parseNativeEvent('{"type":"change","nodeId":"4","value":"a","baseHash":-1}')).toBeNull();
    expect(
      parseNativeEvent('{"type":"change","nodeId":"4","value":"a","textHash":1e999}'),
    ).toBeNull();
  });

  test("coordinates must be finite even when JSON numbers overflow", () => {
    expect(parseNativeEvent('{"type":"wheel","nodeId":"4","dx":1e999,"dy":0}')).toBeNull();
    expect(
      parseNativeEvent('{"type":"pointer","nodeId":"4","phase":"move","x":1,"y":-1e999}'),
    ).toBeNull();
    expect(
      parseNativeEvent(
        '{"type":"resize","nodeId":"4","bounds":{"x":0,"y":0,"width":1e999,"height":12}}',
      ),
    ).toBeNull();
  });
});
