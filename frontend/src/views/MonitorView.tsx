import { appBridge } from '../core/bridge'
import { useEffect, useState } from 'react'
import { Gauge, Zap } from 'lucide-react'
import { LabCapacityView, LabSparkDashView } from './LabToolView'
import '../styles/lab.css'
import '../styles/monitor.css'

type MonitorTab = 'latency' | 'sparkdash'

type SystemResources = {
  ram_total_mib?: number
  ram_used_mib?: number
  gpu_name?: string
  vram_total_mib?: number
  vram_used_mib?: number
  gpu_utilization?: number
  temperature_c?: number
  estarus_running?: boolean
  lmstudio_running?: boolean
  chat_healthy?: boolean
  server_url?: string
  active_model?: string
  active_provider?: string
  hub_context?: number
  applied_context?: number
  engine_note?: string
  runtime_kind?: string
  fit_hint?: string
  message?: string
}

type LocalAIState = {
  active_model?: string
  active_provider?: string
  estarus_running?: boolean
  lmstudio_running?: boolean
  chat_healthy?: boolean
  server_url?: string
  centralita_configured?: boolean
  centralita_display_name?: string
  assigned_chip?: string
  runtime_kind?: string
  telemetry?: {
    available?: boolean
    gpu_name?: string
    gpu_utilization?: number
    vram_used_mib?: number
    vram_total_mib?: number
    temperature_c?: number
    power_watts?: number
    tokens_per_second?: number
    tokens_estimated?: boolean
    message?: string
  }
  message?: string
}

type Bridge = {
  GetSystemResources?: () => Promise<SystemResources>
  GetLocalAIState?: () => Promise<LocalAIState>
  StopLabLatency?: () => Promise<unknown>
  StopLabSparkDash?: () => Promise<unknown>
}

const bridge = () => appBridge<Bridge>()

function shortModel(value?: string) {
  if (!value) return 'Sin modelo'
  return value.split(/[/\\]/).pop() || value
}

function formatMiB(value?: number) {
  if (value == null || value < 0) return '—'
  if (value >= 1024) return `${(value / 1024).toFixed(1)} GiB`
  return `${Math.round(value)} MiB`
}

export default function MonitorView() {
  const [tab, setTab] = useState<MonitorTab>('latency')
  const [resources, setResources] = useState<SystemResources | null>(null)
  const [localAI, setLocalAI] = useState<LocalAIState | null>(null)

  const refresh = async () => {
    try {
      const [res, ai] = await Promise.all([
        bridge()?.GetSystemResources?.() ?? null,
        bridge()?.GetLocalAIState?.() ?? null,
      ])
      if (res) setResources(res)
      if (ai) setLocalAI(ai)
    } catch {
      /* silent poll */
    }
  }

  useEffect(() => {
    void refresh()
    const timer = window.setInterval(() => { void refresh() }, 4000)
    return () => window.clearInterval(timer)
  }, [])

  // Al salir de Mesa de pruebas: cancelar benches. Cambiar Carga↔Hardware no mata nada.
  useEffect(() => {
    return () => {
      const app = bridge()
      void app?.StopLabLatency?.().catch(() => undefined)
      void app?.StopLabSparkDash?.().catch(() => undefined)
    }
  }, [])

  const tel = localAI?.telemetry
  const provider = resources?.active_provider || localAI?.active_provider || 'estarus'
  const model = resources?.active_model || localAI?.active_model || ''
  const serverURL = resources?.server_url || localAI?.server_url || ''
  const motorOk = provider === 'centralita'
    ? Boolean(resources?.chat_healthy ?? localAI?.chat_healthy ?? localAI?.centralita_configured)
    : provider === 'lmstudio'
      ? Boolean(resources?.lmstudio_running ?? localAI?.lmstudio_running)
      : Boolean(resources?.estarus_running ?? localAI?.estarus_running)
  const providerLabel = provider === 'centralita'
    ? (localAI?.assigned_chip || localAI?.centralita_display_name || 'Centralita / Spark')
    : provider === 'lmstudio'
      ? 'LM Studio'
      : 'Estarus'
  const runtime = (resources?.runtime_kind || localAI?.runtime_kind || '').toUpperCase() || '—'
  const vramUsed = resources?.vram_used_mib ?? tel?.vram_used_mib ?? 0
  const vramTotal = resources?.vram_total_mib ?? tel?.vram_total_mib ?? 0
  const gpuUtil = resources?.gpu_utilization ?? tel?.gpu_utilization ?? 0
  const temp = resources?.temperature_c ?? tel?.temperature_c ?? 0
  const tokS = tel?.tokens_per_second || 0
  const ctx = resources?.applied_context || resources?.hub_context || 0

  return (
    <div className="monitor-view">
      <header className="monitor-top">
        <div className="monitor-brand">
          <h1>Mesa de Pruebas</h1>
          <p>Estado del motor y benches del lab</p>
        </div>
        <div className="monitor-tabs" role="tablist" aria-label="Mesa de Pruebas">
          <button type="button" role="tab" aria-selected={tab === 'latency'} className={tab === 'latency' ? 'active' : ''} onClick={() => setTab('latency')}>
            <Gauge size={16} />
            Carga
          </button>
          <button type="button" role="tab" aria-selected={tab === 'sparkdash'} className={tab === 'sparkdash' ? 'active' : ''} onClick={() => setTab('sparkdash')}>
            <Zap size={16} />
            Hardware Spark
          </button>
        </div>
      </header>

      <section className="monitor-strip" aria-label="Estado del motor">
        <div className="monitor-strip-id">
          <span className={`monitor-dot ${motorOk ? 'on' : ''}`} />
          <div>
            <strong title={model}>{shortModel(model)}</strong>
            <small>{providerLabel} · {runtime}{serverURL ? ` · ${serverURL.replace(/^https?:\/\//, '')}` : ''}</small>
          </div>
        </div>
        <div className="monitor-strip-kpis">
          <div><small>tok/s</small><strong>{tokS > 0 ? tokS.toFixed(1) : '—'}</strong></div>
          <div><small>GPU</small><strong>{gpuUtil}%</strong></div>
          <div>
            <small>VRAM</small>
            <strong>{formatMiB(vramUsed)} <em>/ {formatMiB(vramTotal)}</em></strong>
          </div>
          <div><small>Temp</small><strong>{temp ? `${temp}°` : '—'}</strong></div>
          <div><small>Ctx</small><strong>{ctx ? ctx.toLocaleString('es-ES') : '—'}</strong></div>
        </div>
      </section>

      <div className={`monitor-panel${tab === 'latency' ? ' is-active' : ''}`} aria-hidden={tab !== 'latency'}>
        <LabCapacityView />
      </div>
      <div className={`monitor-panel${tab === 'sparkdash' ? ' is-active' : ''}`} aria-hidden={tab !== 'sparkdash'}>
        <LabSparkDashView />
      </div>
    </div>
  )
}
