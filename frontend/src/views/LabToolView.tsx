import { useEffect, useRef, useState } from 'react'
import { Gauge, LoaderCircle, Zap } from 'lucide-react'
import '../styles/lab.css'
import { appBridge as wailsApp } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'

type LabToolStatus = {
  id: string
  name: string
  ready: boolean
  running: boolean
  url: string
  path: string
  message: string
  busy: boolean
  detail: string
}

type LabBridge = {
  GetLabLatencyStatus: () => Promise<LabToolStatus>
  StartLabLatency: () => Promise<LabToolStatus>
  StopLabLatency: () => Promise<LabToolStatus>
  GetLabSparkDashStatus: () => Promise<LabToolStatus>
  EnsureLabSparkDash: () => Promise<LabToolStatus>
  StartLabSparkDash: () => Promise<LabToolStatus>
  StopLabSparkDash: () => Promise<LabToolStatus>
}

const appBridge = () => wailsApp<LabBridge>()

function runtimeBridge() {
  return wailsRuntime()
}

type LabKind = 'latency' | 'sparkdash'

const titles: Record<LabKind, string> = {
  latency: 'Carga concurrente',
  sparkdash: 'Hardware Spark',
}

function LabToolPanel({ kind }: { kind: LabKind }) {
  const [status, setStatus] = useState<LabToolStatus | null>(null)
  const [error, setError] = useState('')
  const [progress, setProgress] = useState('')
  const [booting, setBooting] = useState(true)
  const [theme, setTheme] = useState(() => document.documentElement.getAttribute('data-theme') || 'noche')
  const bootOnce = useRef(false)
  const Icon = kind === 'latency' ? Gauge : Zap

  const refresh = async () => {
    const app = appBridge()
    if (!app) return null
    const next = kind === 'latency' ? await app.GetLabLatencyStatus() : await app.GetLabSparkDashStatus()
    setStatus(next)
    return next
  }

  useEffect(() => {
    refresh().catch(() => setError('No se pudo leer el estado del lab.'))
    const cancel = runtimeBridge()?.EventsOn?.('lab:runtime', (payload) => {
      if (payload.id && payload.id !== kind) return
      if (payload.message) setProgress(payload.message)
      refresh().catch(() => undefined)
    })
    return () => { cancel?.() }
  }, [kind])

  // Arranque automático: sin barra Iniciar/Detener. Se para al salir de Mesa.
  useEffect(() => {
    if (bootOnce.current) return
    bootOnce.current = true
    let cancelled = false
    const boot = async () => {
      const app = appBridge()
      if (!app) {
        setBooting(false)
        setError('No hay conexión con Estarus. Cierra esta ventana y reabre la aplicación.')
        return
      }
      setBooting(true)
      setError('')
      try {
        let next = kind === 'latency' ? await app.GetLabLatencyStatus() : await app.GetLabSparkDashStatus()
        if (cancelled) return
        if (!next.running) {
          if (kind === 'sparkdash' && !next.ready) {
            setProgress('Primera vez: instalando y compilando el monitor del Spark.')
            next = await app.EnsureLabSparkDash()
            if (cancelled) return
          }
          setProgress(kind === 'latency' ? 'Arrancando panel de carga…' : 'Arrancando Hardware Spark…')
          next = kind === 'latency' ? await app.StartLabLatency() : await app.StartLabSparkDash()
        }
        if (cancelled) return
        setStatus(next)
        setProgress(next.message || '')
        if (!next.running || !next.url) {
          setError(next.message || 'El panel no llegó a arrancar.')
        }
      } catch (err) {
        if (!cancelled) setError(err instanceof Error ? err.message : String(err))
      } finally {
        if (!cancelled) setBooting(false)
      }
    }
    void boot()
    return () => { cancelled = true }
  }, [kind])

  useEffect(() => {
    const syncTheme = () => {
      setTheme(document.documentElement.getAttribute('data-theme') || 'noche')
    }
    syncTheme()
    const obs = new MutationObserver(syncTheme)
    obs.observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme'] })
    return () => obs.disconnect()
  }, [])

  useEffect(() => {
    if (!status?.running || !status.url) return
    const frame = document.querySelector<HTMLIFrameElement>(`.lab-${kind} .lab-frame`)
    frame?.contentWindow?.postMessage({ type: 'estarus-theme', theme }, '*')
  }, [theme, status?.running, status?.url, kind])

  const showFrame = Boolean(status?.running && status?.url)
  const frameSrc = showFrame
    ? `${status!.url}${status!.url.includes('?') ? '&' : '?'}theme=${encodeURIComponent(theme)}`
    : ''

  return (
    <div className={`lab-view lab-view--embedded lab-view--autostart lab-${kind}${showFrame ? ' is-live' : ''}`}>
      {error && (
        <div className="lab-error">
          {error}
          <button
            type="button"
            className="lab-ghost"
            onClick={() => {
              bootOnce.current = false
              setError('')
              setBooting(true)
              // retrigger effect by remounting kind state — call boot inline
              void (async () => {
                bootOnce.current = true
                const app = appBridge()
                if (!app) return
                try {
                  if (kind === 'sparkdash') {
                    const st = await app.GetLabSparkDashStatus()
                    if (!st.ready) await app.EnsureLabSparkDash()
                  }
                  const next = kind === 'latency' ? await app.StartLabLatency() : await app.StartLabSparkDash()
                  setStatus(next)
                  if (!next.running || !next.url) setError(next.message || 'El panel no llegó a arrancar.')
                } catch (err) {
                  setError(err instanceof Error ? err.message : String(err))
                } finally {
                  setBooting(false)
                }
              })()
            }}
          >
            Reintentar
          </button>
        </div>
      )}

      <div className="lab-body">
        {showFrame ? (
          <iframe className="lab-frame" title={titles[kind]} src={frameSrc} />
        ) : (
          <div className="lab-empty">
            {booting || status?.busy ? <LoaderCircle size={36} className="lab-spin" /> : <Icon size={36} />}
            <strong>{booting || status?.busy ? 'Arrancando…' : titles[kind]}</strong>
            <p>{progress || (kind === 'latency'
              ? 'Preparando el bench embebido. En unos segundos podrás ejecutar la carga aquí.'
              : 'La primera vez Estarus instala y compila el monitor del Spark. Después arranca al instante.')}</p>
          </div>
        )}
      </div>
    </div>
  )
}

export function LabCapacityView() {
  return <LabToolPanel kind="latency" />
}

export function LabSparkDashView() {
  return <LabToolPanel kind="sparkdash" />
}
