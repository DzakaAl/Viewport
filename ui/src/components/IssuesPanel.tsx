import { Copy, Play } from 'lucide-react'
import { useEffect, useState } from 'react'
import { focusViewport } from '../lib/actions'
import { call } from '../lib/rpc'
import { get, set, toast, useStore } from '../lib/store'
import type { Issue, Report, Severity } from '../lib/types'
import { Button } from './ui'

const ORDER: Severity[] = ['critical', 'high', 'medium', 'low', 'suggestion']
const TONE: Record<Severity, string> = {
  critical: 'text-bad', high: 'text-bad', medium: 'text-warn', low: 'text-muted', suggestion: 'text-faint',
}

export async function runTest(ids?: number[]) {
  set({ testing: true })
  try {
    const report = await call<Report>('run_responsive_test', ids ? { ids } : {})
    set({ report })
  } catch (e) {
    toast((e as Error).message, 'error')
  } finally {
    set({ testing: false })
  }
}

interface ReportSummary { generatedAt: number; summary: Report['summary']; url: string; source: string; viewports: number }

export function IssuesPanel() {
  const report = useStore((s) => s.report)
  const testing = useStore((s) => s.testing)
  const count = useStore((s) => s.viewports.length)
  const [history, setHistory] = useState<ReportSummary[]>([])
  useEffect(() => { call<{ reports: ReportSummary[] }>('list_reports').then((r) => setHistory(r.reports)).catch(() => {}) }, [report])
  const total = (s: Report['summary']) => ORDER.reduce((n, k) => n + (s[k] ?? 0), 0)
  const open = async (at: number) => {
    try { set({ report: await call<Report>('get_report', { generated_at: at }) }) } catch (e) { toast((e as Error).message, 'error') }
  }

  return (
    <div>
      <div className="sticky top-0 z-10 flex items-center gap-2 border-b border-line bg-panel px-3 py-2">
        <Button variant="primary" className="h-6 whitespace-nowrap" disabled={testing || !count} onClick={() => runTest()} title={`Scan all ${count} viewports`}>
          <Play size={12} />{testing ? 'Testing…' : 'Run test'}
        </Button>
        {report && (
          <Button className="h-6 whitespace-nowrap" onClick={() => { navigator.clipboard.writeText(report.markdown); toast('Report copied as Markdown') }}>
            <Copy size={12} />Copy
          </Button>
        )}
        <span className="flex-1" />
        {history.length > 0 && (
          <select value={report?.generatedAt ?? ''} onChange={(e) => open(Number(e.target.value))} aria-label="Test history"
            className="num h-6 max-w-[150px] rounded bg-transparent text-[11px] text-muted outline-none hover:bg-raised">
            {history.map((h) => (
              <option key={h.generatedAt} value={h.generatedAt}>
                {new Date(h.generatedAt).toLocaleTimeString()} · {h.source === 'mcp' ? 'AI' : h.source === 'ui' ? 'you' : h.source} · {total(h.summary)} issues
              </option>
            ))}
          </select>
        )}
      </div>
      {!report && (
        <p className="p-4 text-muted">
          Scans every viewport for horizontal scrolling, elements past the screen edge, clipped content, overlapping controls,
          small text and tap targets, and broken images. Each finding comes with the element and the measurement behind it.
        </p>
      )}
      {report && (
        <>
          <div className="flex gap-3 px-3 py-2 text-[12px]">
            {ORDER.filter((s) => report.summary[s]).map((s) => (
              <span key={s} className={TONE[s]}><span className="num">{report.summary[s]}</span> {s}</span>
            ))}
            {!ORDER.some((s) => report.summary[s]) && <span className="text-ok">No issues found</span>}
          </div>
          {report.viewports.map((v) => {
            const issues = [...(v.issues ?? [])].sort((a, b) => ORDER.indexOf(a.severity) - ORDER.indexOf(b.severity))
            return (
              <div key={v.id} className="border-t border-line">
                <button type="button" onClick={() => exists(v.id) && focusViewport(v.id)}
                  className="flex w-full items-center gap-2 px-3 py-2 text-left hover:bg-raised/50">
                  <span className="min-w-0 flex-1 truncate font-medium">{v.device}</span>
                  <span className="num text-[11px] text-faint">{issues.length || (v.error ? '!' : '✓')}</span>
                </button>
                {v.error && <p className="px-3 pb-2 text-[12px] text-bad">{v.error}</p>}
                {issues.map((i, n) => <IssueRow key={n} issue={i} viewportId={v.id} />)}
              </div>
            )
          })}
        </>
      )}
    </div>
  )
}

function exists(id: number) {
  return get().viewports.some((v) => v.id === id)
}

function IssueRow({ issue, viewportId }: { issue: Issue; viewportId: number }) {
  return (
    <details className="group px-3 pb-1.5">
      <summary className="flex cursor-default list-none items-start gap-2 rounded px-1 py-0.5 hover:bg-raised/50" onClick={() => exists(viewportId) && set({ activeId: viewportId })}>
        <span className={`mt-[3px] w-14 shrink-0 text-[11px] ${TONE[issue.severity]}`}>{issue.severity}</span>
        <span className="min-w-0 flex-1 text-[12.5px]">{issue.message}</span>
      </summary>
      <div className="ml-16 mt-1 space-y-1 pb-1">
        {issue.selector && <p className="num select-text break-all text-[11px] text-blueprint">{issue.selector}</p>}
        <pre className="num select-text overflow-x-auto whitespace-pre-wrap break-all rounded bg-ink p-1.5 text-[10.5px] text-muted">{JSON.stringify(issue.evidence, null, 1)}</pre>
      </div>
    </details>
  )
}
