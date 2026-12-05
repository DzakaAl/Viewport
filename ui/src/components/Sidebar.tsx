import { useShallow } from 'zustand/react/shallow'
import { GripVertical, History, LayoutGrid, Save, Star, Trash2 } from 'lucide-react'
import { deviceIcon } from './ViewportFrame'
import { useMemo, useState } from 'react'
import { addDevices, focusViewport } from '../lib/actions'
import { call } from '../lib/rpc'
import { CATEGORY_LABELS, get, moveViewport, orderedViewports, set, toast, useStore } from '../lib/store'
import type { Category, DevicePreset } from '../lib/types'

interface Session { name: string; url: string; devices: { id: string; device?: DevicePreset; orientation: string }[] }

const loadSessions = (): Session[] => { try { return JSON.parse(localStorage.getItem('viewport.sessions') ?? '[]') } catch { return [] } }

export function Sidebar() {
  const viewports = useStore(useShallow((s) => orderedViewports(s)))
  const activeId = useStore((s) => s.activeId)
  const favorites = useStore((s) => s.favorites)
  const libraryOpen = useStore((s) => s.libraryOpen)
  const libraryCategory = useStore((s) => s.libraryCategory)
  const custom = useStore((s) => s.custom)
  const builtin = useStore((s) => s.builtin)
  const all = useMemo(() => [...custom, ...builtin], [custom, builtin])
  const [dragId, setDragId] = useState<number | null>(null)
  const [sessions, setSessions] = useState(loadSessions)

  const favDevices = favorites.map((id) => all.find((d) => d.id === id)).filter((d): d is DevicePreset => !!d)
  const reorder = (targetId: number) => {
    if (dragId != null) moveViewport(dragId, targetId)
  }

  const saveSession = () => {
    const s = get()
    const name = `${new URL(s.url.includes('://') ? s.url : `http://${s.url || 'blank'}`).host || 'Session'} · ${orderedViewports(s).length} devices`
    const session: Session = { name, url: s.url, devices: orderedViewports(s).map((v) => ({ id: v.device.id, device: v.device, orientation: v.orientation })) }
    const next = [session, ...sessions.filter((x) => x.name !== name)].slice(0, 12)
    localStorage.setItem('viewport.sessions', JSON.stringify(next))
    setSessions(next)
    toast('Session saved')
  }

  const openSession = async (session: Session) => {
    for (const v of orderedViewports()) await call('remove_viewport', { id: v.id })
    set({ url: session.url })
    for (const d of session.devices) {
      await call('add_viewport', { device_id: d.id, device: d.device?.category === 'custom' || d.device?.id.startsWith('custom-size-') ? d.device : undefined, orientation: d.orientation, url: session.url || undefined }).catch(() => {})
    }
  }

  return (
    <aside className="flex w-[220px] shrink-0 flex-col overflow-y-auto border-r border-line bg-panel py-3">
      <Section title="Open devices">
        {viewports.length === 0 && <p className="px-3 text-[12px] text-faint">No devices yet. Pick some from the library below.</p>}
        {viewports.map((v) => (
          <div
            key={v.id}
            draggable
            onDragStart={() => setDragId(v.id)}
            onDragOver={(e) => { e.preventDefault(); reorder(v.id) }}
            onDragEnd={() => setDragId(null)}
            onClick={() => focusViewport(v.id)}
            className={`group mx-1.5 flex cursor-default items-center gap-1.5 rounded-md px-1.5 py-1 ${activeId === v.id ? 'bg-raised text-fg' : 'text-muted hover:bg-raised/60'} ${dragId === v.id ? 'opacity-50' : ''}`}
          >
            <GripVertical size={12} className="-ml-1 shrink-0 text-faint opacity-0 group-hover:opacity-100" />
            {(() => { const I = deviceIcon(v.device.category); return <I size={13} className={`shrink-0 ${activeId === v.id ? 'text-blueprint' : 'text-faint'}`} /> })()}
            <span className="min-w-0 flex-1 truncate">{v.device.name}</span>
            <span className="num text-2xs text-faint">{v.width}</span>
          </div>
        ))}
      </Section>

      <Section title="Device library">
        <NavItem active={libraryOpen && libraryCategory === 'all'} onClick={() => set({ libraryOpen: true, compareOpen: false, libraryCategory: 'all' })}>
          <LayoutGrid size={13} className="shrink-0 text-faint" /><span className="flex-1">All devices</span><span className="num text-2xs text-faint">{all.length}</span>
        </NavItem>
        <NavItem active={libraryOpen && libraryCategory === 'favorites'} onClick={() => set({ libraryOpen: true, compareOpen: false, libraryCategory: 'favorites' })}>
          <Star size={13} className="shrink-0 text-faint" /><span className="flex-1">Favorites</span><span className="num text-2xs text-faint">{favorites.length || ''}</span>
        </NavItem>
        <NavItem active={libraryOpen && libraryCategory === 'recent'} onClick={() => set({ libraryOpen: true, compareOpen: false, libraryCategory: 'recent' })}>
          <History size={13} className="shrink-0 text-faint" /><span className="flex-1">Recently used</span>
        </NavItem>
        <div className="mx-3 my-1.5 h-px bg-line" />
        {(Object.keys(CATEGORY_LABELS) as Category[]).map((c) => {
          const Icon = deviceIcon(c)
          const n = all.filter((d) => d.category === c).length
          return (
            <NavItem key={c} active={libraryOpen && libraryCategory === c} onClick={() => set({ libraryOpen: true, compareOpen: false, libraryCategory: c })}>
              <Icon size={13} className="shrink-0 text-faint" /><span className="flex-1 truncate">{CATEGORY_LABELS[c]}</span><span className="num text-2xs text-faint">{n || ''}</span>
            </NavItem>
          )
        })}
      </Section>

      {favDevices.length > 0 && (
        <Section title="Favorites">
          {favDevices.slice(0, 8).map((d) => (
            <NavItem key={d.id} onClick={() => addDevices([d])} title={`Add ${d.name}`}>
              <Star size={11} className="shrink-0 fill-warn text-warn" />
              <span className="min-w-0 flex-1 truncate">{d.name}</span>
            </NavItem>
          ))}
        </Section>
      )}

      <Section title="Saved sessions" action={<button type="button" title="Save current devices and URL" className="text-faint hover:text-fg" onClick={saveSession}><Save size={12} /></button>}>
        {sessions.length === 0 && <p className="px-3 text-[12px] text-faint">Save a set of devices and a URL to reopen it later.</p>}
        {sessions.map((s) => (
          <div key={s.name} className="group mx-1.5 flex items-center rounded-md px-1.5 py-1 text-muted hover:bg-raised/60">
            <button type="button" className="min-w-0 flex-1 truncate text-left" onClick={() => openSession(s)}>{s.name}</button>
            <button type="button" aria-label={`Delete ${s.name}`} className="opacity-0 group-hover:opacity-100 hover:text-bad"
              onClick={() => { const next = sessions.filter((x) => x !== s); localStorage.setItem('viewport.sessions', JSON.stringify(next)); setSessions(next) }}>
              <Trash2 size={12} />
            </button>
          </div>
        ))}
      </Section>
    </aside>
  )
}

function Section({ title, children, action }: { title: string; children: React.ReactNode; action?: React.ReactNode }) {
  return (
    <div className="mb-4">
      <div className="mb-1 flex items-center justify-between px-3 text-[11.5px] font-medium text-faint">{title}{action}</div>
      {children}
    </div>
  )
}

function NavItem({ children, onClick, title, active }: { children: React.ReactNode; onClick: () => void; title?: string; active?: boolean }) {
  return (
    <button type="button" title={title} onClick={onClick} className={`mx-1.5 flex w-[calc(100%-12px)] items-center gap-2 rounded-md px-2 py-1 text-left ${active ? 'bg-raised text-fg' : 'text-muted hover:bg-raised/60 hover:text-fg'}`}>
      {children}
    </button>
  )
}
