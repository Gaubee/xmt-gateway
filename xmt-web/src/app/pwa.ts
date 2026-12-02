// Service-worker registration + safe cache upgrades.
//
// The app uses `autoUpdate`: a freshly deployed build activates its new
// service worker immediately and deletes old versioned caches. The page that
// is already open still holds the old JS in memory, so we reload it — but
// only when the tab is hidden or next becomes visible, never mid-interaction.
// This guarantees users always end up on the new build without a stale-cache
// lock-in and without interrupting whatever they are doing.

import { registerSW } from "virtual:pwa-register"

let pendingReload = false

function safeReload() {
  pendingReload = false
  window.location.reload()
}

export function setupPWA(): void {
  if (!("serviceWorker" in navigator)) return

  registerSW({
    immediate: true,
    onNeedRefresh() {
      // New precache is ready and the new SW is waiting/activating.
      pendingReload = true
      // If the user is not looking at the page, switch right away.
      if (document.visibilityState === "hidden") safeReload()
    },
    onOfflineReady() {
      // Fully cached and usable offline. No UI needed.
    },
  })

  // When the user comes back to the tab and an update is pending, hop to it.
  document.addEventListener("visibilitychange", () => {
    if (pendingReload && document.visibilityState === "visible") safeReload()
  })

  // Edge case: update became ready while hidden and no visibility change fired
  // (e.g. page was restored from bfcache). Catch it on pagehide too.
  window.addEventListener("pagehide", () => {
    if (pendingReload) safeReload()
  })
}
