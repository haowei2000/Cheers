import { describe, expect, it } from "vitest";
import QRCode from "qrcode";
import { readPairingPixels } from "./pairingQr";
import { validPairingCode } from "./pairingCode";

// Real QR pixels, no mocked decoder or camera.
function decode(text: string) {
  const { modules } = QRCode.create(text);
  const size = (modules.size + 8) * 4;
  const pixels = new Uint8ClampedArray(size * size * 4).fill(255);
  for (let y = 16; y < size - 16; y++) {
    for (let x = 16; x < size - 16; x++) {
      if (!modules.get(Math.floor(y / 4) - 4, Math.floor(x / 4) - 4)) continue;
      const start = 4 * (y * size + x);
      pixels.fill(0, start, start + 3);
    }
  }
  return readPairingPixels(pixels, size, size);
}

describe("desktop pairing QR", () => {
  const code = "agbpair_" + "abcd1234".repeat(8);
  it("accepts a raw single-use code and pasted whitespace", () => {
    expect(decode(code)).toBe(code);
    expect(validPairingCode("  " + code + "\n")).toBe(true);
  });
  it.each([code.slice(0, -1), code + "0", "https://example.org/" + code, "run " + code, code + ";echo hi"])(
    "rejects malformed or embedded codes", text => {
      expect(validPairingCode(text)).toBe(false);
      expect(() => decode(text)).toThrow("isn’t a Cheers pairing code");
    },
  );
  it("keeps scanning blank frames", () => {
    expect(readPairingPixels(new Uint8ClampedArray(128 * 128 * 4), 128, 128)).toBeNull();
  });
});
