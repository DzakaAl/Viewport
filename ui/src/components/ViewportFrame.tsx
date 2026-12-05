import { AlertTriangle, ArrowLeft, ArrowRight, Camera, Maximize2, Minimize2, Minus, MoreHorizontal, RotateCw, Smartphone, X } from 'lucide-react'
import { memo, useState } from 'react'
import { focusViewport, history, navigateOne, recover, reload, removeViewport, rotate, saveScreenshot } from '../lib/actions'
import { call } from '../lib/rpc'
import { moveViewport, set, toast, useStore } from '../lib/store'
import type { ViewportInfo } from '../lib/types'
import { useOverlayBlocker } from '../lib/useOverlayBlocker'
import { Ruler } from './Ruler'
import { IconButton } from './ui'

interface Props {
  v: ViewportInfo
  x: number
  y: number
  w: number
  h: number
  scale: number
  hidden: boolean
  bodyRef: (el: HTMLDivElement | null) => void
}

export const ViewportFrame = memo(function ViewportFrame({ v, x, y, w, h, scale, hidden, bodyRef }: Props) {
  const active = useStore((s) => s.activeId === v.id)
  const maximized = useStore((s) => s.maximizedId === v.id)
  const dragging = useStore((s) => s.dragId === v.id)
  const [menu, setMenu] = useState(false)
  const [editing, setEditing] = useState(false)
  const [sizing, setSizing] = useState(false)
  useOverlayBlocker(menu)
  const headerW = Math.max(w, 180)
  const pct = Math.round(scale * 100)

  return (
    <div className="absolute" style={{ left: x, top: y, width: headerW }} onMouseDown={() => focusViewport(v.id)}>
      <div
        draggable
        onDragStart={(e) => { e.dataTransfer.effectAllowed = 'move'; set({ dragId: v.id }) }}
        onDragOver={(e) => { const d = useStore.getState().dragId; if (d != null && d !== v.id) { e.preventDefault(); moveViewport(d, v.id) } }}
        onDragEnd={() => set({ dragId: null })}
        className={`flex h-[30px] cursor-grab items-center gap-1.5 pr-0.5 active:cursor-grabbing ${active ? 'text-fg' : 'text-muted'} ${dragging ? 'opacity-50' : ''}`}
        title="Drag to reorder"
      >
        <span className={`h-1.5 w-1.5 shrink-0 rounded-full ${v.status === 'crashed' ? 'bg-bad' : v.loading ? 'bg-blueprint vp-pulse' : active ? 'bg-blueprint' : 'bg-line-strong'}`} />
        <button type="button" className="min-w-[3.5rem] truncate text-left text-[12.5px] font-medium" title={v.device.name} onClick={() => set({ activeId: v.id, inspectorOpen: true, panel: 'device' })}>
          {v.device.name}
        </button>
        <button type="button" onClick={() => setSizing(true)} className={`num shrink-0 rounded px-0.5 text-2xs text-faint hover:bg-raised hover:text-fg ${w < 270 ? 'hidden' : ''}`} title={`CSS viewport ${v.width}×${v.height}, DPR ${v.dpr}, shown at ${pct}%. Click to change the size.`}>
          {v.width}×{v.height}{w > 320 && <> · {v.dpr}x</>}{w > 380 && <> · {pct}%</>}
        </button>
        {(v.consoleErrors > 0 || v.failedRequests > 0) && (
          <button type="button" className="num flex shrink-0 items-center gap-0.5 text-2xs text-bad" title={`${v.consoleErrors} console errors, ${v.failedRequests} failed requests`}
            onClick={() => set({ activeId: v.id, inspectorOpen: true, panel: v.consoleErrors ? 'console' : 'network' })}>
            <AlertTriangle size={11} />{v.consoleErrors + v.failedRequests}
          </button>
        )}
        <span className="flex-1" />
        <div className="flex shrink-0 items-center">
          {w > 260 && <IconButton label="Rotate" onClick={() => rotate(v)}><Smartphone size={13} className={v.orientation === 'landscape' ? 'rotate-90' : ''} /></IconButton>}
          <IconButton label="Reload" onClick={(e) => reload(v.id, e.shiftKey)}><RotateCw size={13} /></IconButton>
          {!maximized && <IconButton label="Minimize (pauses rendering)" onClick={() => set((s) => ({ minimized: [...s.minimized, v.id] }))}><Minus size={13} /></IconButton>}
          <IconButton label={maximized ? 'Restore grid' : 'Maximize'} onClick={() => set({ maximizedId: maximized ? null : v.id })}>
            {maximized ? <Minimize2 size={13} /> : <Maximize2 size={13} />}
          </IconButton>
          <div className="relative">
            <IconButton label="More" onClick={() => setMenu(!menu)} active={menu}><MoreHorizontal size={14} /></IconButton>
            {menu && (
              <>
                <div className="fixed inset-0 z-40" onClick={() => setMenu(false)} />
                <div className="absolute right-0 top-8 z-50 w-52 rounded-lg border border-line-strong bg-raised p-1 text-[12.5px] shadow-2xl shadow-black/40" onClick={() => setMenu(false)}>
                  <MenuItem icon={<ArrowLeft size={13} />} disabled={!v.canGoBack} onClick={() => history(v.id, 'go_back')}>Back</MenuItem>
                  <MenuItem icon={<ArrowRight size={13} />} disabled={!v.canGoForward} onClick={() => history(v.id, 'go_forward')}>Forward</MenuItem>
                  <MenuItem icon={<RotateCw size={13} />} onClick={() => reload(v.id, true)}>Hard reload</MenuItem>
                  <MenuItem icon={<Smartphone size={13} />} onClick={() => rotate(v)}>Rotate to {v.orientation === 'portrait' ? 'landscape' : 'portrait'}</MenuItem>
                  <MenuItem icon={<Camera size={13} />} onClick={() => saveScreenshot(v.id)}>Save screenshot</MenuItem>
                  <MenuItem icon={<Camera size={13} />} onClick={() => saveScreenshot(v.id, true)}>Save full-page screenshot</MenuItem>
                  <MenuItem onClick={() => setEditing(true)}>Open URL in this viewport…</MenuItem>
                  <MenuItem onClick={() => setSizing(true)}>Custom size…</MenuItem>
                  <MenuItem onClick={() => { navigator.clipboard.writeText(v.url); toast('URL copied') }}>Copy URL</MenuItem>
                  <MenuItem disabled={!/^https?:/.test(v.url)} onClick={() => call('open_external', { url: v.url }).catch((e: Error) => toast(e.message, 'error'))}>Open in default browser</MenuItem>
                  <div className="my-1 h-px bg-line" />
                  <MenuItem icon={<X size={13} />} danger onClick={() => removeViewport(v.id)}>Remove viewport</MenuItem>
                </div>
              </>
            )}
          </div>
        </div>
      </div>
      <Ruler cssWidth={v.width} scale={scale} />
      <div
        ref={bodyRef}
        data-viewport-body={v.id}
        className={`relative bg-white outline outline-1 ${active ? 'outline-blueprint/70' : 'outline-line'}`}
        style={{ width: w, height: h }}
      >
        {(hidden || v.status !== 'ready') && (
          <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-raised text-center text-[12px] text-muted">
            {v.status === 'crashed' ? (
              <>
                <span className="text-bad">This page crashed</span>
                <button type="button" className="rounded border border-line-strong px-2 py-0.5 hover:bg-panel" onClick={() => recover(v.id)}>Reload page</button>
              </>
            ) : v.status === 'creating' ? <span className="vp-pulse">Starting browser…</span> : <span>Scroll to show</span>}
          </div>
        )}
      </div>
      {editing && <UrlDialog v={v} onClose={() => setEditing(false)} />}
      {sizing && <SizeDialog v={v} onClose={() => setSizing(false)} />}
    </div>
  )
})

function MenuItem({ icon, children, onClick, disabled, danger }: { icon?: React.ReactNode; children: React.ReactNode; onClick: () => void; disabled?: boolean; danger?: boolean }) {
  return (
    <button type="button" disabled={disabled} onClick={onClick}
      className={`flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-panel disabled:opacity-35 ${danger ? 'text-bad' : ''}`}>
      <span className="w-3.5 text-muted">{icon}</span>{children}
    </button>
  )
}

function UrlDialog({ v, onClose }: { v: ViewportInfo; onClose: () => void }) {
  const [url, setUrl] = useState(v.url)
  const sync = useStore((s) => s.sync.navigation)
  useOverlayBlocker(true)
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 pt-32" onMouseDown={onClose}>
      <form className="w-[520px] rounded-xl border border-line-strong bg-raised p-4 shadow-2xl" onMouseDown={(e) => e.stopPropagation()}
        onSubmit={(e) => { e.preventDefault(); navigateOne(v.id, url); onClose() }}>
        <p className="mb-2 text-[12.5px] text-muted">Open a URL in {v.device.name}{sync && ' (URL sync is on, so every viewport follows)'}</p>
        <input autoFocus value={url} onChange={(e) => setUrl(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && onClose()}
          className="num h-9 w-full rounded-md border border-line bg-ink px-3 outline-none focus:border-blueprint/60" />
      </form>
    </div>
  )
}

const QUICK = [320, 375, 414, 768, 1024, 1280, 1440, 1920]

function SizeDialog({ v, onClose }: { v: ViewportInfo; onClose: () => void }) {
  const [w, setW] = useState(v.width)
  const [h, setH] = useState(v.height)
  const [error, setError] = useState('')
  useOverlayBlocker(true)
  const apply = async (width = w, height = h) => {
    try {
      await call('resize_viewport', { id: v.id, width, height })
      onClose()
    } catch (e) {
      setError((e as Error).message)
    }
  }
  const field = 'num h-9 w-28 rounded-md border border-line bg-ink px-3 outline-none focus:border-blueprint/60'
  return (
    <div className="fixed inset-0 z-50 flex items-start justify-center bg-black/40 pt-32" onMouseDown={onClose}>
      <form className="w-[440px] rounded-xl border border-line-strong bg-raised p-4 shadow-2xl" onMouseDown={(e) => e.stopPropagation()}
        onSubmit={(e) => { e.preventDefault(); apply() }} onKeyDown={(e) => e.key === 'Escape' && onClose()}>
        <p className="mb-3 text-[12.5px] text-muted">CSS viewport for {v.device.name}. Pixel ratio, touch and user agent stay the same.</p>
        <div className="flex items-center gap-2">
          <input autoFocus type="number" min={200} max={8192} value={w} onChange={(e) => setW(Number(e.target.value))} aria-label="Width" className={field} />
          <span className="text-faint">×</span>
          <input type="number" min={200} max={8192} value={h} onChange={(e) => setH(Number(e.target.value))} aria-label="Height" className={field} />
          <span className="flex-1" />
          <button type="submit" className="h-8 rounded-md bg-blueprint px-3 text-[12.5px] font-medium text-ink">Apply</button>
        </div>
        <div className="mt-3 flex flex-wrap gap-1.5">
          {QUICK.map((q) => (
            <button key={q} type="button" onClick={() => apply(q, h)} className={`num rounded-full border px-2 py-0.5 text-[11.5px] ${q === v.width ? 'border-blueprint/60 text-fg' : 'border-line text-muted hover:text-fg'}`}>{q}</button>
          ))}
        </div>
        {error && <p className="mt-2 text-[12px] text-bad">{error}</p>}
      </form>
    </div>
  )
}
