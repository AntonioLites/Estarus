import { Component, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import {
  Briefcase,
  Check,
  CircleHelp,
  ClipboardList,
  Info,
  LoaderCircle,
  Save,
  Trash2,
  X,
} from 'lucide-react'
import { formatUserError } from '../core/workspaceShared'
import '../styles/empleo.css'
import { appBridge } from '../core/bridge'

const INFO_KEY = 'estarus_empleo_info_seen'

const empleoGuide = {
  what: 'Empleo te ayuda a decidir si una oferta de trabajo merece tu tiempo: compara la oferta con tu perfil/CV, te da una nota de 1 a 5 y guarda el resultado en tu seguimiento local.',
  steps: [
    'Rellena tu Perfil (rol objetivo + resumen de CV) y pulsa Guardar.',
    'En Nuevo, carga un modelo de IA (sin modelo no puede evaluar).',
    'Pega la URL o el texto de la oferta y pulsa Evaluar con IA local.',
    'Lee el informe A–G y la puntuación. Cambia el estado en el Seguimiento según decidas.',
  ],
  score: '≥ 4.0 conviene aplicar · 3.5–3.9 solo con motivo · < 3.5 mejor descartar.',
  sections: {
    profile: 'Quién eres para la IA: rol que buscas, skills y un resumen de CV. Cuanto más concreto, mejor el encaje.',
    evaluate: 'Aquí pegas la oferta. La IA local la analiza con una rúbrica (encaje CV, nivel, compensación, personalización, entrevista y legitimidad) y genera un informe.',
    tracker: 'Historial de candidaturas ya evaluadas. Filtra por estado (interesada, aplicar, aplicada, descartada) y abre el informe completo.',
  },
}

type EmpleoProfile = {
  name: string
  target_role: string
  skills: string[]
  cv_summary: string
  updated_at?: string
}

type EmpleoApplication = {
  id: string
  title: string
  company: string
  url: string
  score: number
  summary: string
  status: string
  report: string
  created_at: string
  updated_at: string
}

type EmpleoState = {
  profile: EmpleoProfile
  applications: EmpleoApplication[]
}

type EmpleoBridge = {
  GetEmpleoState?: () => Promise<EmpleoState>
  SaveEmpleoProfile?: (profile: EmpleoProfile) => Promise<EmpleoState>
  EvaluateJobListing?: (request: { url: string; listing: string; status: string }) => Promise<EmpleoApplication>
  UpdateEmpleoApplicationStatus?: (id: string, status: string) => Promise<EmpleoState>
  DeleteEmpleoApplication?: (id: string) => Promise<EmpleoState>
}

const statuses = [
  { id: 'interesada', label: 'Interesada' },
  { id: 'aplicar', label: 'Aplicar' },
  { id: 'aplicada', label: 'Aplicada' },
  { id: 'descartada', label: 'Descartada' },
] as const

function bridge(): EmpleoBridge | undefined {
  return appBridge<EmpleoBridge>()
}

function emptyProfile(): EmpleoProfile {
  return { name: '', target_role: '', skills: [], cv_summary: '' }
}

function emptyState(): EmpleoState {
  return { profile: emptyProfile(), applications: [] }
}

function asStringArray(value: unknown): string[] {
  if (!Array.isArray(value)) return []
  return value.map((item) => String(item ?? '').trim()).filter(Boolean)
}

function normalizeState(raw: unknown): EmpleoState {
  const data = (raw && typeof raw === 'object' ? raw : {}) as {
    profile?: Partial<EmpleoProfile> | null
    applications?: unknown
  }
  const profile: Partial<EmpleoProfile> = data.profile && typeof data.profile === 'object' ? data.profile : {}
  const applications = Array.isArray(data.applications)
    ? data.applications.map((item) => {
      const row = (item && typeof item === 'object' ? item : {}) as Partial<EmpleoApplication>
      const score = Number(row.score)
      return {
        id: String(row.id || ''),
        title: String(row.title || 'Oferta'),
        company: String(row.company || 'Sin empresa'),
        url: String(row.url || ''),
        score: Number.isFinite(score) ? score : 0,
        summary: String(row.summary || ''),
        status: String(row.status || 'interesada'),
        report: String(row.report || ''),
        created_at: String(row.created_at || ''),
        updated_at: String(row.updated_at || ''),
      } satisfies EmpleoApplication
    }).filter((item) => item.id)
    : []

  return {
    profile: {
      name: String(profile.name || ''),
      target_role: String(profile.target_role || ''),
      skills: asStringArray(profile.skills),
      cv_summary: String(profile.cv_summary || ''),
      updated_at: String(profile.updated_at || ''),
    },
    applications,
  }
}

function scoreTone(score: number) {
  if (score >= 4) return 'good'
  if (score >= 3.5) return 'mid'
  return 'low'
}

function formatScore(score: number) {
  const value = Number.isFinite(score) ? score : 0
  return value.toFixed(1)
}

class EmpleoErrorBoundary extends Component<{ children: ReactNode }, { error: string }> {
  state = { error: '' }

  static getDerivedStateFromError(error: unknown) {
    return { error: error instanceof Error ? error.message : String(error) }
  }

  render() {
    if (this.state.error) {
      return (
        <div className="empleo-view">
          <header className="page-hero">
            <span className="page-icon tool-empleo"><Briefcase size={27} /></span>
            <div>
              <span>Carrera</span>
              <h1>Empleo</h1>
              <p>No se pudo renderizar la herramienta. Reinicia Estarus o vuelve a Herramientas.</p>
            </div>
          </header>
          <div className="empleo-error" role="alert">{this.state.error}</div>
        </div>
      )
    }
    return this.props.children
  }
}

function SectionTip({ text }: { text: string }) {
  const [open, setOpen] = useState(false)
  return (
    <span className="empleo-tip">
      <button
        type="button"
        className={`empleo-tip-btn ${open ? 'on' : ''}`}
        aria-label="Qué es esta sección"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
      >
        <CircleHelp size={15} />
      </button>
      {open && <span className="empleo-tip-bubble" role="note">{text}</span>}
    </span>
  )
}

function EmpleoViewInner() {
  const [state, setState] = useState<EmpleoState>(emptyState)
  const [name, setName] = useState('')
  const [targetRole, setTargetRole] = useState('')
  const [skillsText, setSkillsText] = useState('')
  const [cvSummary, setCvSummary] = useState('')
  const [listing, setListing] = useState('')
  const [url, setUrl] = useState('')
  const [selectedID, setSelectedID] = useState('')
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [statusFilter, setStatusFilter] = useState('todas')
  const [infoOpen, setInfoOpen] = useState(() => localStorage.getItem(INFO_KEY) !== '1')

  const hydratedRef = useRef(false)
  const applyState = useCallback((raw: unknown, preferSelected?: string) => {
    const next = normalizeState(raw)
    setState(next)
    // Los inputs del perfil solo se rellenan la PRIMERA vez que llegan datos:
    // re-pintarlos en cada respuesta del bridge machacaba lo que el usuario
    // estaba escribiendo mientras se resolvía un guardado o una evaluación.
    if (!hydratedRef.current) {
      hydratedRef.current = true
      setName(next.profile.name)
      setTargetRole(next.profile.target_role)
      setSkillsText(next.profile.skills.join(', '))
      setCvSummary(next.profile.cv_summary)
    }
    setSelectedID((current) => {
      const wanted = preferSelected || current
      if (wanted && next.applications.some((item) => item.id === wanted)) return wanted
      return next.applications[0]?.id || ''
    })
  }, [])

  useEffect(() => {
    let cancelled = false
    const load = async () => {
      try {
        const api = bridge()
        if (!api?.GetEmpleoState) {
          if (!cancelled) setError('Esta función no está disponible en tu versión de Estarus. Actualiza la aplicación desde Ajustes → Actualizaciones.')
          return
        }
        const next = await api.GetEmpleoState()
        if (!cancelled) applyState(next)
      } catch (reason) {
        if (!cancelled) setError(formatUserError(reason))
      }
    }
    void load()
    return () => { cancelled = true }
  }, [applyState])

  const apps = useMemo(() => {
    const list = Array.isArray(state.applications) ? state.applications : []
    if (statusFilter === 'todas') return list
    return list.filter((item) => item.status === statusFilter)
  }, [state.applications, statusFilter])

  const selected = useMemo(() => {
    const list = Array.isArray(state.applications) ? state.applications : []
    return list.find((item) => item.id === selectedID) || apps[0] || null
  }, [state.applications, selectedID, apps])

  const saveProfile = async () => {
    setBusy('profile')
    setError('')
    try {
      const skills = skillsText.split(/[,;\n]/).map((item) => item.trim()).filter(Boolean)
      const next = await bridge()?.SaveEmpleoProfile?.({
        name: name.trim(),
        target_role: targetRole.trim(),
        skills,
        cv_summary: cvSummary,
      })
      if (next) applyState(next)
    } catch (reason) {
      setError(formatUserError(reason))
    } finally {
      setBusy('')
    }
  }

  const evaluate = async () => {
    setBusy('evaluate')
    setError('')
    try {
      const created = await bridge()?.EvaluateJobListing?.({
        url: url.trim(),
        listing: listing.trim(),
        status: 'interesada',
      })
      if (!created) throw new Error('No he podido analizar esa oferta. Prueba a pegar aquí la descripción completa del puesto e inténtalo otra vez.')
      const next = await bridge()?.GetEmpleoState?.()
      if (next) applyState(next, created.id)
      else applyState({ profile: state.profile, applications: [created, ...state.applications] }, created.id)
      setListing('')
      setUrl('')
    } catch (reason) {
      setError(formatUserError(reason))
    } finally {
      setBusy('')
    }
  }

  const setStatus = async (id: string, status: string) => {
    setBusy(`status-${id}`)
    setError('')
    try {
      const next = await bridge()?.UpdateEmpleoApplicationStatus?.(id, status)
      if (next) applyState(next, id)
    } catch (reason) {
      setError(formatUserError(reason))
    } finally {
      setBusy('')
    }
  }

  const remove = async (id: string) => {
    setBusy(`delete-${id}`)
    setError('')
    try {
      const next = await bridge()?.DeleteEmpleoApplication?.(id)
      if (next) applyState(next)
    } catch (reason) {
      setError(formatUserError(reason))
    } finally {
      setBusy('')
    }
  }

  const closeInfo = () => {
    setInfoOpen(false)
    localStorage.setItem(INFO_KEY, '1')
  }

  return (
    <div className="empleo-view">
      <header className="page-hero">
        <span className="page-icon tool-empleo"><Briefcase size={27} /></span>
        <div>
          <span>Carrera</span>
          <h1>Empleo</h1>
          <p>Filtro de ofertas: te dice si encajan contigo y guarda las que merecen seguimiento.</p>
        </div>
        <button
          type="button"
          className={`empleo-info-btn ${infoOpen ? 'on' : ''}`}
          onClick={() => setInfoOpen((value) => !value)}
          aria-expanded={infoOpen}
          title="Cómo usar Empleo"
        >
          <Info size={16} />
          Cómo usar
        </button>
      </header>

      {infoOpen && (
        <aside className="empleo-guide" aria-label="Guía de Empleo">
          <div className="empleo-guide-head">
            <strong>Qué es y cómo se usa</strong>
            <button type="button" onClick={closeInfo} aria-label="Cerrar guía"><X size={16} /></button>
          </div>
          <p>{empleoGuide.what}</p>
          <ol>
            {empleoGuide.steps.map((step) => <li key={step}>{step}</li>)}
          </ol>
          <p className="empleo-guide-score"><strong>Puntuación:</strong> {empleoGuide.score}</p>
          <p className="empleo-guide-note">Todo se guarda en este equipo (AppData/Estarus/empleo). No envía tu CV a internet.</p>
        </aside>
      )}

      {error && <div className="empleo-error" role="alert">{error}</div>}

      <div className="empleo-grid">
        <section className="empleo-panel">
          <div className="empleo-panel-head">
            <span className="empleo-panel-title">
              <ClipboardList size={16} />
              <strong>Tu perfil</strong>
              <SectionTip text={empleoGuide.sections.profile} />
            </span>
          </div>
          <p className="empleo-panel-blurb">Tu base para comparar ofertas. Sin perfil la evaluación será genérica.</p>
          <label>
            Nombre
            <input value={name} onChange={(e) => setName(e.target.value)} placeholder="Tu nombre" />
          </label>
          <label>
            Rol objetivo
            <input value={targetRole} onChange={(e) => setTargetRole(e.target.value)} placeholder="p. ej. Staff AI Engineer" />
          </label>
          <label>
            Skills (separadas por coma)
            <input value={skillsText} onChange={(e) => setSkillsText(e.target.value)} placeholder="Go, React, LLMs" />
          </label>
          <label>
            Resumen CV (markdown)
            <textarea
              rows={8}
              value={cvSummary}
              onChange={(e) => setCvSummary(e.target.value)}
              placeholder="Pega un resumen de tu CV o puntos clave"
            />
          </label>
          <button type="button" className="empleo-primary" onClick={() => void saveProfile()} disabled={busy === 'profile'}>
            {busy === 'profile' ? <LoaderCircle size={15} className="spin" /> : <Save size={15} />}
            Guardar perfil
          </button>
        </section>

        <section className="empleo-panel">
          <div className="empleo-panel-head">
            <span className="empleo-panel-title">
              <Briefcase size={16} />
              <strong>Evaluar una oferta</strong>
              <SectionTip text={empleoGuide.sections.evaluate} />
            </span>
          </div>
          <p className="empleo-panel-blurb">Pega una oferta y la IA local te dice si merece aplicar (hace falta un modelo activo en Nuevo).</p>
          <label>
            URL (opcional)
            <input value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://" />
          </label>
          <label>
            Texto de la oferta
            <textarea
              rows={10}
              value={listing}
              onChange={(e) => setListing(e.target.value)}
              placeholder="Pega aquí la descripción del puesto"
            />
          </label>
          <button
            type="button"
            className="empleo-primary"
            onClick={() => void evaluate()}
            disabled={busy === 'evaluate' || (!listing.trim() && !url.trim())}
          >
            {busy === 'evaluate' ? <LoaderCircle size={15} className="spin" /> : <Check size={15} />}
            Evaluar con IA local
          </button>
          <p className="empleo-hint">{empleoGuide.score}</p>
        </section>

        <section className="empleo-panel empleo-tracker">
          <div className="empleo-panel-head empleo-tracker-head">
            <span className="empleo-panel-title">
              <strong>Seguimiento de candidaturas</strong>
              <SectionTip text={empleoGuide.sections.tracker} />
            </span>
            <div className="empleo-filters">
              <button type="button" className={statusFilter === 'todas' ? 'on' : ''} onClick={() => setStatusFilter('todas')}>Todas</button>
              {statuses.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={statusFilter === item.id ? 'on' : ''}
                  onClick={() => setStatusFilter(item.id)}
                >
                  {item.label}
                </button>
              ))}
            </div>
          </div>

          <div className="empleo-tracker-body">
            <div className="empleo-list">
              {apps.length === 0 && <p className="empleo-empty">Aún no hay candidaturas. Evalúa una oferta para empezar.</p>}
              {apps.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={`empleo-card ${selected?.id === item.id ? 'active' : ''}`}
                  onClick={() => setSelectedID(item.id)}
                >
                  <span className={`empleo-score ${scoreTone(item.score)}`}>{formatScore(item.score)}</span>
                  <span>
                    <strong>{item.title}</strong>
                    <small>{item.company} · {item.status}{item.created_at ? ` · ${new Date(item.created_at).toLocaleDateString('es-ES')}` : ''}</small>
                  </span>
                </button>
              ))}
            </div>

            <div className="empleo-detail">
              {!selected && <p className="empleo-empty">Selecciona una candidatura para ver el informe.</p>}
              {selected && (
                <>
                  <div className="empleo-detail-head">
                    <div>
                      <h2>{selected.title}</h2>
                      <p>{selected.company}{selected.url ? ` · ${selected.url}` : ''}</p>
                    </div>
                    <span className={`empleo-score lg ${scoreTone(selected.score)}`}>{formatScore(selected.score)}/5</span>
                  </div>
                  <p className="empleo-summary">{selected.summary}</p>
                  <div className="empleo-status-row">
                    {statuses.map((item) => (
                      <button
                        key={item.id}
                        type="button"
                        className={selected.status === item.id ? 'on' : ''}
                        onClick={() => void setStatus(selected.id, item.id)}
                        disabled={busy.startsWith('status-')}
                      >
                        {item.label}
                      </button>
                    ))}
                    <button type="button" className="danger" onClick={() => void remove(selected.id)} disabled={busy.startsWith('delete-')}>
                      <Trash2 size={14} /> Eliminar
                    </button>
                  </div>
                  <pre className="empleo-report">{selected.report || 'Sin informe.'}</pre>
                </>
              )}
            </div>
          </div>
        </section>
      </div>
    </div>
  )
}

export default function EmpleoView() {
  return (
    <EmpleoErrorBoundary>
      <EmpleoViewInner />
    </EmpleoErrorBoundary>
  )
}
