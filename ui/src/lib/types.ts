export type Category =
  | 'iphone' | 'android-phone' | 'ipad' | 'android-tablet'
  | 'laptop-small' | 'laptop-standard' | 'laptop-large' | 'laptop-hidpi'
  | 'chromebook' | 'desktop' | 'desktop-qhd' | 'desktop-ultrawide' | 'desktop-4k5k' | 'custom'

export type Orientation = 'portrait' | 'landscape'

export interface DevicePreset {
  id: string
  kind: 'device' | 'generic'
  name: string
  manufacturer?: string
  category: Category
  releaseYear?: number
  viewport: { width: number; height: number }
  dpr: number
  screen?: { width: number; height: number }
  defaultOrientation: Orientation
  touch: boolean
  mobile: boolean
  userAgent?: string
  description?: string
  source?: { label: string; url?: string }
  verification: 'verified' | 'estimated' | 'generic'
  tags?: string[]
}

export interface ViewportInfo {
  id: number
  device: DevicePreset
  orientation: Orientation
  width: number
  height: number
  dpr: number
  url: string
  title: string
  loading: boolean
  canGoBack: boolean
  canGoForward: boolean
  status: 'creating' | 'ready' | 'crashed'
  scale: number
  visible: boolean
  consoleErrors: number
  consoleWarnings: number
  failedRequests: number
}

export interface Activity {
  source: string
  tool: string
  viewport: number | null
  status: 'running' | 'done' | 'error'
  message: string
  at: number
  durationMs?: number
  error?: string
}

export interface ConsoleEntry {
  level: 'error' | 'warning' | 'info' | 'debug'
  source: string
  text: string
  at: number
  url?: string
  line?: number
}

export interface NetworkEntry {
  requestId: string
  url: string
  method: string
  type?: string
  status: number | null
  failed: boolean
  error?: string
  durationMs?: number
  encodedBytes?: number
}

export type Severity = 'critical' | 'high' | 'medium' | 'low' | 'suggestion'

export interface Issue {
  severity: Severity
  type: string
  message: string
  selector: string | null
  evidence: Record<string, unknown>
}

export interface ViewportReport {
  id: number
  device: string
  viewport?: { width: number; height: number }
  issues?: Issue[]
  consoleErrors?: number
  failedRequests?: number
  error?: string
}

export interface Report {
  generatedAt: number
  summary: Partial<Record<Severity, number>>
  viewports: ViewportReport[]
  markdown: string
}
