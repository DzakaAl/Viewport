import { Copy, Minus, ArrowLeft, ArrowRight, GitCompare, Link2, PanelLeft, PanelRight, Plus, RotateCw, Settings, Square, X } from 'lucide-react'
import { SettingsDialog } from './SettingsDialog'
import { useEffect, useRef, useState } from 'react'
import { history, openAll, reloadAll } from '../lib/actions'
import { set, useStore } from '../lib/store'
import { useOverlayBlocker } from '../lib/useOverlayBlocker'
import { call } from '../lib/rpc'
import { Button, IconButton, Toggle } from './ui'

function Logo() {
  // Three nested device outlines: phone inside tablet inside screen.
  return (
    <svg width="20" height="20" viewBox="0 0 20 20" fill="none" aria-hidden className="text-blueprint">
      <rect x="1.5" y="3.5" width="17" height="12" rx="1.5" stroke="currentColor" strokeWidth="1.3" />
      <rect x="5.5" y="5.5" width="9" height="12" rx="1.2" stroke="currentColor" strokeWidth="1.3" fill="var(--color-ink)" />
      <rect x="8.5" y="8" width="3" height="7" rx=".8" fill="currentColor" />
    </svg>
  )
}

export function Toolbar() {
  const url = useStore((s) => s.url)
  const activeId = useStore((s) => s.activeId)
  const loading = useStore((s) => s.viewports.some((v) => v.loading))
  const inspectorOpen = useStore((s) => s.inspectorOpen)
  const sidebarOpen = useStore((s) => s.sidebarOpen)
  const [draft, setDraft] = useState(url)
  const [settings, setSettings] = useState(false)
  const input = useRef<HTMLInputElement>(null)
  useEffect(() => setDraft(url), [url])

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'l') { e.preventDefault(); input.current?.select() }
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'r') { e.preventDefault(); reloadAll(e.shiftKey) }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])

  return (
    <header className={`vp-drag flex h-12 shrink-0 items-center gap-2 border-b border-line bg-panel pl-3 ${os === 'mac' ? 'pr-3' : ''}`}>
      {os === 'mac' && <WindowButtons />}
      <IconButton label={sidebarOpen ? 'Collapse sidebar' : 'Expand sidebar'} active={!sidebarOpen} onClick={() => set({ sidebarOpen: !sidebarOpen })}>
        <PanelLeft size={15} />
      </IconButton>
      <div className={`flex shrink-0 items-center gap-2 pl-1 ${sidebarOpen ? 'w-[160px]' : 'w-auto pr-2'}`}>
        <Logo />
        <span className="text-[14px] font-semibold tracking-[-0.01em]">Viewport</span>
      </div>
      <div className="flex items-center">
        <IconButton label="Back" onClick={() => history(activeId, 'go_back')}><ArrowLeft size={15} /></IconButton>
        <IconButton label="Forward" onClick={() => history(activeId, 'go_forward')}><ArrowRight size={15} /></IconButton>
        {loading
          ? <IconButton label="Stop loading" onClick={() => history(null, 'stop_loading')}><Square size={12} /></IconButton>
          : <IconButton label="Reload all (Ctrl+R, Shift for hard reload)" onClick={(e) => reloadAll(e.shiftKey)}><RotateCw size={14} /></IconButton>}
      </div>
      <form
        className="group flex h-8 min-w-0 flex-1 items-center gap-2 rounded-md border border-line bg-ink pl-2.5 pr-1 focus-within:border-blueprint/60"
        onSubmit={(e) => { e.preventDefault(); openAll(draft) }}
      >
        <Link2 size={14} className="shrink-0 text-faint" />
        <input
          ref={input}
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          placeholder="localhost:8000 or https://example.com"
          spellCheck={false}
          className="num h-full min-w-0 flex-1 bg-transparent text-[12.5px] outline-none placeholder:text-faint"
        />
        {draft && <IconButton label="Clear URL" type="button" onClick={() => { setDraft(''); input.current?.focus() }}><X size={13} /></IconButton>}
        <Button variant="primary" type="submit" className="h-6">Open all</Button>
      </form>
      <SyncMenu />
      <Button variant="ghost" onClick={() => set({ compareOpen: true, libraryOpen: false })}><GitCompare size={14} />Compare</Button>
      <Button variant="outline" onClick={() => set({ libraryOpen: true, compareOpen: false, libraryCategory: 'all' })}><Plus size={14} />Add device</Button>
      <McpStatus />
      <IconButton label="Workspace settings" onClick={() => setSettings(true)}><Settings size={15} /></IconButton>
      <IconButton label={inspectorOpen ? 'Collapse inspector' : 'Expand inspector'} active={inspectorOpen} onClick={() => set({ inspectorOpen: !inspectorOpen })}>
        <PanelRight size={15} />
      </IconButton>
      {os !== 'mac' && <WindowButtons />}
      {settings && <SettingsDialog onClose={() => setSettings(false)} />}
    </header>
  )
}

function SyncMenu() {
  const sync = useStore((s) => s.sync)
  const [open, setOpen] = useState(false)
  useOverlayBlocker(open)
  const on = Object.values(sync).filter(Boolean).length
  return (
    <div className="relative">
      <Button variant="ghost" onClick={() => setOpen(!open)} aria-expanded={open} title="Repeat navigation, reload, scroll or rotation across all devices">
        <Link2 size={13} />Sync <span className={`num rounded px-1 text-2xs ${on ? 'bg-blueprint-dim text-blueprint' : 'bg-raised text-faint'}`}>{on}/5</span>
      </Button>
      {open && (
        <>
          <div className="fixed inset-0 z-40" onClick={() => setOpen(false)} />
          <div className="absolute right-0 top-9 z-50 w-64 rounded-lg border border-line-strong bg-raised p-3 shadow-2xl shadow-black/40">
            <p className="mb-2 text-[12px] text-muted">Actions in one viewport repeat in all of them. Clicks and typing always stay independent.</p>
            <Toggle label="URL navigation" checked={sync.navigation} onChange={(v) => set({ sync: { ...sync, navigation: v } })} />
            <Toggle label="Reload" checked={sync.reload} onChange={(v) => set({ sync: { ...sync, reload: v } })} />
            <Toggle label="Back / forward" checked={sync.history} onChange={(v) => set({ sync: { ...sync, history: v } })} />
            <Toggle label="Scroll position" checked={sync.scroll} onChange={(v) => set({ sync: { ...sync, scroll: v } })} />
            <Toggle label="Orientation (phones and tablets)" checked={sync.orientation} onChange={(v) => set({ sync: { ...sync, orientation: v } })} />
          </div>
        </>
      )}
    </div>
  )
}

function McpStatus() {
  const connected = useStore((s) => s.connected)
  const lastMcpAt = useStore((s) => s.lastMcpAt)
  const [, tick] = useState(0)
  useEffect(() => { const t = setInterval(() => tick((n) => n + 1), 5000); return () => clearInterval(t) }, [])
  const aiActive = Date.now() - lastMcpAt < 60_000
  const label = !connected ? 'App offline' : aiActive ? 'AI is working' : 'AI ready'
  const color = !connected ? 'bg-bad' : aiActive ? 'bg-blueprint' : 'bg-ok'
  return (
    <button
      type="button"
      onClick={() => set({ inspectorOpen: true, panel: 'activity' })}
      className="flex h-7 items-center gap-2 rounded-md px-2 text-[12px] text-muted hover:bg-raised hover:text-fg"
      title={aiActive ? 'An AI agent used Viewport in the last minute. Show what it did' : 'Viewport is ready for Claude Code or another MCP client. Show the AI activity log'}
    >
      <span className={`h-1.5 w-1.5 rounded-full ${color} ${aiActive ? 'vp-pulse' : ''}`} />
      {label}
    </button>
  )
}

type Os = 'mac' | 'win' | 'linux'
const os: Os = /Mac/i.test(navigator.userAgent) ? 'mac' : /Win/i.test(navigator.userAgent) ? 'win' : 'linux'

function WindowButtons() {
  const [max, setMax] = useState(false)
  const act = (action: string) => call('window_control', { action }).then((r) => setMax(Boolean((r as { maximized?: boolean }).maximized))).catch(() => {})
  const maxLabel = max ? 'Restore' : 'Maximize'
  if (os === 'mac') {
    // Traffic lights on the left; glyphs appear when hovering the group, like macOS.
    const dot = 'inline-flex h-3 w-3 items-center justify-center rounded-full text-black/60'
    return (
      <div className="vp-nodrag group mr-2 flex items-center gap-2 pl-1">
        <button type="button" aria-label="Close" title="Close" className={`${dot} bg-[#ff5f57]`} onClick={() => act('close')}><X size={8} strokeWidth={3} className="opacity-0 group-hover:opacity-100" /></button>
        <button type="button" aria-label="Minimize" title="Minimize" className={`${dot} bg-[#febc2e]`} onClick={() => act('minimize')}><Minus size={8} strokeWidth={3} className="opacity-0 group-hover:opacity-100" /></button>
        <button type="button" aria-label={maxLabel} title={maxLabel} className={`${dot} bg-[#28c840]`} onClick={() => act('toggle_maximize')}><Square size={6} strokeWidth={3} className="opacity-0 group-hover:opacity-100" /></button>
      </div>
    )
  }
  if (os === 'win') {
    // Windows 11 caption buttons: flat, full-height, red close.
    const base = 'inline-flex h-12 w-[46px] items-center justify-center text-fg transition-colors'
    return (
      <div className="vp-nodrag ml-1 flex self-stretch">
        <button type="button" aria-label="Minimize" title="Minimize" className={`${base} hover:bg-raised`} onClick={() => act('minimize')}><Minus size={14} strokeWidth={1.4} /></button>
        <button type="button" aria-label={maxLabel} title={maxLabel} className={`${base} hover:bg-raised`} onClick={() => act('toggle_maximize')}>{max ? <Copy size={11} strokeWidth={1.4} /> : <Square size={10} strokeWidth={1.4} />}</button>
        <button type="button" aria-label="Close" title="Close" className={`${base} hover:bg-[#c42b1c] hover:text-white`} onClick={() => act('close')}><X size={15} strokeWidth={1.4} /></button>
      </div>
    )
  }
  // GNOME (Adwaita) style: round, subtly filled buttons on the right.
  const base = 'inline-flex h-6 w-6 items-center justify-center rounded-full bg-raised text-fg transition-colors hover:bg-line-strong'
  return (
    <div className="vp-nodrag ml-1 mr-3 flex items-center gap-2">
      <button type="button" aria-label="Minimize" title="Minimize" className={base} onClick={() => act('minimize')}><Minus size={12} /></button>
      <button type="button" aria-label={maxLabel} title={maxLabel} className={base} onClick={() => act('toggle_maximize')}>{max ? <Copy size={10} /> : <Square size={9} />}</button>
      <button type="button" aria-label="Close" title="Close" className={`${base} hover:bg-[#e5484d] hover:text-white`} onClick={() => act('close')}><X size={13} /></button>
    </div>
  )
}
