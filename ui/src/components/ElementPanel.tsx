import { Crosshair, Search } from 'lucide-react'
import { useEffect, useState } from 'react'
import { call, onEvent } from '../lib/rpc'
import { get, set, toast, useStore } from '../lib/store'
import { Button } from './ui'

interface Picked {
  selector: string
  tag: string
  id: string | null
  classes: string[]
  attributes: Record<string, string>
  text: string
  box: { x: number; y: number; width: number; height: number }
  margin: number[]
  padding: number[]
  border: number[]
  accessibleName: string
  role: string | null
  computed: Record<string, string>
  overflows: boolean
  viewportWidth: number
}

interface Across {
  id: number
  device: string
  width: number
  result: { found: boolean; visible?: boolean; display?: string; box?: { width: number; height: number }; fontSize?: string; columns?: string; flexDirection?: string; overflows?: boolean; error?: string }
}

let current: { viewport: number; el: Picked } | null = null
const listeners = new Set<() => void>()

// The picker can finish in any viewport; keep the result outside React so it survives tab switches.
onEvent(async (msg) => {
  if (msg.type !== 'node_picked') return
  set({ picking: null, inspectorOpen: true, panel: 'element', activeId: msg.id })
  try {
    const el = await call<Picked>('inspect_node', { id: msg.id, backend_node_id: msg.backendNodeId })
    current = { viewport: msg.id, el }
    listeners.forEach((l) => l())
  } catch (e) {
    toast((e as Error).message, 'error')
  }
})

export async function togglePicker() {
  const { picking, activeId } = get()
  if (picking != null) {
    await call('inspect_pick', { id: picking, enabled: false }).catch(() => {})
    set({ picking: null })
    return
  }
  if (activeId == null) return toast('Select a viewport first', 'error')
  await call('inspect_pick', { id: activeId, enabled: true }).catch((e: Error) => toast(e.message, 'error'))
  set({ picking: activeId })
}

const KEY_STYLES = ['display', 'position', 'width', 'height', 'max-width', 'box-sizing', 'font-size', 'line-height', 'font-weight', 'color', 'background-color', 'overflow-x', 'white-space', 'flex-direction', 'flex-wrap', 'gap', 'grid-template-columns', 'z-index']

export function ElementPanel() {
  const [, force] = useState(0)
  const picking = useStore((s) => s.picking)
  const viewports = useStore((s) => s.viewports)
  const [filter, setFilter] = useState('')
  const [all, setAll] = useState(false)
  const [across, setAcross] = useState<Across[] | null>(null)
  useEffect(() => { const l = () => { force((n) => n + 1); setAcross(null) }; listeners.add(l); return () => { listeners.delete(l) } }, [])

  const el = current?.el
  const device = viewports.find((v) => v.id === current?.viewport)?.device.name
  const compareAcross = async () => {
    if (!el) return
    const r = await call<{ viewports: Across[] }>('compare_viewports', { locator: el.selector }).catch((e: Error) => { toast(e.message, 'error'); return null })
    if (r) setAcross(r.viewports)
  }
  const styles = el ? Object.entries(el.computed).filter(([k]) => (all || KEY_STYLES.includes(k)) && k.includes(filter.toLowerCase())) : []

  return (
    <div>
      <div className="sticky top-0 z-10 flex items-center gap-2 border-b border-line bg-panel px-3 py-2">
        <Button variant={picking != null ? 'primary' : 'outline'} className="h-6" onClick={togglePicker}>
          <Crosshair size={12} />{picking != null ? 'Click an element…' : 'Pick element'}
        </Button>
        {picking != null && <span className="text-[11.5px] text-muted">in {viewports.find((v) => v.id === picking)?.device.name}</span>}
      </div>
      {!el ? (
        <p className="p-4 text-muted">Pick an element in the selected viewport to see its box model, computed styles and how it looks on every other device.</p>
      ) : (
        <div className="p-3">
          <p className="num select-text break-all text-[12px] text-blueprint">{el.selector}</p>
          <p className="mt-0.5 text-[11.5px] text-faint">{device}{el.role && `, role ${el.role}`}{el.accessibleName && `, “${el.accessibleName.slice(0, 40)}”`}</p>
          {el.overflows && <p className="mt-1 text-[12px] text-warn">Content is wider than this element.</p>}
          <BoxModel el={el} />
          <div className="mt-3 flex items-center gap-2">
            <div className="flex h-7 flex-1 items-center gap-1.5 rounded-md border border-line bg-ink px-2">
              <Search size={12} className="text-faint" />
              <input value={filter} onChange={(e) => setFilter(e.target.value)} placeholder="Filter styles" className="min-w-0 flex-1 bg-transparent text-[12px] outline-none" />
            </div>
            <label className="flex items-center gap-1 text-[11.5px] text-muted"><input type="checkbox" checked={all} onChange={(e) => setAll(e.target.checked)} />All</label>
          </div>
          <div className="mt-2">
            {styles.map(([k, v]) => (
              <div key={k} className="flex gap-3 py-0.5 text-[11.5px]">
                <span className="w-36 shrink-0 text-muted">{k}</span>
                <span className="num min-w-0 select-text break-all">{v}</span>
              </div>
            ))}
          </div>
          <div className="mt-4 border-t border-line pt-3">
            <Button variant="outline" className="h-6" onClick={compareAcross}>Compare on all devices</Button>
            {across && (
              <table className="mt-2 w-full text-[11.5px]">
                <thead><tr className="text-left text-faint"><th className="font-normal">Device</th><th className="font-normal">Size</th><th className="font-normal">Font</th><th className="font-normal">Layout</th></tr></thead>
                <tbody>
                  {across.map((a) => (
                    <tr key={a.id} className="border-t border-line/60">
                      <td className="py-1 pr-2">{a.device}</td>
                      {!a.result.found ? <td colSpan={3} className="text-faint">not found</td> : a.result.visible === false ? <td colSpan={3} className="text-faint">hidden ({a.result.display})</td> : (
                        <>
                          <td className={`num ${a.result.overflows ? 'text-warn' : ''}`}>{a.result.box?.width}×{a.result.box?.height}</td>
                          <td className="num">{a.result.fontSize}</td>
                          <td className="num truncate">{a.result.columns ? `grid ${a.result.columns.split(' ').length} col` : a.result.flexDirection ? `flex ${a.result.flexDirection}` : a.result.display}</td>
                        </>
                      )}
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>
        </div>
      )}
    </div>
  )
}

function BoxModel({ el }: { el: Picked }) {
  const ring = (label: string, v: number[], color: string, child: React.ReactNode) => (
    <div className={`relative rounded-sm border border-dashed px-6 py-4 ${color}`}>
      <span className="absolute left-1 top-0.5 text-[9.5px] text-faint">{label}</span>
      <span className="num absolute left-1/2 top-0.5 -translate-x-1/2 text-[10px]">{v[0] || '–'}</span>
      <span className="num absolute right-1.5 top-1/2 -translate-y-1/2 text-[10px]">{v[1] || '–'}</span>
      <span className="num absolute bottom-0.5 left-1/2 -translate-x-1/2 text-[10px]">{v[2] || '–'}</span>
      <span className="num absolute left-1.5 top-1/2 -translate-y-1/2 text-[10px]">{v[3] || '–'}</span>
      {child}
    </div>
  )
  return (
    <div className="mt-3 text-center">
      {ring('margin', el.margin, 'border-bad/40 bg-bad/5', ring('border', el.border, 'border-warn/50 bg-warn/5', ring('padding', el.padding, 'border-ok/50 bg-ok/5',
        <div className="num rounded-sm border border-blueprint/60 bg-blueprint-dim/40 px-2 py-1.5 text-[11px]">{el.box.width} × {el.box.height}</div>)))}
    </div>
  )
}
