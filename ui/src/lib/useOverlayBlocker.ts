import { useEffect } from 'react'
import { send } from './rpc'
import { get, set } from './store'

// Native viewports paint above the DOM. While a menu or dialog is open we hide them.
export function useOverlayBlocker(active: boolean) {
  useEffect(() => {
    if (!active) return
    const n = get().overlayBlockers + 1
    set({ overlayBlockers: n })
    if (n === 1) send('set_overlays_visible', { visible: false })
    return () => {
      const m = get().overlayBlockers - 1
      set({ overlayBlockers: m })
      if (m === 0) send('set_overlays_visible', { visible: true })
    }
  }, [active])
}
