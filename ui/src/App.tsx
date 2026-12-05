import { ComparePanel } from './components/ComparePanel'
import { DeviceLibrary } from './components/DeviceLibrary'
import { Inspector } from './components/Inspector'
import { Sidebar } from './components/Sidebar'
import { Toolbar } from './components/Toolbar'
import { Workspace } from './components/Workspace'
import { useStore } from './lib/store'
import { useOverlayBlocker } from './lib/useOverlayBlocker'

export default function App() {
  const libraryOpen = useStore((s) => s.libraryOpen)
  const compareOpen = useStore((s) => s.compareOpen)
  const inspectorOpen = useStore((s) => s.inspectorOpen)
  const connected = useStore((s) => s.connected)
  const toast = useStore((s) => s.toast)
  useOverlayBlocker(libraryOpen || compareOpen)
  return (
    <div className="flex h-full flex-col">
      <Toolbar />
      <div className="flex min-h-0 flex-1">
        <Sidebar />
        {libraryOpen ? <DeviceLibrary /> : compareOpen ? <ComparePanel /> : <Workspace />}
        {inspectorOpen && !libraryOpen && !compareOpen && <Inspector />}
      </div>
      {!connected && (
        <div className="pointer-events-none fixed bottom-12 left-1/2 -translate-x-1/2 rounded-md border border-line-strong bg-raised px-3 py-1.5 text-[12.5px] text-muted">
          Connecting to the Viewport core…
        </div>
      )}
      {toast && (
        <div role="status" className={`fixed bottom-12 left-1/2 z-50 max-w-[560px] -translate-x-1/2 truncate rounded-md border bg-raised px-3 py-1.5 text-[12.5px] shadow-xl ${toast.tone === 'error' ? 'border-bad/50 text-bad' : 'border-line-strong text-fg'}`}>
          {toast.text}
        </div>
      )}
    </div>
  )
}
