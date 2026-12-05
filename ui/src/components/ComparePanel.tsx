import { Camera, GitCompare, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { call } from '../lib/rpc'
import { useShallow } from 'zustand/react/shallow'
import { orderedViewports, set, toast, useStore } from '../lib/store'
import { Button, IconButton } from './ui'

interface Result {
  id: number
  device: string
  size: string
  changedPercent?: number
  changed?: boolean
  resized?: boolean
  regions?: { x: number; y: number; width: number; height: number }[]
  diff?: string
  images?: { before: string; after: string }
  error?: string
}

type Mode = 'side' | 'overlay' | 'diff'
const png = (b64?: string) => (b64 ? `data:image/png;base64,${b64}` : '')

export function ComparePanel() {
  const viewports = useStore(useShallow((s) => orderedViewports(s)))
  const [baselines, setBaselines] = useState<{ name: string; images: number }[]>([])
  const [name, setName] = useState('before')
  const [selected, setSelected] = useState<number[]>([])
  const [results, setResults] = useState<Result[] | null>(null)
  const [busy, setBusy] = useState('')
  const [mode, setMode] = useState<Mode>('side')

  const refresh = () => call<{ baselines: { name: string; images: number }[] }>('list_baselines').then((r) => setBaselines(r.baselines)).catch(() => {})
  useEffect(() => { refresh() }, [])
  const ids = selected.length ? selected : undefined

  const save = async () => {
    setBusy('save')
    try {
      const r = await call<{ saved: unknown[] }>('save_baseline', { name, ids })
      toast(`Saved baseline "${name}" for ${r.saved.length} viewport${r.saved.length === 1 ? '' : 's'}`)
      refresh()
    } catch (e) { toast((e as Error).message, 'error') } finally { setBusy('') }
  }
  const compare = async () => {
    setBusy('compare')
    try {
      const r = await call<{ results: Result[] }>('compare_screenshots', { name, ids, include_images: true, max_size: 900 })
      setResults(r.results)
    } catch (e) { toast((e as Error).message, 'error') } finally { setBusy('') }
  }

  return (
    <section className="flex min-w-0 flex-1 flex-col bg-ink">
      <div className="flex h-14 shrink-0 items-center gap-3 border-b border-line px-5">
        <h1 className="text-[15px] font-semibold">Compare</h1>
        <input list="baselines" value={name} onChange={(e) => setName(e.target.value.replace(/[^\w-]/g, ''))} aria-label="Baseline name"
          className="num h-8 w-40 rounded-md border border-line bg-panel px-2.5 outline-none focus:border-blueprint/60" />
        <datalist id="baselines">{baselines.map((b) => <option key={b.name} value={b.name} />)}</datalist>
        <Button variant="outline" disabled={!!busy || !viewports.length} onClick={save}><Camera size={13} />{busy === 'save' ? 'Saving…' : 'Save baseline'}</Button>
        <Button variant="primary" disabled={!!busy || !baselines.some((b) => b.name === name)} onClick={compare}><GitCompare size={13} />{busy === 'compare' ? 'Comparing…' : 'Compare now'}</Button>
        <div className="ml-2 flex rounded-md border border-line p-0.5">
          {(['side', 'overlay', 'diff'] as Mode[]).map((m) => (
            <button key={m} type="button" onClick={() => setMode(m)} className={`rounded px-2 py-0.5 text-[12px] ${mode === m ? 'bg-raised text-fg' : 'text-muted hover:text-fg'}`}>
              {m === 'side' ? 'Side by side' : m === 'overlay' ? 'Overlay' : 'Difference'}
            </button>
          ))}
        </div>
        <span className="flex-1" />
        <IconButton label="Close compare" onClick={() => set({ compareOpen: false })}><X size={16} /></IconButton>
      </div>
      <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-line px-5 py-2 text-[12px]">
        <span className="mr-1 text-muted">Devices</span>
        <Chip on={!selected.length} onClick={() => setSelected([])}>All</Chip>
        {viewports.map((v) => (
          <Chip key={v.id} on={selected.includes(v.id)} onClick={() => setSelected((s) => (s.includes(v.id) ? s.filter((x) => x !== v.id) : [...s, v.id]))}>{v.device.name}</Chip>
        ))}
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        {!results ? (
          <div className="mx-auto mt-12 max-w-md text-muted">
            <p className="text-[14px] text-fg">Check what a change did on every device</p>
            <ol className="mt-3 list-decimal space-y-1 pl-5">
              <li>Save a baseline before you edit the site.</li>
              <li>Change the code (yourself or through your AI agent) and reload.</li>
              <li>Compare now to see what moved, per device.</li>
            </ol>
            <p className="mt-3">Screenshots of different sizes are scaled to match before pixels are compared.</p>
          </div>
        ) : (
          <div className="grid gap-6" style={{ gridTemplateColumns: 'repeat(auto-fill, minmax(420px, 1fr))' }}>
            {results.map((r) => <ResultCard key={r.id} r={r} mode={mode} />)}
          </div>
        )}
      </div>
    </section>
  )
}

function Chip({ on, onClick, children }: { on: boolean; onClick: () => void; children: React.ReactNode }) {
  return <button type="button" onClick={onClick} className={`rounded-full border px-2 py-0.5 ${on ? 'border-blueprint/60 bg-blueprint-dim/50 text-fg' : 'border-line text-muted hover:text-fg'}`}>{children}</button>
}

function ResultCard({ r, mode }: { r: Result; mode: Mode }) {
  const [split, setSplit] = useState(50)
  if (r.error) return <div className="rounded-lg border border-line p-3"><p className="font-medium">{r.device}</p><p className="mt-1 text-muted">{r.error}</p></div>
  return (
    <div>
      <div className="mb-2 flex items-baseline gap-2">
        <span className="font-medium">{r.device}</span>
        <span className="num text-[11.5px] text-faint">{r.size}</span>
        <span className="flex-1" />
        <span className={`num text-[12px] ${r.changed ? 'text-warn' : 'text-ok'}`}>{r.changed ? `${r.changedPercent}% changed` : 'No change'}</span>
      </div>
      {mode === 'side' && (
        <div className="grid grid-cols-2 gap-2">
          <figure><img src={png(r.images?.before)} alt={`${r.device} before`} className="w-full border border-line" /><figcaption className="mt-1 text-[11px] text-faint">Before</figcaption></figure>
          <figure><img src={png(r.images?.after)} alt={`${r.device} after`} className="w-full border border-line" /><figcaption className="mt-1 text-[11px] text-faint">After</figcaption></figure>
        </div>
      )}
      {mode === 'overlay' && (
        <div>
          <div className="relative border border-line">
            <img src={png(r.images?.after)} alt={`${r.device} after`} className="block w-full" />
            <img src={png(r.images?.before)} alt="" className="absolute inset-0 block h-full w-full" style={{ clipPath: `inset(0 ${100 - split}% 0 0)` }} />
            <div className="absolute inset-y-0 w-px bg-blueprint" style={{ left: `${split}%` }} />
          </div>
          <input type="range" min={0} max={100} value={split} onChange={(e) => setSplit(Number(e.target.value))} aria-label="Before/after split" className="mt-2 w-full accent-[var(--color-blueprint)]" />
          <p className="flex justify-between text-[11px] text-faint"><span>Before</span><span>After</span></p>
        </div>
      )}
      {mode === 'diff' && (
        <figure>
          <img src={png(r.diff)} alt={`${r.device} differences in red`} className="w-full border border-line" />
          <figcaption className="mt-1 text-[11px] text-faint">Changed pixels in red{r.resized && ' (sizes differed and were normalised)'}{r.regions?.length ? `, ${r.regions.length} region${r.regions.length === 1 ? '' : 's'}` : ''}</figcaption>
        </figure>
      )}
    </div>
  )
}
