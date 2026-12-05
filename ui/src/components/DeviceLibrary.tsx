import { Check, Copy, Download, Pencil, Plus, Search, Star, Trash2, Upload, X } from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { addDevices, toggleFavorite } from '../lib/actions'
import { call } from '../lib/rpc'
import { CATEGORY_LABELS, refreshLibrary, set, toast, useStore } from '../lib/store'
import type { Category, DevicePreset } from '../lib/types'
import { Button, IconButton } from './ui'

export function DeviceLibrary() {
  const category = useStore((s) => s.libraryCategory)
  const builtin = useStore((s) => s.builtin)
  const custom = useStore((s) => s.custom)
  const favorites = useStore((s) => s.favorites)
  const recent = useStore((s) => s.recent)
  const [query, setQuery] = useState('')
  const [dpr, setDpr] = useState('any')
  const [orientation, setOrientation] = useState('any')
  const [selected, setSelected] = useState<string[]>([])
  const [editing, setEditing] = useState<DevicePreset | null>(null)
  const fileInput = useRef<HTMLInputElement>(null)

  const all = useMemo(() => [...custom, ...builtin], [custom, builtin])
  const list = useMemo(() => {
    let l = all
    if (category === 'favorites') l = favorites.map((id) => all.find((d) => d.id === id)).filter((d): d is DevicePreset => !!d)
    else if (category === 'recent') l = recent.map((id) => all.find((d) => d.id === id)).filter((d): d is DevicePreset => !!d)
    else if (category !== 'all') l = l.filter((d) => d.category === category)
    const tokens = query.toLowerCase().split(/\s+/).filter(Boolean)
    return l.filter((d) => {
      const words = `${d.name} ${d.manufacturer ?? ''} ${CATEGORY_LABELS[d.category]}`.toLowerCase()
      const size = `${d.viewport.width}x${d.viewport.height}`
      // Words match anywhere in the name; numbers match whole words ("9" ≠ "915") or exact sizes; "390x844" matches the size.
      const matches = (t: string) => {
        if (/^\d+\s*[x×]\s*\d+$/.test(t)) return size === t.replace(/\s|×/g, (c) => (c === '×' ? 'x' : ''))
        if (/^\d+$/.test(t)) return new RegExp(`(^|[^\\d])${t}([^\\d]|$)`).test(words) || String(d.viewport.width) === t || String(d.viewport.height) === t
        return words.includes(t)
      }
      if (!tokens.every(matches)) return false
      if (dpr !== 'any' && (dpr === '3+' ? d.dpr < 3 : Math.abs(d.dpr - Number(dpr)) > 0.3)) return false
      if (orientation !== 'any' && d.defaultOrientation !== orientation) return false
      return true
    })
  }, [all, category, favorites, recent, query, dpr, orientation])

  const title = category === 'all' ? 'All devices' : category === 'favorites' ? 'Favorites' : category === 'recent' ? 'Recently used' : CATEGORY_LABELS[category as Category]
  const toggle = (id: string) => setSelected((s) => (s.includes(id) ? s.filter((x) => x !== id) : [...s, id]))
  const close = () => set({ libraryOpen: false })
  const addSelected = async () => {
    await addDevices(selected.map((id) => all.find((d) => d.id === id)!).filter(Boolean))
    setSelected([])
    close()
  }

  const exportJson = async () => {
    const data = await call('library_export')
    const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' })
    const a = document.createElement('a')
    a.href = URL.createObjectURL(blob)
    a.download = 'viewport-custom-devices.json'
    a.click()
    URL.revokeObjectURL(a.href)
  }
  const importJson = async (file: File) => {
    try {
      const parsed = JSON.parse(await file.text())
      const r = await call<{ imported: number; errors: string[] }>('library_import', { devices: Array.isArray(parsed) ? parsed : [parsed] })
      await refreshLibrary()
      toast(r.errors.length ? `Imported ${r.imported}, skipped ${r.errors.length}: ${r.errors[0]}` : `Imported ${r.imported} devices`, r.errors.length ? 'error' : 'info')
    } catch (e) {
      toast(`Not a valid device file: ${(e as Error).message}`, 'error')
    }
  }

  return (
    <section className="flex min-w-0 flex-1 flex-col bg-ink" onKeyDown={(e) => e.key === 'Escape' && close()}>
      <div className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-5">
        <h1 className="text-[15px] font-semibold">{title}</h1>
        <span className="num text-[12px] text-faint">{list.length}</span>
        <div className="ml-4 flex h-8 w-80 items-center gap-2 rounded-md border border-line bg-panel px-2.5 focus-within:border-blueprint/60">
          <Search size={14} className="text-faint" />
          <input autoFocus value={query} onChange={(e) => setQuery(e.target.value)} placeholder="Search name, brand or 390x844"
            className="h-full min-w-0 flex-1 bg-transparent outline-none placeholder:text-faint" />
        </div>
        <select value={dpr} onChange={(e) => setDpr(e.target.value)} aria-label="Pixel ratio" className="h-8 rounded-md border border-line bg-panel px-2 text-[12.5px] outline-none">
          <option value="any">Any DPR</option><option value="1">1x</option><option value="1.5">1.5x</option><option value="2">2x</option><option value="3+">3x and up</option>
        </select>
        <select value={orientation} onChange={(e) => setOrientation(e.target.value)} aria-label="Orientation" className="h-8 rounded-md border border-line bg-panel px-2 text-[12.5px] outline-none">
          <option value="any">Any orientation</option><option value="portrait">Portrait</option><option value="landscape">Landscape</option>
        </select>
        <span className="flex-1" />
        {category === 'custom' && (
          <>
            <input ref={fileInput} type="file" accept="application/json,.json" hidden onChange={(e) => e.target.files?.[0] && importJson(e.target.files[0])} />
            <Button onClick={() => fileInput.current?.click()}><Upload size={13} />Import</Button>
            <Button onClick={exportJson}><Download size={13} />Export</Button>
          </>
        )}
        <Button variant="outline" onClick={() => setEditing(blankDevice())}><Plus size={13} />Custom device</Button>
        <IconButton label="Close library (Esc)" onClick={close}><X size={16} /></IconButton>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        {list.length === 0 ? (
          <p className="mt-16 text-center text-muted">
            {category === 'favorites' ? 'Star a device to keep it here.' : category === 'custom' ? 'Create a device with your own size, pixel ratio and user agent.' : 'No device matches these filters.'}
          </p>
        ) : (
          <div className="grid gap-2" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(230px, 1fr))' }}>
            {list.map((d) => (
              <DeviceCard key={d.id} d={d} selected={selected.includes(d.id)} favorite={favorites.includes(d.id)} onToggle={() => toggle(d.id)}
                onEdit={d.category === 'custom' ? () => setEditing(d) : undefined}
                onDuplicate={() => setEditing({ ...d, id: '', name: `${d.name} copy`, category: 'custom', kind: 'generic', verification: 'generic' })} />
            ))}
          </div>
        )}
      </div>

      <div className="flex h-12 shrink-0 items-center gap-2 border-t border-line bg-panel px-5">
        <span className="num text-[12.5px] text-muted">{selected.length} selected</span>
        <Button onClick={() => setSelected(Array.from(new Set([...selected, ...list.map((d) => d.id)])))}>Select all</Button>
        <Button onClick={() => setSelected([])} disabled={!selected.length}>Clear selection</Button>
        <span className="flex-1" />
        <Button onClick={close}>Cancel</Button>
        <Button variant="primary" disabled={!selected.length} onClick={addSelected}>
          Add {selected.length || ''} {selected.length === 1 ? 'device' : 'devices'}
        </Button>
      </div>
      {editing && <CustomDeviceForm initial={editing} onClose={() => setEditing(null)} />}
    </section>
  )
}

function DeviceCard({ d, selected, favorite, onToggle, onEdit, onDuplicate }:
  { d: DevicePreset; selected: boolean; favorite: boolean; onToggle: () => void; onEdit?: () => void; onDuplicate: () => void }) {
  return (
    <div
      role="checkbox"
      aria-checked={selected}
      tabIndex={0}
      onClick={onToggle}
      onKeyDown={(e) => (e.key === ' ' || e.key === 'Enter') && (e.preventDefault(), onToggle())}
      className={`group relative flex cursor-default gap-3 rounded-lg border p-3 transition-colors ${selected ? 'border-blueprint/70 bg-blueprint-dim/40' : 'border-line bg-panel hover:border-line-strong'}`}
    >
      <Silhouette d={d} />
      <div className="min-w-0 flex-1">
        <div className="flex items-start gap-1">
          <p className="min-w-0 flex-1 truncate font-medium" title={d.name}>{d.name}</p>
          {selected && <Check size={14} className="shrink-0 text-blueprint" />}
        </div>
        <p className="num mt-0.5 text-[12px] text-muted">{d.viewport.width} × {d.viewport.height} <span className="text-faint">@{d.dpr}x</span></p>
        <p className="mt-1 truncate text-[11.5px] text-faint">
          {CATEGORY_LABELS[d.category]}{d.verification === 'estimated' && ' · estimated spec'}
        </p>
      </div>
      <div className="absolute bottom-2 right-2 flex gap-0.5 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100">
        {onEdit && <IconButton label="Edit" onClick={(e) => { e.stopPropagation(); onEdit() }}><Pencil size={12} /></IconButton>}
        <IconButton label="Duplicate as custom device" onClick={(e) => { e.stopPropagation(); onDuplicate() }}><Copy size={12} /></IconButton>
      </div>
      <button type="button" aria-label={favorite ? 'Remove from favorites' : 'Add to favorites'}
        className={`absolute right-2 top-9 ${favorite ? 'text-warn' : 'text-faint opacity-0 group-hover:opacity-100'}`}
        onClick={(e) => { e.stopPropagation(); toggleFavorite(d.id) }}>
        <Star size={13} className={favorite ? 'fill-warn' : ''} />
      </button>
    </div>
  )
}

/** Device outline drawn to its real aspect ratio. */
function Silhouette({ d }: { d: DevicePreset }) {
  const { width, height } = d.viewport
  const box = 36
  const s = box / Math.max(width, height)
  return (
    <div className="flex h-9 w-9 shrink-0 items-center justify-center">
      <div className={`border border-line-strong ${d.mobile ? 'rounded-[3px]' : 'rounded-[1px]'}`} style={{ width: Math.max(6, width * s), height: Math.max(6, height * s) }} />
    </div>
  )
}

function blankDevice(): DevicePreset {
  return { id: '', kind: 'generic', name: '', manufacturer: '', category: 'custom', viewport: { width: 390, height: 844 }, dpr: 3,
    defaultOrientation: 'portrait', touch: true, mobile: true, verification: 'generic' }
}

function CustomDeviceForm({ initial, onClose }: { initial: DevicePreset; onClose: () => void }) {
  const [d, setD] = useState<DevicePreset>(initial)
  const [error, setError] = useState('')
  const field = 'h-8 w-full rounded-md border border-line bg-ink px-2.5 outline-none focus:border-blueprint/60'
  const save = async (addAfter: boolean) => {
    if (!d.name.trim()) return setError('Give the device a name.')
    try {
      const saved = await call<DevicePreset>('library_save_custom', { device: { ...d, defaultOrientation: d.viewport.width > d.viewport.height ? 'landscape' : 'portrait' } })
      await refreshLibrary()
      if (addAfter) await addDevices([saved])
      onClose()
    } catch (e) {
      setError((e as Error).message)
    }
  }
  const remove = async () => {
    await call('library_delete_custom', { device_id: d.id })
    await refreshLibrary()
    onClose()
  }
  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50" onMouseDown={onClose}>
      <form className="w-[460px] rounded-xl border border-line-strong bg-raised p-5 shadow-2xl" onMouseDown={(e) => e.stopPropagation()}
        onSubmit={(e) => { e.preventDefault(); save(false) }} onKeyDown={(e) => e.key === 'Escape' && onClose()}>
        <h2 className="mb-4 text-[15px] font-semibold">{initial.id ? 'Edit custom device' : 'New custom device'}</h2>
        <div className="grid grid-cols-2 gap-3">
          <label className="col-span-2 text-[12px] text-muted">Name<input autoFocus className={field} value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} /></label>
          <label className="text-[12px] text-muted">Manufacturer<input className={field} value={d.manufacturer ?? ''} onChange={(e) => setD({ ...d, manufacturer: e.target.value })} /></label>
          <label className="text-[12px] text-muted">Category
            <select className={field} value={d.category} onChange={(e) => setD({ ...d, category: e.target.value as Category })}>
              {(Object.keys(CATEGORY_LABELS) as Category[]).map((c) => <option key={c} value={c}>{CATEGORY_LABELS[c]}</option>)}
            </select>
          </label>
          <label className="text-[12px] text-muted">Width (CSS px)<input type="number" min={200} max={8192} className={`${field} num`} value={d.viewport.width} onChange={(e) => setD({ ...d, viewport: { ...d.viewport, width: Number(e.target.value) } })} /></label>
          <label className="text-[12px] text-muted">Height (CSS px)<input type="number" min={200} max={8192} className={`${field} num`} value={d.viewport.height} onChange={(e) => setD({ ...d, viewport: { ...d.viewport, height: Number(e.target.value) } })} /></label>
          <label className="text-[12px] text-muted">Device pixel ratio<input type="number" step={0.125} min={0.5} max={5} className={`${field} num`} value={d.dpr} onChange={(e) => setD({ ...d, dpr: Number(e.target.value) })} /></label>
          <div className="flex items-end gap-4 pb-1.5 text-[12.5px]">
            <label className="flex items-center gap-1.5"><input type="checkbox" checked={d.touch} onChange={(e) => setD({ ...d, touch: e.target.checked })} />Touch</label>
            <label className="flex items-center gap-1.5"><input type="checkbox" checked={d.mobile} onChange={(e) => setD({ ...d, mobile: e.target.checked })} />Mobile</label>
          </div>
          <label className="col-span-2 text-[12px] text-muted">User agent (optional)<input className={`${field} num text-[11.5px]`} value={d.userAgent ?? ''} onChange={(e) => setD({ ...d, userAgent: e.target.value || undefined })} /></label>
        </div>
        {error && <p className="mt-3 text-[12.5px] text-bad">{error}</p>}
        <div className="mt-5 flex items-center gap-2">
          {initial.id && initial.category === 'custom' && <Button className="text-bad" onClick={remove}><Trash2 size={13} />Delete</Button>}
          <span className="flex-1" />
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="outline" type="submit">Save</Button>
          <Button variant="primary" onClick={() => save(true)}>Save and add</Button>
        </div>
      </form>
    </div>
  )
}
