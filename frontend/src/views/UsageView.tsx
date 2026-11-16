import { useCallback, useEffect, useMemo, useState } from 'react'
import { Activity, RefreshCw } from 'lucide-react'
import { appBridge } from '../core/bridge'
import '../styles/usage.css'

type Profile = { name: string; color: string; photo: string }

type UsageStats = {
  total_tokens: number
  prompt_tokens: number
  completion_tokens: number
  requests: number
  successes: number
  failures: number
  success_rate: number
  active_days: number
  streak: number
  p95_latency_ms: number
  last_hour_tokens: number
  last_day_tokens: number
  week_tokens: number
  day_change_pct: number
  week_change_pct: number
  heatmap: number[]
  providers: Array<{ provider: string; label: string; tokens: number; requests: number; percent: number }>
  models: Array<{ key: string; name: string; provider: string; tokens: number; requests: number }>
  message: string
}

type Bridge = {
  GetUsageStats?: () => Promise<UsageStats>
}

function bridge() {
  return appBridge<Bridge>()
}

function readProfile(): Profile {
  try {
    const raw = localStorage.getItem('estarus_profile')
    if (raw) return JSON.parse(raw) as Profile
  } catch { /* ignore */ }
  return { name: 'AntonioLites', color: '#14b8a6', photo: '' }
}

function formatTokens(value: number) {
  return Math.max(0, Math.round(value || 0)).toLocaleString('es-ES')
}

function formatPct(value: number) {
  const n = Number.isFinite(value) ? value : 0
  const sign = n > 0 ? '+' : ''
  return `${sign}${n.toFixed(0)}%`
}

function formatLatency(ms: number) {
  if (!ms || ms <= 0) return '—'
  if (ms < 1000) return `${ms} ms`
  return `${(ms / 1000).toFixed(1)} s`
}

const emptyStats: UsageStats = {
  total_tokens: 0,
  prompt_tokens: 0,
  completion_tokens: 0,
  requests: 0,
  successes: 0,
  failures: 0,
  success_rate: 0,
  active_days: 0,
  streak: 0,
  p95_latency_ms: 0,
  last_hour_tokens: 0,
  last_day_tokens: 0,
  week_tokens: 0,
  day_change_pct: 0,
  week_change_pct: 0,
  heatmap: Array.from({ length: 84 }, () => 0),
  providers: [],
  models: [],
  message: 'Sin actividad todavía',
}

export default function UsageView() {
  const profile = useMemo(() => readProfile(), [])
  // P4.1: el selector ahora filtra de verdad. Los datos cubren 84 días
  // (infra/usage.go) — «Último año» no tenía nada detrás y se retiró; queda
  // Día (celda = 1 día) o Semana (12 celdas agregadas del mismo array).
  const [range, setRange] = useState<'daily' | 'weekly'>('daily')
  const [stats, setStats] = useState<UsageStats>(emptyStats)
  const [busy, setBusy] = useState(false)
  const initial = (profile.name || 'E').trim().charAt(0).toUpperCase() || 'E'

  const refresh = useCallback(async () => {
    setBusy(true)
    try {
      const next = await bridge()?.GetUsageStats?.()
      if (next) setStats({ ...emptyStats, ...next, heatmap: next.heatmap?.length ? next.heatmap : emptyStats.heatmap })
    } catch {
      /* keep previous */
    } finally {
      setBusy(false)
    }
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const heatCells = useMemo(() => {
    const raw = stats.heatmap || emptyStats.heatmap
    if (range === 'daily') return raw
    // Semanas: los mismos 84 días agrupados en 12 semanas (antigua → hoy).
    const weeks: number[] = []
    for (let i = 0; i < raw.length; i += 7) {
      weeks.push(raw.slice(i, i + 7).reduce((sum, value) => sum + value, 0))
    }
    return weeks
  }, [range, stats])

  const maxHeat = Math.max(1, ...heatCells)

  return (
    <div className="usage-view">
      <header className="usage-head">
        <div className="usage-identity">
          <span className="usage-avatar" style={{ background: profile.photo ? `center/cover url(${profile.photo})` : profile.color }}>
            {!profile.photo && initial}
          </span>
          <div>
            <span>USO</span>
            <strong>{profile.name || 'Estarus'}</strong>
          </div>
        </div>
        <button type="button" className="usage-refresh" aria-label="Actualizar" onClick={() => void refresh()} disabled={busy}>
          <RefreshCw size={16} className={busy ? 'spin' : ''} />
        </button>
      </header>

      <section className="usage-hero">
        <span>Tokens locales</span>
        <strong>{formatTokens(stats.total_tokens)}</strong>
        <p>{stats.message || 'Cada respuesta de IA (Estarus / LM Studio) suma aquí.'}</p>
      </section>

      <section className="usage-kpis">
        {[
          ['Peticiones', formatTokens(stats.requests)],
          ['Entrada', formatTokens(stats.prompt_tokens)],
          ['Salida', formatTokens(stats.completion_tokens)],
          ['Días activos', String(stats.active_days)],
          ['Racha', String(stats.streak)],
          ['Éxito', `${Math.round(stats.success_rate || 0)}%`],
          ['P95 latencia', formatLatency(stats.p95_latency_ms)],
        ].map(([label, value]) => (
          <div key={label}><small>{label}</small><strong>{value}</strong></div>
        ))}
      </section>

      <section className="usage-card">
        <header>
          <div><Activity size={16} /><strong>Actividad de tokens</strong></div>
          <div className="usage-range">
            {([
              ['daily', 'Diario'],
              ['weekly', 'Semanal'],
            ] as const).map(([id, label]) => (
              <button key={id} type="button" className={range === id ? 'active' : ''} onClick={() => setRange(id)}>{label}</button>
            ))}
          </div>
        </header>
        <div className="usage-heatmap" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${range === 'weekly' ? 12 : 21}, 1fr)` }}>
          {heatCells.map((value, index) => (
            <i
              key={index}
              style={{ opacity: value ? Math.max(0.22, value / maxHeat) : 0.08 }}
              title={range === 'weekly' ? `${value} usos en la semana` : `${value} usos`}
            />
          ))}
        </div>
        <footer>
          <span>{stats.requests ? `${formatTokens(stats.requests)} usos registrados` : 'Sin actividad todavía'}</span>
          <small>{range === 'weekly' ? '12 semanas · Menos · Más' : 'Últimos 84 días · Menos · Más'}</small>
        </footer>
      </section>

      <section className="usage-grid">
        <article>
          <h3>Mezcla por motor</h3>
          {stats.providers.length === 0 ? (
            <p>Vacío</p>
          ) : (
            <ul className="usage-mix">
              {stats.providers.map((item) => (
                <li key={item.provider}>
                  <span>{item.label}</span>
                  <strong>{item.percent}%</strong>
                  <small>{formatTokens(item.tokens)} tok · {item.requests} pet.</small>
                </li>
              ))}
            </ul>
          )}
        </article>
        <article>
          <h3>Modelos más usados</h3>
          {stats.models.length === 0 ? (
            <p>0 modelos</p>
          ) : (
            <ul className="usage-mix">
              {stats.models.map((item) => (
                <li key={`${item.provider}-${item.key}`}>
                  <span title={item.key}>{item.name || item.key}</span>
                  <strong>{formatTokens(item.tokens)}</strong>
                  <small>{item.provider === 'lmstudio' ? 'LM Studio' : 'Estarus'} · {item.requests} pet.</small>
                </li>
              ))}
            </ul>
          )}
        </article>
        <article>
          <h3>Ritmo local</h3>
          <div className="usage-pace">
            <span><small>Última hora</small><strong>{formatTokens(stats.last_hour_tokens)}</strong></span>
            <span><small>Últimas 24 h</small><strong>{formatTokens(stats.last_day_tokens)}</strong></span>
            <span><small>Cambio 24 h</small><strong>{formatPct(stats.day_change_pct)}</strong></span>
            <span><small>Semana a semana</small><strong>{formatPct(stats.week_change_pct)}</strong></span>
          </div>
        </article>
      </section>
    </div>
  )
}
