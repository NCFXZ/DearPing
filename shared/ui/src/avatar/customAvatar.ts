const AVATAR_TYPES = new Set(["image/png", "image/jpeg", "image/webp"]);
const MAX_FILE_BYTES = 10 * 1024 * 1024;
const AVATAR_SIZE = 512;
const MAX_AVATAR_SOURCE_LENGTH = 512 * 1024;

export type AvatarUploadFailure = "unsupported" | "tooLarge" | "unreadable";
export class AvatarUploadError extends Error {
  readonly reason: AvatarUploadFailure;
  constructor(reason: AvatarUploadFailure) { super(reason); this.reason = reason; }
}

/** Only embedded raster images are accepted as uploaded avatars. */
export function customAvatarSource(value?: string | null): string | null {
  return value && value.length <= MAX_AVATAR_SOURCE_LENGTH && /^data:image\/(?:png|jpeg|webp);base64,[a-z\d+/]+={0,2}$/i.test(value) ? value : null;
}

export function validateAvatarFile(file: Pick<File, "type" | "size">): void {
  if (!AVATAR_TYPES.has(file.type)) throw new AvatarUploadError("unsupported");
  if (file.size > MAX_FILE_BYTES) throw new AvatarUploadError("tooLarge");
  if (!file.size) throw new AvatarUploadError("unreadable");
}

/** Decode locally, crop the centre square, and keep the persisted/synced image small. */
export async function prepareCustomAvatar(file: File): Promise<string> {
  validateAvatarFile(file);
  const source = URL.createObjectURL(file);
  try {
    const image = await new Promise<HTMLImageElement>((resolve, reject) => {
      const img = new Image();
      img.onload = () => resolve(img);
      img.onerror = () => reject(new AvatarUploadError("unreadable"));
      img.src = source;
    });
    if (!image.naturalWidth || !image.naturalHeight || image.naturalWidth * image.naturalHeight > 40_000_000) {
      throw new AvatarUploadError("unreadable");
    }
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
