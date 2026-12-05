import { create } from 'zustand'
import type { Activity, Category, DevicePreset, Report, ViewportInfo } from './types'
import { call, onConnection, onEvent } from './rpc'

export type Zoom = 'fit' | number
export type Panel = 'device' | 'element' | 'issues' | 'console' | 'network' | 'activity'

export interface SyncOptions {
  navigation: boolean
  reload: boolean
  history: boolean
  scroll: boolean
  orientation: boolean
}

interface State {
  connected: boolean
  viewports: ViewportInfo[]
  order: number[]
  activeId: number | null
  maximizedId: number | null
  minimized: number[]
  url: string
  zoom: Zoom
  columns: number
  libraryOpen: boolean
  compareOpen: boolean
  libraryCategory: string
  inspectorOpen: boolean
  sidebarOpen: boolean
  panel: Panel
  sync: SyncOptions
  builtin: DevicePreset[]
  custom: DevicePreset[]
  favorites: string[]
  recent: string[]
  activity: Activity[]
  lastMcpAt: number
  overlayBlockers: number
  toast: { text: string; tone: 'info' | 'error' } | null
  report: Report | null
  testing: boolean
  layoutTick: number
  picking: number | null
  dragId: number | null
  resources: { rssMB: number; cpuPercent: number; processes: number; systemTotalMB: number; systemAvailableMB: number } | null
}

const saved = (() => {
  try { return JSON.parse(localStorage.getItem('viewport.ui') ?? '{}') } catch { return {} }
})()

export const useStore = create<State>(() => ({
  connected: false,
  viewports: [],
  order: [],
  activeId: null,
  maximizedId: null,
  minimized: [],
  url: saved.url ?? '',
  zoom: saved.zoom ?? 'fit',
  columns: saved.columns ?? 0,
  libraryOpen: false,
  compareOpen: false,
  libraryCategory: 'all',
  inspectorOpen: saved.inspectorOpen ?? true,
  sidebarOpen: saved.sidebarOpen ?? true,
  panel: 'device',
  sync: { navigation: true, reload: true, history: false, scroll: false, orientation: false, ...saved.sync },
  builtin: [],
  custom: [],
  favorites: [],
  recent: [],
  activity: [],
  lastMcpAt: 0,
  overlayBlockers: 0,
  toast: null,
  report: null,
  testing: false,
  resources: null,
  layoutTick: 0,
  picking: null,
  dragId: null,
}))

export const set = useStore.setState
export const get = useStore.getState

useStore.subscribe((s) => {
  const ws = { url: s.url, zoom: s.zoom, columns: s.columns, inspectorOpen: s.inspectorOpen, sidebarOpen: s.sidebarOpen, sync: s.sync,
    devices: s.order.map((id) => { const v = s.viewports.find((x) => x.id === id); return v && { id: v.device.id, device: v.device.category === 'custom' || v.device.id.startsWith('custom-size-') ? v.device : undefined, orientation: v.orientation } }).filter(Boolean) }
  localStorage.setItem('viewport.ui', JSON.stringify(ws))
})

export function toast(text: string, tone: 'info' | 'error' = 'info') {
  set({ toast: { text, tone } })
  setTimeout(() => { if (get().toast?.text === text) set({ toast: null }) }, 3200)
}

export function orderedViewports(s: State = get()) {
  return s.order.map((id) => s.viewports.find((v) => v.id === id)).filter((v): v is ViewportInfo => !!v)
}

function upsert(v: ViewportInfo) {
  set((s) => {
    const exists = s.viewports.some((x) => x.id === v.id)
    return {
      viewports: exists ? s.viewports.map((x) => (x.id === v.id ? v : x)) : [...s.viewports, v],
      order: s.order.includes(v.id) ? s.order : [...s.order, v.id],
      activeId: s.activeId ?? v.id,
    }
  })
}

let restored = false

async function bootstrap() {
  const [lib, list] = await Promise.all([call('library_get'), call<ViewportInfo[]>('get_viewports')])
  set({ builtin: lib.builtin, custom: lib.custom, favorites: lib.favorites, recent: lib.recent })
  if (!get().url && lib.workspaceUrl && lib.workspaceUrl !== 'about:blank' && !lib.workspaceUrl.includes('/start')) set({ url: lib.workspaceUrl })
  if (list.length) {
    set({ viewports: list, order: list.map((v) => v.id), activeId: list[0].id })
  } else if (!restored) {
    restored = true
    const devices: { id: string; device?: DevicePreset; orientation?: string }[] =
      saved.devices?.length ? saved.devices : [{ id: 'apple-iphone-15' }, { id: 'apple-ipad-mini-6th-generation' }, { id: 'laptop-standard-1366-768' }]
    const url = get().url || undefined
    for (const d of devices) {
      await call('add_viewport', { device_id: d.id, device: d.device, orientation: d.orientation, url }).catch(() => {})
    }
  }
}

let lastScrollSync: boolean | null = null
useStore.subscribe((s) => {
  if (s.connected && s.sync.scroll !== lastScrollSync) {
    lastScrollSync = s.sync.scroll
    call('set_sync', { scroll: s.sync.scroll }).catch(() => {})
  }
})

onConnection((up) => {
  if (!up) lastScrollSync = null
  set({ connected: up })
  if (up) bootstrap().catch((e) => toast(e.message, 'error'))
})

onEvent((msg) => {
  switch (msg.type) {
    case 'viewport': upsert(msg.viewport); break
    case 'viewport_removed':
      set((s) => ({
        viewports: s.viewports.filter((v) => v.id !== msg.id),
        order: s.order.filter((id) => id !== msg.id),
        activeId: s.activeId === msg.id ? s.order.find((id) => id !== msg.id) ?? null : s.activeId,
        maximizedId: s.maximizedId === msg.id ? null : s.maximizedId,
        minimized: s.minimized.filter((x) => x !== msg.id),
      }))
      break
    case 'maximize': set({ maximizedId: msg.id ?? null }); break
    case 'activity':
      set((s) => {
        const a = msg as Activity
        const lastMcpAt = a.source === 'mcp' ? Date.now() : s.lastMcpAt
        if (a.status !== 'running') {
          // Complete the matching running entry instead of adding a second row.
          const i = s.activity.findIndex((x) => x.status === 'running' && x.tool === a.tool && x.viewport === a.viewport && x.source === a.source)
          if (i >= 0) {
            const done = { ...s.activity[i], status: a.status, durationMs: a.at - s.activity[i].at, error: a.status === 'error' ? a.message : undefined }
            return { activity: [...s.activity.slice(0, i), done, ...s.activity.slice(i + 1)], lastMcpAt }
          }
        }
        return { activity: [a, ...s.activity].slice(0, 400), lastMcpAt }
      })
      break
    case 'library': set({ custom: msg.custom, favorites: msg.favorites }); break
    case 'report': set({ report: msg.report }); break
    case 'resources': set({ resources: msg }); break
    case 'workspace_url': if (!String(msg.url).includes('/start')) set({ url: msg.url }); break
    case 'layout_request': set((s) => ({ layoutTick: s.layoutTick + 1 })); break
  }
})

export async function refreshLibrary() {
  const lib = await call('library_get')
  set({ builtin: lib.builtin, custom: lib.custom, favorites: lib.favorites, recent: lib.recent })
}

export const CATEGORY_LABELS: Record<Category, string> = {
  iphone: 'iPhone',
  'android-phone': 'Android',
  ipad: 'iPad',
  'android-tablet': 'Android tablet',
  'laptop-small': 'Small laptop',
  'laptop-standard': 'Standard laptop',
  'laptop-large': 'Large laptop',
  'laptop-hidpi': 'High-res laptop',
  chromebook: 'Chromebook',
  desktop: 'Desktop',
  'desktop-qhd': '2K / QHD',
  'desktop-ultrawide': 'Ultrawide',
  'desktop-4k5k': '4K / 5K',
  custom: 'Custom',
}

/** Moves viewport `from` to the position of `to` in the workspace order. */
export function moveViewport(from: number, to: number) {
  if (from === to) return
  set((s) => {
    const order = s.order.filter((id) => id !== from)
    const i = order.indexOf(to)
    if (i < 0) return {}
    order.splice(s.order.indexOf(from) < s.order.indexOf(to) ? i + 1 : i, 0, from)
    return { order }
  })
}
