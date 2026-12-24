import jsQR from "jsqr";
import { validPairingCode } from "./pairingCode";

// Decode pixels only. Never follow URLs, execute commands or upload an image.
export function readPairingPixels(pixels: Uint8ClampedArray, width: number, height: number) {
  const match = jsQR(pixels, width, height);
  if (!match) return null;
  if (!validPairingCode(match.data)) throw new Error("This QR code isn’t a Cheers pairing code.");
  return match.data.trim();
}

export function readPairingFrame(frame: ImageBitmap | HTMLVideoElement, width: number, height: number) {
  const canvas = document.createElement("canvas");
  const scale = Math.min(1, 1280 / Math.max(width, height));
  canvas.width = Math.round(width * scale);
  canvas.height = Math.round(height * scale);
  const context = canvas.getContext("2d");
  if (!context) throw new Error("Image processing unavailable. Paste your code instead.");
  context.drawImage(frame, 0, 0, canvas.width, canvas.height);
  const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
  return readPairingPixels(data, canvas.width, canvas.height);
}
