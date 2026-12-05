import { useShallow } from 'zustand/react/shallow'
import { Camera, Columns3, Minus, Plus, ScanLine } from 'lucide-react'
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { fitScale, flow, PAD } from '../lib/layout'
import { call, send } from '../lib/rpc'
import { orderedViewports, set, toast, useStore } from '../lib/store'
import { Button, IconButton } from './ui'
import { ViewportFrame } from './ViewportFrame'
import { Onboarding } from './Onboarding'

const ZOOMS = [0.1, 0.15, 0.2, 0.25, 0.33, 0.5, 0.67, 0.75, 1, 1.25, 1.5]

export function Workspace() {
  const viewports = useStore(useShallow((s) => orderedViewports(s)))
  const zoom = useStore((s) => s.zoom)
  const columns = useStore((s) => s.columns)
  const maximizedId = useStore((s) => s.maximizedId)
  const minimized = useStore((s) => s.minimized)
  const blocked = useStore((s) => s.libraryOpen || s.compareOpen)
  const layoutTick = useStore((s) => s.layoutTick)
  const scroller = useRef<HTMLDivElement>(null)
  const bodies = useRef(new Map<number, HTMLDivElement>())
  const [size, setSize] = useState({ w: 0, h: 0 })
  const [scrollTick, setScrollTick] = useState(0)

  useLayoutEffect(() => {
    const el = scroller.current
    if (!el) return
    const ro = new ResizeObserver(() => setSize({ w: el.clientWidth, h: el.clientHeight }))
    ro.observe(el)
    return () => ro.disconnect()
  }, [])

  const shown = maximizedId != null ? viewports.filter((v) => v.id === maximizedId) : viewports
  const boxes = useMemo(() => shown.filter((v) => !minimized.includes(v.id)).map((v) => ({ id: v.id, w: v.width, h: v.height })), [shown, minimized])
  const scale = zoom === 'fit' || maximizedId != null ? fitScale(boxes, size.w, size.h, columns) : zoom
  const { placed, contentW, contentH } = useMemo(() => flow(boxes, scale, size.w, columns), [boxes, scale, size.w, columns])
  const scaleRef = useRef(scale)
  scaleRef.current = scale

  // Report where each viewport body sits so the core can place the native browser there.
  const report = useCallback(() => {
    const host = scroller.current?.getBoundingClientRect()
    if (!host) return
    const slots = viewports.map((v) => {
      const el = bodies.current.get(v.id)
      if (!el || blocked || minimized.includes(v.id) || (maximizedId != null && v.id !== maximizedId)) return { id: v.id, x: 0, y: 0, width: 0, height: 0, scale: scaleRef.current, visible: false }
      const r = el.getBoundingClientRect()
      // Native views can't be clipped, so a frame is shown only when fully inside the workspace.
      const inside = r.top >= host.top - 0.5 && r.left >= host.left - 0.5 && r.bottom <= host.bottom + 0.5 && r.right <= host.right + 0.5
      return { id: v.id, x: Math.round(r.left), y: Math.round(r.top), width: Math.round(r.width), height: Math.round(r.height), scale: scaleRef.current, visible: inside }
    })
    send('layout', { slots })
    return slots
  }, [viewports, blocked, maximizedId, minimized])

  const [hiddenIds, setHiddenIds] = useState<Set<number>>(new Set())
  useEffect(() => {
    const id = requestAnimationFrame(() => {
      const slots = report()
      if (slots) {
        const next = slots.filter((s) => !s.visible).map((s) => s.id).sort().join(',')
        setHiddenIds((prev) => ([...prev].sort().join(',') === next ? prev : new Set(next ? next.split(',').map(Number) : [])))
      }
    })
    return () => cancelAnimationFrame(id)
  }, [report, placed, scrollTick, size, layoutTick])

  useEffect(() => {
    const onResize = () => setScrollTick((n) => n + 1)
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [])

  // Zoom belongs to the device area only; the app UI itself never scales.
  useEffect(() => {
    const el = scroller.current
    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      if (el && el.contains(e.target as Node)) stepZoomRef.current(e.deltaY < 0 ? 1 : -1)
    }
    const onKey = (e: KeyboardEvent) => {
      if (!(e.ctrlKey || e.metaKey)) return
      if (e.key === '=' || e.key === '+') { e.preventDefault(); stepZoomRef.current(1) }
      if (e.key === '-' || e.key === '_') { e.preventDefault(); stepZoomRef.current(-1) }
    }
    window.addEventListener('wheel', onWheel, { passive: false })
    window.addEventListener('keydown', onKey)
    return () => { window.removeEventListener('wheel', onWheel); window.removeEventListener('keydown', onKey) }
  }, [])

  const stepZoom = (dir: 1 | -1) => {
    const cur = scale
    const next = dir > 0 ? ZOOMS.find((z) => z > cur + 0.001) : [...ZOOMS].reverse().find((z) => z < cur - 0.001)
    set({ zoom: next ?? (dir > 0 ? ZOOMS[ZOOMS.length - 1] : ZOOMS[0]) })
  }
  const stepZoomRef = useRef(stepZoom)
  stepZoomRef.current = stepZoom

  return (
    <section className="flex min-w-0 flex-1 flex-col">
      <Onboarding />
      <div
        ref={scroller}
        className="relative min-h-0 flex-1 overflow-auto"
        onScroll={() => setScrollTick((n) => n + 1)}
        style={{ backgroundImage: 'radial-gradient(var(--color-line) 1px, transparent 1px)', backgroundSize: '24px 24px', backgroundPosition: `${PAD}px ${PAD}px` }}
      >
        <div className="relative" style={{ width: Math.max(contentW, 1), height: Math.max(contentH, 1) }}>
          {placed.map((p) => {
            const v = shown.find((x) => x.id === p.id)!
            return (
              <ViewportFrame key={p.id} v={v} x={p.x} y={p.y} w={p.w} h={p.h} scale={p.scale} hidden={hiddenIds.has(p.id)}
                bodyRef={(el) => { if (el) bodies.current.set(p.id, el); else bodies.current.delete(p.id) }} />
            )
          })}
        </div>
        {viewports.length === 0 && <EmptyState />}
      </div>
      {maximizedId == null && minimized.length > 0 && (
                <div className="flex shrink-0 flex-wrap items-center gap-2 border-t border-line bg-panel px-4 py-2">
                  {viewports.filter((v) => minimized.includes(v.id)).map((v) => (
                    <button key={v.id} type="button" onClick={() => set((s) => ({ minimized: s.minimized.filter((x) => x !== v.id) }))}
                      className="flex items-center gap-2 rounded-md border border-line px-2 py-1 text-[12px] text-muted hover:border-line-strong hover:text-fg" title="Restore (paused: not rendering)">
                      <span className="h-1.5 w-1.5 rounded-full bg-faint" />{v.device.name}<span className="num text-2xs text-faint">{v.width}</span>
                    </button>
                  ))}
                </div>
              )}
      <footer className="flex h-9 shrink-0 items-center gap-1 border-t border-line bg-panel px-3 text-[12px] text-muted">
        <span className="num">{viewports.length} viewport{viewports.length === 1 ? '' : 's'}</span>
        <Resources />
        {maximizedId != null && <Button className="ml-2 h-6" variant="outline" onClick={() => set({ maximizedId: null })}>Back to grid</Button>}
        <span className="flex-1" />
        <Button className="h-6" disabled={!viewports.length} onClick={() => saveAll(viewports.map((v) => v.id))} title="Save a PNG of every viewport"><Camera size={13} />Save all</Button>
        <div className="mx-2 h-4 w-px bg-line" />
        <Columns3 size={13} className="text-faint" />
        <select value={columns} onChange={(e) => set({ columns: Number(e.target.value) })} aria-label="Columns"
          className="h-6 rounded bg-transparent px-1 text-[12px] outline-none hover:bg-raised">
          <option value={0}>Auto columns</option>
          {[1, 2, 3, 4, 5, 6].map((n) => <option key={n} value={n}>{n} per row</option>)}
        </select>
        <div className="mx-2 h-4 w-px bg-line" />
        <IconButton label="Zoom out devices (Ctrl −, Ctrl+scroll)" onClick={() => stepZoom(-1)}><Minus size={13} /></IconButton>
        <span className="num w-11 text-center">{Math.round(scale * 100)}%</span>
        <IconButton label="Zoom in devices (Ctrl +, Ctrl+scroll)" onClick={() => stepZoom(1)}><Plus size={13} /></IconButton>
        <Button className="h-6" variant={zoom === 'fit' ? 'outline' : 'ghost'} onClick={() => set({ zoom: 'fit' })}><ScanLine size={13} />Fit</Button>
      </footer>
    </section>
  )
}

function EmptyState() {
  return (
    <div className="absolute inset-0 flex items-center justify-center">
      <div className="max-w-sm text-center">
        <p className="text-[15px] font-medium">No devices yet</p>
        <p className="mt-1 text-muted">Pick the phones, tablets and screens you want to test. Each one runs its own Chromium page with separate cookies and storage.</p>
        <Button variant="primary" className="mt-4" onClick={() => set({ libraryOpen: true })}>Choose devices</Button>
      </div>
    </div>
  )
}

function Resources() {
  const r = useStore((s) => s.resources)
  if (!r) return null
  const gb = (mb: number) => (mb >= 1024 ? `${(mb / 1024).toFixed(1)} GB` : `${mb} MB`)
  const low = r.systemAvailableMB < 1024
  return (
    <span className={`num ml-3 ${low ? 'text-warn' : 'text-faint'}`}
      title={`${r.processes} Chromium processes. System memory available: ${gb(r.systemAvailableMB)} of ${gb(r.systemTotalMB)}. Hidden viewports stop rendering to save CPU.`}>
      {gb(r.rssMB)} RAM · {r.cpuPercent}% CPU{low && ' · system memory low'}
    </span>
  )
}

async function saveAll(ids: number[]) {
  try {
    for (const id of ids) await call('save_screenshot', { id })
    toast(`Saved ${ids.length} screenshot${ids.length === 1 ? '' : 's'}`)
    call('open_folder', { which: 'screenshots' }).catch(() => {})
  } catch (e) {
    toast((e as Error).message, 'error')
  }
}
