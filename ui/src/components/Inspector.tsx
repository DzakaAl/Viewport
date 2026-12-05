import { Bot, Eraser, RefreshCw } from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { call } from '../lib/rpc'
import { CATEGORY_LABELS, set, useStore, type Panel } from '../lib/store'
import type { Activity, ConsoleEntry, NetworkEntry, ViewportInfo } from '../lib/types'
import { IconButton } from './ui'
import { IssuesPanel } from './IssuesPanel'
import { ElementPanel } from './ElementPanel'

const TABS: { id: Panel; label: string }[] = [
  { id: 'device', label: 'Device' },
  { id: 'element', label: 'Element' },
  { id: 'issues', label: 'Issues' },
  { id: 'console', label: 'Console' },
  { id: 'network', label: 'Net' },
  { id: 'activity', label: 'AI' },
]

export function Inspector() {
  const panel = useStore((s) => s.panel)
  const v = useStore((s) => s.viewports.find((x) => x.id === s.activeId))
  const report = useStore((s) => s.report)
  return (
    <aside className="flex w-[340px] shrink-0 flex-col border-l border-line bg-panel">
      <div className="flex h-10 shrink-0 items-end gap-2.5 border-b border-line px-3">
        {TABS.map((t) => (
          <button key={t.id} type="button" onClick={() => set({ panel: t.id })}
            className={`-mb-px h-9 border-b-2 text-[12.5px] ${panel === t.id ? 'border-blueprint text-fg' : 'border-transparent text-muted hover:text-fg'}`}>
            {t.label}
            {t.id === 'console' && v && v.consoleErrors > 0 && <span className="num ml-1 text-2xs text-bad">{v.consoleErrors}</span>}
            {t.id === 'issues' && report && <span className="num ml-1 text-2xs text-faint">{(report.summary.critical ?? 0) + (report.summary.high ?? 0) + (report.summary.medium ?? 0) + (report.summary.low ?? 0)}</span>}
            {t.id === 'network' && v && v.failedRequests > 0 && <span className="num ml-1 text-2xs text-bad">{v.failedRequests}</span>}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {panel === 'activity' ? <ActivityPanel /> : panel === 'issues' ? <IssuesPanel /> : panel === 'element' ? <ElementPanel /> : !v ? <p className="p-4 text-muted">Select a viewport to inspect it.</p>
          : panel === 'device' ? <DevicePanel v={v} /> : panel === 'console' ? <ConsolePanel v={v} /> : <NetworkPanel v={v} />}
      </div>
    </aside>
  )
}

function Row({ k, children }: { k: string; children: React.ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-4 py-1">
      <span className="text-muted">{k}</span>
      <span className="min-w-0 truncate text-right">{children}</span>
    </div>
  )
}

function DevicePanel({ v }: { v: ViewportInfo }) {
  const d = v.device
  return (
    <div className="p-4">
      <p className="text-[14px] font-semibold">{d.name}</p>
      <p className="mb-3 text-[12px] text-muted">{[d.manufacturer, CATEGORY_LABELS[d.category], d.releaseYear].filter(Boolean).join(', ')}</p>
      <Row k="CSS viewport"><span className="num">{v.width} × {v.height}</span></Row>
      <Row k="Pixel ratio"><span className="num">{v.dpr}</span></Row>
      <Row k="Rendered pixels"><span className="num">{Math.round(v.width * v.dpr)} × {Math.round(v.height * v.dpr)}</span></Row>
      {d.screen && <Row k="Physical screen"><span className="num">{d.screen.width} × {d.screen.height}</span></Row>}
      <Row k="Orientation">{v.orientation}</Row>
      <Row k="Touch / mobile">{d.touch ? 'touch' : 'no touch'}, {d.mobile ? 'mobile' : 'desktop'}</Row>
      <Row k="Shown at"><span className="num">{Math.round(v.scale * 100)}%</span></Row>
      <Row k="Spec">{d.verification === 'verified' ? 'verified' : d.verification === 'estimated' ? 'estimated' : 'generic size'}</Row>
      {d.source && <Row k="Source">{d.source.url ? <a className="text-blueprint hover:underline" href={d.source.url} target="_blank" rel="noreferrer">{d.source.label}</a> : d.source.label}</Row>}
      <div className="my-3 h-px bg-line" />
      <Row k="Page"><span title={v.title}>{v.title || 'Untitled'}</span></Row>
      <p className="num mt-1 break-all text-[11.5px] text-faint">{v.url}</p>
      {d.userAgent && <><p className="mt-3 text-muted">User agent</p><p className="num mt-1 break-all text-[11px] text-faint">{d.userAgent}</p></>}
    </div>
  )
}

function usePoll<T>(fetcher: () => Promise<T>, deps: unknown[]) {
  const [data, setData] = useState<T | null>(null)
  const load = useCallback(() => { fetcher().then(setData).catch(() => {}) }, deps) // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => { load(); const t = setInterval(load, 1500); return () => clearInterval(t) }, [load])
  return [data, load] as const
}

const LEVEL_COLOR: Record<string, string> = { error: 'text-bad', warning: 'text-warn', info: 'text-fg', debug: 'text-faint' }

function ConsolePanel({ v }: { v: ViewportInfo }) {
  const [level, setLevel] = useState('all')
  const [data, reload] = usePoll(() => call<{ entries: ConsoleEntry[] }>('get_console', { id: v.id }), [v.id, v.consoleErrors, v.consoleWarnings])
  const entries = (data?.entries ?? []).filter((e) => level === 'all' || e.level === level).slice().reverse()
  return (
    <div>
      <div className="sticky top-0 flex items-center gap-1 border-b border-line bg-panel px-3 py-1.5">
        {['all', 'error', 'warning', 'info'].map((l) => (
          <button key={l} type="button" onClick={() => setLevel(l)} className={`rounded px-1.5 py-0.5 text-[12px] ${level === l ? 'bg-raised text-fg' : 'text-muted hover:text-fg'}`}>{l}</button>
        ))}
        <span className="flex-1" />
        <IconButton label="Clear" onClick={() => call('clear_logs', { id: v.id }).then(reload)}><Eraser size={13} /></IconButton>
      </div>
      {entries.length === 0 && <p className="p-4 text-muted">No console messages.</p>}
      {entries.map((e, i) => (
        <div key={i} className="border-b border-line/60 px-3 py-1.5">
          <p className={`num whitespace-pre-wrap break-words text-[11.5px] ${LEVEL_COLOR[e.level]}`}>{e.text}</p>
          {e.url && <p className="num truncate text-[10.5px] text-faint">{e.url}{e.line != null && `:${e.line + 1}`}</p>}
        </div>
      ))}
    </div>
  )
}

function NetworkPanel({ v }: { v: ViewportInfo }) {
  const [failedOnly, setFailedOnly] = useState(false)
  const [data, reload] = usePoll(() => call<{ entries: NetworkEntry[] }>('get_network', { id: v.id, failed_only: failedOnly }), [v.id, failedOnly, v.loading])
  const entries = (data?.entries ?? []).slice().reverse()
  return (
    <div>
      <div className="sticky top-0 flex items-center gap-2 border-b border-line bg-panel px-3 py-1.5 text-[12px]">
        <label className="flex items-center gap-1.5 text-muted"><input type="checkbox" checked={failedOnly} onChange={(e) => setFailedOnly(e.target.checked)} />Failed only</label>
        <span className="flex-1" />
        <span className="num text-faint">{entries.length}</span>
        <IconButton label="Refresh" onClick={reload}><RefreshCw size={12} /></IconButton>
      </div>
      {entries.map((e) => (
        <div key={e.requestId} className="flex items-center gap-2 border-b border-line/60 px-3 py-1" title={e.url}>
          <span className={`num w-8 shrink-0 text-[11px] ${e.failed ? 'text-bad' : 'text-muted'}`}>{e.status ?? (e.failed ? 'ERR' : '…')}</span>
          <span className="num min-w-0 flex-1 truncate text-[11.5px]">{shortUrl(e.url)}</span>
          <span className="num shrink-0 text-[10.5px] text-faint">{e.durationMs != null ? `${e.durationMs}ms` : e.error ?? ''}</span>
        </div>
      ))}
    </div>
  )
}

function shortUrl(u: string) {
  try { const x = new URL(u); return (x.pathname + x.search).replace(/^\/$/, x.host) || x.host } catch { return u }
}

function ActivityPanel() {
  const activity = useStore((s) => s.activity)
  if (!activity.length) {
    return (
      <div className="p-4 text-muted">
        <Bot size={18} className="mb-2 text-faint" />
        <p>Nothing yet. When Claude Code or another MCP client uses Viewport, every screenshot, click and inspection shows up here as it happens.</p>
        <p className="mt-3">Connect it with:</p>
        <p className="num mt-1 select-text rounded-md bg-ink p-2 text-[11.5px] text-fg">claude mcp add viewport -- viewport mcp</p>
      </div>
    )
  }
  const mcp = activity.filter((a) => a.source === 'mcp')
  const errors = activity.filter((a) => a.status === 'error').length
  const span = mcp.length > 1 ? mcp[0].at - mcp[mcp.length - 1].at : 0
  const viewportsTouched = new Set(mcp.map((a) => a.viewport).filter((v) => v != null)).size
  return (
    <div>
      <div className="sticky top-0 z-10 border-b border-line bg-panel px-3 py-2 text-[12px] text-muted">
        <span className="num text-fg">{mcp.length}</span> AI actions
        {viewportsTouched > 0 && <> on <span className="num text-fg">{viewportsTouched}</span> viewport{viewportsTouched === 1 ? '' : 's'}</>}
        {span > 0 && <> over <span className="num text-fg">{formatSpan(span)}</span></>}
        {errors > 0 && <span className="text-bad"> · {errors} failed</span>}
      </div>
      <div className="py-1">
        {activity.map((a: Activity, i) => (
          <div key={i} className="flex gap-2 px-3 py-1">
            <span className={`mt-1.5 h-1.5 w-1.5 shrink-0 rounded-full ${a.status === 'error' ? 'bg-bad' : a.status === 'running' ? 'bg-blueprint vp-pulse' : 'bg-ok'}`} />
            <div className="min-w-0 flex-1">
              <p className="truncate text-[12.5px]" title={a.message}><span className="text-muted">{a.source === 'mcp' ? 'AI' : a.source}</span> {a.message || a.tool}</p>
              <p className="num text-[10.5px] text-faint">
                {new Date(a.at).toLocaleTimeString()}
                {a.durationMs != null && ` · ${a.durationMs < 1000 ? `${a.durationMs}ms` : `${(a.durationMs / 1000).toFixed(1)}s`}`}
                {a.error && <span className="text-bad"> · {a.error}</span>}
              </p>
            </div>
          </div>
        ))}
      </div>
    </div>
  )
}

function formatSpan(ms: number) {
  const m = Math.floor(ms / 60000), sec = Math.round((ms % 60000) / 1000)
  return m ? `${m}m ${sec}s` : `${sec}s`
}
