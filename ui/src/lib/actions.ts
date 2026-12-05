import { call, send } from './rpc'
import { get, set, toast } from './store'
import type { DevicePreset, Orientation, ViewportInfo } from './types'

const wrap = <A extends unknown[]>(fn: (...a: A) => Promise<unknown>) => (...a: A) =>
  fn(...a).catch((e: Error) => toast(e.message, 'error'))

export const openAll = wrap(async (url: string) => {
  if (!url.trim()) return
  set({ url })
  await call('navigate_all', { url })
})

export const navigateOne = wrap(async (id: number, url: string) => {
  if (get().sync.navigation) return openAll(url)
  await call('navigate', { id, url })
})

export const reload = wrap(async (id: number, hard = false) => {
  if (get().sync.reload) return call('reload_all', { ignore_cache: hard })
  await call('reload_viewport', { id, ignore_cache: hard })
})

export const reloadAll = wrap((hard = false) => call('reload_all', { ignore_cache: hard }))

export const history = wrap(async (id: number | null, action: 'go_back' | 'go_forward' | 'stop_loading') => {
  if (id == null || (action !== 'stop_loading' && get().sync.history)) return call(action, { all: true })
  await call(action, { id })
})

export const addDevices = wrap(async (devices: DevicePreset[]) => {
  const url = get().url || undefined
  for (const d of devices) {
    await call('add_viewport', { device_id: d.id, device: d.category === 'custom' ? d : undefined, url })
  }
  toast(devices.length === 1 ? `Added ${devices[0].name}` : `Added ${devices.length} devices`)
})

export const removeViewport = wrap((id: number) => call('remove_viewport', { id }))

export const rotate = wrap(async (v: ViewportInfo) => {
  const orientation: Orientation = v.orientation === 'portrait' ? 'landscape' : 'portrait'
  const targets = get().sync.orientation ? get().viewports.filter((x) => x.device.mobile || x.device.touch || x.id === v.id) : [v]
  for (const t of targets) await call('set_orientation', { id: t.id, orientation })
})

export const recover = wrap((id: number) => call('recover_viewport', { id }))

export const saveScreenshot = wrap(async (id: number, fullPage = false) => {
  const r = await call<{ path: string }>('save_screenshot', { id, full_page: fullPage })
  toast(`Saved ${r.path}`)
})

export const toggleFavorite = wrap(async (deviceId: string) => {
  const r = await call<{ favorites: string[] }>('library_toggle_favorite', { device_id: deviceId })
  set({ favorites: r.favorites })
})

export function focusViewport(id: number) {
  set({ activeId: id })
  send('focus_viewport', { id })
}
