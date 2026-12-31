import { describe, expect, it } from "vitest";
import examples from "../fixtures/messages.json";
import { parseInbound } from "./index";

describe("messages from the computer", () => {
  for (const [name, msg] of Object.entries(examples.toScreen)) {
    it(`understands ${name}`, () => expect(parseInbound(JSON.stringify(msg))).toEqual(msg));
  }
  it("ignores what it doesn't know", () => {
    expect(parseInbound('{"t":"format-disk"}')).toBeNull();
    expect(parseInbound("not json")).toBeNull();
    expect(parseInbound('{"t":"offer"}')).toBeNull();
  });
});
