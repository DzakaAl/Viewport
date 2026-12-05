import { Check, Copy, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { call } from '../lib/rpc'
import { set, toast, useStore } from '../lib/store'

/** First-run checklist. Each step ticks itself off from real app state. */
export function Onboarding() {
  // Shown only during the very first session after install; later launches start clean.
  const [hidden, setHidden] = useState(() => {
    const seen = localStorage.getItem('viewport.onboarding')
    if (seen === 'done') return true
    if (seen === 'shown' && sessionStorage.getItem('viewport.onboardingSession') !== '1') return true
    localStorage.setItem('viewport.onboarding', 'shown')
    sessionStorage.setItem('viewport.onboardingSession', '1')
    return false
  })
  const url = useStore((s) => s.url)
  const count = useStore((s) => s.viewports.length)
  const picked = useStore((s) => s.recent.length > 3)
  const usedAi = useStore((s) => s.lastMcpAt > 0) || localStorage.getItem('viewport.usedAi') === '1'
  const [cmd, setCmd] = useState('')
  useEffect(() => { call<{ mcpCommand: string }>('get_settings').then((s) => setCmd(s.mcpCommand)).catch(() => {}) }, [])
  useEffect(() => { if (usedAi) localStorage.setItem('viewport.usedAi', '1') }, [usedAi])
  const steps = [
    { done: !!url, title: 'Enter your site', text: 'Type a URL like localhost:8000 in the bar above, then Open all.' },
    { done: count > 0 && picked, title: 'Pick your devices', text: 'Add phones, tablets and screens from the device library on the left.', action: () => set({ libraryOpen: true, libraryCategory: 'all' }), actionLabel: 'Open library' },
    { done: usedAi, title: 'Connect your AI agent', text: 'Run this once so Claude can see and test every device:', cmd },
  ]
  if (hidden || steps.every((s) => s.done)) return null
  const close = () => { localStorage.setItem('viewport.onboarding', 'done'); setHidden(true) }
  return (
    <div className="flex shrink-0 items-start gap-4 border-b border-line bg-panel px-5 py-3">
      {steps.map((s, i) => (
        <div key={i} className="flex min-w-0 flex-1 gap-2.5">
          <span className={`mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-[11px] ${s.done ? 'bg-ok/15 text-ok' : 'bg-raised text-muted'}`}>
            {s.done ? <Check size={12} /> : i + 1}
          </span>
          <div className="min-w-0">
            <p className={`text-[12.5px] font-medium ${s.done ? 'text-muted line-through decoration-faint' : ''}`}>{s.title}</p>
            <p className="text-[12px] text-muted">{s.text}</p>
            {s.cmd && !s.done && (
              <button type="button" onClick={() => { navigator.clipboard.writeText(s.cmd!); toast('Command copied. Paste it in your terminal') }}
                className="num mt-1 flex max-w-full items-center gap-1.5 rounded-md bg-ink px-2 py-1 text-left text-[11px] text-fg hover:bg-raised" title="Copy">
                <Copy size={11} className="shrink-0 text-faint" /><span className="truncate">{s.cmd}</span>
              </button>
            )}
            {s.action && !s.done && <button type="button" onClick={s.action} className="mt-1 text-[12px] text-blueprint hover:underline">{s.actionLabel}</button>}
          </div>
        </div>
      ))}
      <button type="button" onClick={close} aria-label="Hide getting started" title="Hide" className="text-faint hover:text-fg"><X size={14} /></button>
    </div>
  )
}
