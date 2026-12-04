const GIF_TYPE = "image/gif";
const AVATAR_TYPES = new Set(["image/png", "image/jpeg", "image/webp", GIF_TYPE]);
const MAX_FILE_BYTES = 10 * 1024 * 1024;
const AVATAR_SIZE = 512;
const MAX_IMAGE_PIXELS = 40_000_000;
const MAX_AVATAR_SOURCE_LENGTH = 512 * 1024;
/** Re-encoding would drop the animation, so a GIF is kept as uploaded and must fit the synced bound. */
export const MAX_GIF_BYTES = Math.floor((MAX_AVATAR_SOURCE_LENGTH - `data:${GIF_TYPE};base64,`.length) / 4) * 3;

export type AvatarUploadFailure = "unsupported" | "tooLarge" | "gifTooLarge" | "unreadable";
export class AvatarUploadError extends Error {
  readonly reason: AvatarUploadFailure;
  constructor(reason: AvatarUploadFailure) { super(reason); this.reason = reason; }
}

/** Read dimensions before handing an untrusted compressed raster to the decoder. */
export function avatarImageDimensions(bytes: Uint8Array, type: string): { width: number; height: number } | null {
  const ascii = (at: number, text: string) => [...text].every((char, index) => bytes[at + index] === char.charCodeAt(0));
  const be16 = (at: number) => bytes[at] * 256 + bytes[at + 1];
  const be32 = (at: number) => (bytes[at] * 0x1000000 + bytes[at + 1] * 0x10000 + bytes[at + 2] * 256 + bytes[at + 3]);
  let width = 0, height = 0;
  if (type === "png" && bytes.length >= 24 && bytes[0] === 137 && ascii(1, "PNG\r\n\x1a\n") && ascii(12, "IHDR")) {
    width = be32(16); height = be32(20);
  } else if (type === "jpeg" && bytes[0] === 0xff && bytes[1] === 0xd8) {
    const frames = new Set([0xc0, 0xc1, 0xc2, 0xc3, 0xc5, 0xc6, 0xc7, 0xc9, 0xca, 0xcb, 0xcd, 0xce, 0xcf]);
    let offset = 2;
    while (offset < bytes.length) {
      if (bytes[offset++] !== 0xff) break;
      while (bytes[offset] === 0xff) offset++;
      const marker = bytes[offset++];
      if (marker === 0xd9 || marker === 0xda) break;
      if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) continue;
      if (offset + 2 > bytes.length) break;
      const length = be16(offset);
      if (length < 2 || offset + length > bytes.length) break;
      if (frames.has(marker) && length >= 7) { height = be16(offset + 3); width = be16(offset + 5); break; }
      offset += length;
    }
  } else if (type === "webp" && bytes.length >= 20 && ascii(0, "RIFF") && ascii(8, "WEBP")) {
    if (bytes.length >= 30 && ascii(12, "VP8X")) {
      width = 1 + bytes[24] + bytes[25] * 256 + bytes[26] * 65536;
      height = 1 + bytes[27] + bytes[28] * 256 + bytes[29] * 65536;
    } else if (bytes.length >= 25 && ascii(12, "VP8L") && bytes[20] === 0x2f) {
      width = 1 + bytes[21] + (bytes[22] & 0x3f) * 256;
      height = 1 + (bytes[22] >> 6) + bytes[23] * 4 + (bytes[24] & 0x0f) * 1024;
    } else if (bytes.length >= 30 && ascii(12, "VP8 ") && bytes[23] === 0x9d && bytes[24] === 1 && bytes[25] === 0x2a) {
      width = (bytes[26] + bytes[27] * 256) & 0x3fff;
      height = (bytes[28] + bytes[29] * 256) & 0x3fff;
    }
  } else if (type === "gif" && bytes.length >= 10 && (ascii(0, "GIF87a") || ascii(0, "GIF89a"))) {
    width = bytes[6] + bytes[7] * 256;
    height = bytes[8] + bytes[9] * 256;
  }
  return width > 0 && height > 0 && width * height <= MAX_IMAGE_PIXELS ? { width, height } : null;
}

/** Only bounded embedded rasters with a matching image header are decoded. */
export function customAvatarSource(value?: string | null): string | null {
  if (typeof value !== "string" || value.length > MAX_AVATAR_SOURCE_LENGTH) return null;
  const match = /^data:image\/(png|jpeg|webp|gif);base64,([a-z\d+/]+={0,2})$/i.exec(value);
  if (!match) return null;
  try {
    const bytes = Uint8Array.from(atob(match[2]), char => char.charCodeAt(0));
    return avatarImageDimensions(bytes, match[1].toLowerCase()) ? value : null;
  } catch { return null; }
}

export function validateAvatarFile(file: Pick<File, "type" | "size">): void {
  if (!AVATAR_TYPES.has(file.type)) throw new AvatarUploadError("unsupported");
  if (file.size > MAX_FILE_BYTES) throw new AvatarUploadError("tooLarge");
  if (file.type === GIF_TYPE && file.size > MAX_GIF_BYTES) throw new AvatarUploadError("gifTooLarge");
  if (!file.size) throw new AvatarUploadError("unreadable");
}

function base64(bytes: Uint8Array): string {
  let binary = "";
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000));
  return btoa(binary);
}

/** Decode locally, crop the centre square, and keep the persisted/synced image small.
 *  GIFs keep their original bytes (and animation); the avatar frame covers the centre square. */
export async function prepareCustomAvatar(file: File): Promise<string> {
  validateAvatarFile(file);
  const bytes = new Uint8Array(await file.arrayBuffer());
  if (!avatarImageDimensions(bytes, file.type.slice("image/".length))) throw new AvatarUploadError("unreadable");
  const source = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new AvatarUploadError("unreadable"));
      img.src = source;
    });
    if (!image.naturalWidth || !image.naturalHeight || image.naturalWidth * image.naturalHeight > MAX_IMAGE_PIXELS) {
      throw new AvatarUploadError("unreadable");
    }
    if (file.type === GIF_TYPE) return `data:${GIF_TYPE};base64,${base64(bytes)}`;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = AVATAR_SIZE;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new AvatarUploadError("unreadable");
    const side = Math.min(image.naturalWidth, image.naturalHeight);
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(image, (image.naturalWidth - side) / 2, (image.naturalHeight - side) / 2, side, side, 0, 0, AVATAR_SIZE, AVATAR_SIZE);
    let result = canvas.toDataURL("image/webp", 0.88);
    if (!result.startsWith("data:image/webp;") || result.length > 192 * 1024) {
      result = canvas.toDataURL("image/jpeg", 0.75);
    }
    return result;
  } finally {
    URL.revokeObjectURL(source);
  }
}
