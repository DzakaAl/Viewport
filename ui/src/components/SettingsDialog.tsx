import { Copy, FolderOpen, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { call } from '../lib/rpc'
import { toast } from '../lib/store'
import { useOverlayBlocker } from '../lib/useOverlayBlocker'
import { Button, IconButton } from './ui'

interface Settings {
  maxViewports: number
  hardMaxViewports: number
  version: string
  chromium: string
  exe: string
  mcpCommand: string
  screenshotsDir: string
  dataDir: string
}

export function SettingsDialog({ onClose }: { onClose: () => void }) {
  useOverlayBlocker(true)
  const [s, setS] = useState<Settings | null>(null)
  useEffect(() => { call<Settings>('get_settings').then(setS).catch((e: Error) => toast(e.message, 'error')) }, [])
  const save = async (patch: Partial<Settings>) => {
    try { setS(await call<Settings>('set_settings', patch)) } catch (e) { toast((e as Error).message, 'error') }
  }
  const copy = (text: string, what: string) => { navigator.clipboard.writeText(text); toast(`${what} copied`) }
  const desktop = s && JSON.stringify({ mcpServers: { viewport: { command: s.exe, args: ['mcp'] } } }, null, 2)

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/50" onMouseDown={onClose} onKeyDown={(e) => e.key === 'Escape' && onClose()}>
      <div className="max-h-[85vh] w-[560px] overflow-y-auto rounded-xl border border-line-strong bg-raised p-5 shadow-2xl" onMouseDown={(e) => e.stopPropagation()}>
        <div className="mb-4 flex items-center">
          <h2 className="flex-1 text-[15px] font-semibold">Workspace settings</h2>
          <IconButton label="Close" onClick={onClose}><X size={15} /></IconButton>
        </div>
        {!s ? <p className="text-muted">Loading…</p> : (
          <div className="space-y-5">
            <section>
              <h3 className="mb-1 font-medium">Viewport limit</h3>
              <p className="mb-2 text-[12px] text-muted">Each viewport is a full Chromium page and usually needs 60–150 MB. Hidden viewports stop rendering, but they keep their memory.</p>
              <div className="flex items-center gap-3">
                <input type="range" min={1} max={s.hardMaxViewports} value={s.maxViewports} onChange={(e) => save({ maxViewports: Number(e.target.value) })}
                  className="flex-1 accent-[var(--color-blueprint)]" aria-label="Maximum viewports" />
                <span className="num w-8 text-right">{s.maxViewports}</span>
              </div>
            </section>

            <section>
              <h3 className="mb-1 font-medium">Connect an AI agent</h3>
              <p className="mb-2 text-[12px] text-muted">Keep this app open while the agent works. It talks to Viewport through a local, token-protected connection.</p>
              <p className="mb-1 text-[12px] text-muted">Claude Code</p>
              <div className="flex items-start gap-2">
                <code className="num min-w-0 flex-1 select-text break-all rounded-md bg-ink p-2 text-[11.5px]">{s.mcpCommand}</code>
                <IconButton label="Copy command" onClick={() => copy(s.mcpCommand, 'Command')}><Copy size={13} /></IconButton>
              </div>
              <p className="mb-1 mt-3 text-[12px] text-muted">Claude Desktop (claude_desktop_config.json)</p>
              <div className="flex items-start gap-2">
                <pre className="num min-w-0 flex-1 select-text overflow-x-auto rounded-md bg-ink p-2 text-[11.5px]">{desktop}</pre>
                <IconButton label="Copy config" onClick={() => copy(desktop!, 'Config')}><Copy size={13} /></IconButton>
              </div>
            </section>

            <section>
              <h3 className="mb-2 font-medium">Files</h3>
              <div className="flex gap-2">
                <Button variant="outline" onClick={() => call('open_folder', { which: 'screenshots' }).catch((e: Error) => toast(e.message, 'error'))}><FolderOpen size={13} />Screenshots</Button>
                <Button variant="outline" onClick={() => call('open_folder', { which: 'baselines' }).catch((e: Error) => toast(e.message, 'error'))}><FolderOpen size={13} />Baselines</Button>
              </div>
              <p className="num mt-2 select-text break-all text-[11px] text-faint">{s.dataDir}</p>
            </section>

            <p className="num border-t border-line pt-3 text-[11.5px] text-faint">Viewport {s.version} · Chromium {s.chromium}</p>
          </div>
        )}
      </div>
    </div>
  )
}
