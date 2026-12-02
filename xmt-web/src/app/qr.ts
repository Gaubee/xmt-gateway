// Lazily preloaded QR renderer.
//
// The `qrcode` package is fairly large (~50 KB gzipped) and is not needed to
// render the login screen. We kick off its download as soon as this module is
// imported (which happens at app boot, in parallel with the auto-login
// /api/me request), so by the time the user reaches the QR view the library is
// already in memory and rendering is instant.
//
// Key point: this is a PRELOAD, not a lazy "load on demand". It never blocks
// auto-login or first paint — the dynamic import runs in the background.

type QRCodeModule = typeof import("qrcode")

let modPromise: Promise<QRCodeModule> | null = null

/** Start (or reuse) the background download. Safe to call multiple times. */
export function preloadQR(): void {
  if (!modPromise) {
    modPromise = import("qrcode")
    // Swallow load errors here; renderQR will surface them to the caller.
    void modPromise.catch(() => { /* retried by next import attempt below */ })
  }
}

// @types/qrcode uses `export =`, so a dynamic import has no typed `.default`.
// At runtime Vite's CJS interop exposes the module under `.default`; fall back
// to the namespace itself for safety.
type QRCodeAPI = { toDataURL(text: string, options: unknown): Promise<string> }

function resolveAPI(mod: QRCodeModule): QRCodeAPI {
  const anyMod = mod as unknown as { default?: QRCodeAPI; toDataURL?: QRCodeAPI["toDataURL"] }
  return anyMod.default ?? (mod as unknown as QRCodeAPI)
}

async function getQR(): Promise<QRCodeAPI> {
  if (!modPromise) preloadQR()
  try {
    return resolveAPI(await modPromise!)
  } catch {
    // Allow a retry after a transient network failure.
    modPromise = import("qrcode")
    return resolveAPI(await modPromise)
  }
}

export interface RenderOptions {
  width: number
  margin: number
  errorCorrectionLevel: "L" | "M" | "Q" | "H"
}

/** Render payload text to a PNG data URL, awaiting the preloaded library. */
export async function renderQR(text: string, options: RenderOptions): Promise<string> {
  const QRCode = await getQR()
  return QRCode.toDataURL(text, options)
}
