// A profile picture, made small before it leaves this device: cropped to the middle
// square and drawn at 256×256, as WebP (JPEG where the browser can't make WebP, like
// Safari), under Raptr Cloud's 32 KB limit. A 256 px WebP is a few KB; a very busy photo
// steps down in quality, then to 160 px, until it fits.

const SIZES = [256, 160];
export const LIMIT = 32 * 1024;
const TRIES: [string, number][] = [
  ["image/webp", 0.86],
  ["image/webp", 0.7],
  ["image/webp", 0.5],
  ["image/jpeg", 0.86],
  ["image/jpeg", 0.7],
  ["image/jpeg", 0.5],
];

async function decode(file: Blob): Promise<CanvasImageSource & { width: number; height: number }> {
  try {
    return await createImageBitmap(file);
  } catch {
    // Some formats only an <img> decodes. A data: URL, since the web app's CSP has no blob:.
    const url = await new Promise<string>((resolve, reject) => {
      const r = new FileReader();
      r.onload = () => resolve(String(r.result));
      r.onerror = () => reject(r.error);
      r.readAsDataURL(file);
    });
    const img = new Image();
    img.src = url;
    await img.decode();
    return img;
  }
}

export async function squarePicture(file: Blob): Promise<{ blob: Blob; type: string }> {
  if (file.type && !file.type.startsWith("image/"))
    throw new Error("That isn't a picture. Choose a PNG, JPEG, WebP or similar.");
  let image: Awaited<ReturnType<typeof decode>>;
  try {
    image = await decode(file);
  } catch {
    throw new Error("That picture couldn't be read. Try a PNG or JPEG.");
  }
  const side = Math.min(image.width, image.height);
  try {
    for (const size of SIZES) {
      const canvas = document.createElement("canvas");
      canvas.width = size;
      canvas.height = size;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("This browser can't resize pictures.");
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(
        image,
        (image.width - side) / 2,
        (image.height - side) / 2,
        side,
        side,
        0,
        0,
        size,
        size,
      );
      for (const [type, quality] of TRIES) {
        const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, type, quality));
        // A browser that can't make the type hands back PNG instead: try the next.
        if (blob && blob.type === type && blob.size <= LIMIT) return { blob, type };
      }
    }
  } finally {
    if ("close" in image && typeof image.close === "function") image.close();
  }
  throw new Error("That picture couldn't be made small enough. Try another.");
}
