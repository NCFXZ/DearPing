import test from "node:test";
import assert from "node:assert/strict";
import { isComposingKey } from "../src/utils/keyboard.ts";

test("editing shortcuts ignore preedit events, including WebKit's final candidate key", () => {
  for (const keyCode of [13, 27]) {
    assert.equal(isComposingKey({ isComposing: true, keyCode }), true);
    assert.equal(isComposingKey({ isComposing: false, keyCode }), false);
  }
  assert.equal(isComposingKey({ isComposing: false, keyCode: 229 }), true);
});
