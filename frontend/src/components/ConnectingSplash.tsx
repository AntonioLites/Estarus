import { useEffect, useRef, useState } from 'react'
import { appBridge } from '../core/bridge'
import { DEFAULT_THEME } from '../core/appearance'
import type { HubAIState } from '../views/ModelHubPanel'

const SCRAMBLE = '/\\|-_=+<>~:*'
const TICK_MS = 45
const HOLD_TICKS = 16
const TEXT_OUT_MS = 320
const POST_TEXT_HOLD_MS = 220
const OVERLAY_OUT_MS = 420
const MIN_VISIBLE_MS = 1100
const HARD_TIMEOUT_MS = 4000
/** No bloquear el splash por probes de red (Centralita / nvidia-smi). */
const BOOT_RACE_MS = 1400

function prefersReducedMotion() {
  return typeof window !== 'undefined' && Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)').matches)
}

function scrambleTail(tail: string, resolved: number) {
  return [...tail]
    .map((ch, i) => {
      if (ch === ' ' || i < resolved) return ch
      return SCRAMBLE[(Math.random() * SCRAMBLE.length) | 0]
    })
    .join('')
}

function DecodeText({
  text,
  prefix = 0,
  active = true,
  loop = true,
  cursor = true,
}: {
  text: string
  prefix?: number
  active?: boolean
  loop?: boolean
  cursor?: boolean
}) {
  const [resolved, setResolved] = useState(prefix)
  const tickRef = useRef(0)

  useEffect(() => {
    if (!active) return
    const id = window.setInterval(() => {
      tickRef.current += 1
      setResolved((prev) => {
        if (prev >= text.length) {
          if (!loop) return prev
          tickRef.current = 0
          return prefix
        }
        if (tickRef.current % (HOLD_TICKS + 1) !== 0) return prev
        return prev + 1
      })
    }, TICK_MS)
    return () => window.clearInterval(id)
  }, [active, loop, prefix, text.length])

  const head = text.slice(0, resolved)
  const tail = scrambleTail(text.slice(resolved), 0)
  return (
    <span className="decode-text" aria-hidden="true">
      {head}
      <span className="decode-tail">{tail}</span>
      {cursor && active && <span className="decode-cursor">_</span>}
    </span>
  )
}

export type BootPayload = {
  localAI?: HubAIState | null
}

type Phase = 'live' | 'text-out' | 'overlay-out' | 'gone'

type BootBridge = {
  GetAccountState?: () => Promise<unknown>
  GetUpdateStatus?: () => Promise<unknown>
  GetLocalAIState?: () => Promise<HubAIState>
  SyncSparkAccount?: () => Promise<unknown>
}

function bootBridge(): BootBridge | undefined {
  return appBridge<BootBridge>()
}

async function waitForBridge(timeoutMs: number) {
  const started = Date.now()
  while (Date.now() - started < timeoutMs) {
    const api = bootBridge()
    if (api) return api
    await new Promise((resolve) => window.setTimeout(resolve, 40))
  }
  return bootBridge()
}

async function bootLocalAIState(api: BootBridge): Promise<HubAIState | null> {
  try {
    // Solo snapshot rápido; SyncSpark / probes pesados van después del splash.
    return (await api.GetLocalAIState?.()) ?? null
  } catch {
    return null
  }
}

/** Splash de arranque Estarus: CONECTANDO + estética del tema activo. */
export default function ConnectingSplash({ onDone }: { onDone?: (boot?: BootPayload) => void }) {
  const [phase, setPhase] = useState<Phase>('live')
  const startedAt = useRef(Date.now())
  const exiting = useRef(false)
  const bootRef = useRef<BootPayload>({})
  const timers = useRef<number[]>([])
  const onDoneRef = useRef(onDone)
  onDoneRef.current = onDone

  const clearTimers = () => {
    for (const id of timers.current) window.clearTimeout(id)
    timers.current = []
  }

  const beginExit = () => {
    if (exiting.current) return
    exiting.current = true
    if (prefersReducedMotion()) {
      setPhase('gone')
      onDoneRef.current?.(bootRef.current)
      return
    }
    setPhase('text-out')
    timers.current.push(window.setTimeout(() => setPhase('overlay-out'), TEXT_OUT_MS + POST_TEXT_HOLD_MS))
    timers.current.push(window.setTimeout(() => {
      setPhase('gone')
      onDoneRef.current?.(bootRef.current)
    }, TEXT_OUT_MS + POST_TEXT_HOLD_MS + OVERLAY_OUT_MS))
  }

  useEffect(() => {
    const saved = localStorage.getItem('estarus_theme')
    // P4.4: el default lo decide DEFAULT_THEME (core/appearance), el mismo
    // que usa App — el splash ya no fuerza un tema distinto al arrancar.
    document.documentElement.dataset.theme = saved || DEFAULT_THEME
  }, [])

  useEffect(() => {
    let alive = true
    const schedule = (fn: () => void, ms: number) => {
      const id = window.setTimeout(() => {
        if (alive) fn()
      }, ms)
      timers.current.push(id)
    }

    schedule(beginExit, HARD_TIMEOUT_MS)

    ;(async () => {
      const api = await waitForBridge(2500)
      if (!alive || !api) return
      try {
        const [, , localAI] = await Promise.race([
          Promise.all([
            api.GetAccountState?.() ?? Promise.resolve(),
            api.GetUpdateStatus?.() ?? Promise.resolve(),
            bootLocalAIState(api),
          ]),
          new Promise<[unknown, unknown, HubAIState | null]>((resolve) => {
            window.setTimeout(() => resolve([undefined, undefined, null]), BOOT_RACE_MS)
          }),
        ])
        if (localAI) bootRef.current = { localAI }
      } catch {
        // ignore
      }
      if (!alive) return
      const waitMore = Math.max(0, MIN_VISIBLE_MS - (Date.now() - startedAt.current))
      schedule(beginExit, waitMore)
    })()

    return () => {
      alive = false
      clearTimers()
      exiting.current = false
    }
  }, [])

  if (phase === 'gone') return null

  return (
    <div
      className={`estarus-connecting-splash phase-${phase}`}
      role="status"
      aria-live="polite"
      aria-label="Conectando Estarus"
    >
      <div className="estarus-connecting-inner">
        <strong className="estarus-connecting-brand">Estarus</strong>
        <DecodeText text="CONECTANDO" prefix={4} cursor loop active={phase === 'live'} />
      </div>
    </div>
  )
}
