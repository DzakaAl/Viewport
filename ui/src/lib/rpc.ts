// WebSocket client for the Rust core. The shell URL carries `#port=..&token=..`.

type Listener = (msg: any) => void

const params = new URLSearchParams(location.hash.slice(1))
const token = params.get('token') ?? sessionStorage.getItem('viewport.token') ?? ''
const port = params.get('port') ?? sessionStorage.getItem('viewport.port') ?? location.port
if (token) {
  sessionStorage.setItem('viewport.token', token)
  sessionStorage.setItem('viewport.port', port)
  history.replaceState(null, '', location.pathname)
}

let ws: WebSocket | null = null
let rid = 0
const pending = new Map<number, { resolve: (v: any) => void; reject: (e: RpcError) => void }>()
const listeners = new Set<Listener>()
const statusListeners = new Set<(up: boolean) => void>()
const queue: string[] = []

export class RpcError extends Error {
  code: string
  constructor(code: string, message: string) {
    super(message)
    this.code = code
  }
}

function connect() {
  ws = new WebSocket(`ws://127.0.0.1:${port}/ws?token=${encodeURIComponent(token)}`)
  ws.onopen = () => {
    statusListeners.forEach((l) => l(true))
    while (queue.length) ws!.send(queue.shift()!)
  }
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data)
    if (msg.type === 'reply') {
      const p = pending.get(msg.rid)
      if (!p) return
      pending.delete(msg.rid)
      if (msg.error) p.reject(new RpcError(msg.error.code, msg.error.message))
      else p.resolve(msg.result)
      return
    }
    listeners.forEach((l) => l(msg))
  }
  ws.onclose = () => {
    statusListeners.forEach((l) => l(false))
    pending.forEach((p) => p.reject(new RpcError('DISCONNECTED', 'Connection to Viewport core lost')))
    pending.clear()
    setTimeout(connect, 800)
  }
}
connect()

export function call<T = any>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  const id = ++rid
  const msg = JSON.stringify({ rid: id, method, params })
  return new Promise<T>((resolve, reject) => {
    pending.set(id, { resolve, reject })
    if (ws?.readyState === WebSocket.OPEN) ws.send(msg)
    else queue.push(msg)
  })
}

/** Fire-and-forget (layout updates); errors are logged. */
export function send(method: string, params: Record<string, unknown> = {}) {
  call(method, params).catch((e) => console.warn(method, e))
}

export function onEvent(l: Listener) {
  listeners.add(l)
  return () => listeners.delete(l)
}

export function onConnection(l: (up: boolean) => void) {
  statusListeners.add(l)
  return () => statusListeners.delete(l)
}
