import { useEffect, useMemo, useState } from 'react'
import {
  Activity,
  ArrowRight,
  Briefcase,
  Check,
  Clapperboard,
  FolderKanban,
  FolderOpen,
  Github,
  MapPinned,
  MessageSquare,
  Plus,
  Star,
  Trash2,
  Workflow,
  BrainCircuit,
  Library,
  X,
} from 'lucide-react'
import { isFavorite, toggleFavorite } from '../core/favorites'
import { appBridge } from '../core/bridge'
import '../styles/projects.css'

export type ProjectAccent = 'violet' | 'coral' | 'mint' | 'amber'

export type EstarusProject = {
  id: string
  name: string
  description: string
  accent: ProjectAccent
  modules: string[]
  notes: string
  session_id?: string
  working_dir?: string
  repo_url?: string
  created_at: string
  updated_at: string
}

type ProjectsBridge = {
  GetProjects: () => Promise<EstarusProject[]>
  CreateProject: (request: {
    name: string
    description: string
    accent: string
    modules: string[]
    notes: string
    session_id?: string
    working_dir?: string
  }) => Promise<EstarusProject>
  UpdateProject: (request: {
    id: string
    name: string
    description: string
    accent: string
    modules: string[]
    notes: string
    session_id?: string
    working_dir?: string
  }) => Promise<EstarusProject>
  DeleteProject: (id: string) => Promise<void>
  PickWorkingFolder?: () => Promise<string>
  SetAgentWorkspaceRoot?: (path: string) => Promise<string>
  GetCoworkSession?: (id: string) => Promise<{ id: string; messages: unknown[] } | null>
  ImportGitHubProject?: (repoURL: string, targetDir: string) => Promise<EstarusProject>
  GitProjectPull?: (id: string) => Promise<string>
  GitProjectPush?: (id: string, message: string) => Promise<string>
}

type Page = 'leads' | 'video' | 'ai' | 'home' | 'automations' | 'lab' | 'sparkdash' | 'library' | 'monitor' | 'empleo'

const moduleOptions: Array<{ id: Page; label: string; icon: typeof MapPinned }> = [
  { id: 'leads', label: 'Leads', icon: MapPinned },
  { id: 'video', label: 'Estudio de vídeo', icon: Clapperboard },
  { id: 'home', label: 'Nuevo (IA)', icon: BrainCircuit },
  { id: 'automations', label: 'Automatizaciones', icon: Workflow },
  { id: 'monitor', label: 'Mesa de Pruebas', icon: Activity },
  { id: 'library', label: 'Biblioteca', icon: Library },
  { id: 'empleo', label: 'Empleo', icon: Briefcase },
]

const accents: Array<{ id: ProjectAccent; label: string }> = [
  { id: 'violet', label: 'Violeta' },
  { id: 'coral', label: 'Coral' },
  { id: 'mint', label: 'Menta' },
  { id: 'amber', label: 'Ámbar' },
]

function bridge(): ProjectsBridge | undefined {
  return appBridge<ProjectsBridge>()
}

function formatDate(value: string) {
  if (!value) return '—'
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return date.toLocaleString('es-ES', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' })
}

function emptyDraft(): {
  name: string
  description: string
  accent: ProjectAccent
  modules: string[]
  notes: string
} {
  return { name: '', description: '', accent: 'violet', modules: ['leads'], notes: '' }
}

export default function ProjectsView({
  onNavigate,
  focusProjectId,
  onFavoritesChange,
  onResumeConversation,
}: {
  onNavigate: (page: Page) => void
  focusProjectId?: string
  onFavoritesChange?: () => void
  onResumeConversation?: (sessionId: string, workingDir?: string) => void
}) {
  const [projects, setProjects] = useState<EstarusProject[]>([])
  const [activeId, setActiveId] = useState('')
  const [error, setError] = useState('')
  const [saving, setSaving] = useState(false)
  const [composerOpen, setComposerOpen] = useState(false)
  const [draft, setDraft] = useState(emptyDraft())
  const [editNotes, setEditNotes] = useState('')
  const [favTick, setFavTick] = useState(0)
  const [githubOpen, setGithubOpen] = useState(false)
  const [githubRepo, setGithubRepo] = useState('')
  const [githubBusy, setGithubBusy] = useState(false)
  const [gitBusy, setGitBusy] = useState('')
  const [gitPushMsg, setGitPushMsg] = useState('')
  const [gitOut, setGitOut] = useState('')

  const refresh = async () => {
    try {
      const items = await bridge()?.GetProjects()
      setProjects(items || [])
      if (!activeId && items?.[0]) setActiveId(items[0].id)
    } catch (reason) {
      setError(String(reason))
    }
  }

  useEffect(() => {
    refresh()
  }, [])

  useEffect(() => {
    if (focusProjectId) setActiveId(focusProjectId)
  }, [focusProjectId])

  const active = useMemo(() => projects.find((item) => item.id === activeId) || null, [projects, activeId])

  useEffect(() => {
    setEditNotes(active?.notes || '')
  }, [active?.id])

  const createProject = async () => {
    if (!draft.name.trim()) {
      setError('Pon un nombre al proyecto.')
      return
    }
    setSaving(true)
    setError('')
    try {
      const created = await bridge()?.CreateProject({
        name: draft.name.trim(),
        description: draft.description.trim(),
        accent: draft.accent,
        modules: draft.modules,
        notes: draft.notes.trim(),
      })
      if (created) {
        setProjects((prev) => [created, ...prev.filter((item) => item.id !== created.id)])
        setActiveId(created.id)
        setComposerOpen(false)
        setDraft(emptyDraft())
      }
    } catch (reason) {
      setError(String(reason))
    } finally {
      setSaving(false)
    }
  }

  const saveNotes = async () => {
    if (!active) return
    setSaving(true)
    setError('')
    try {
      const updated = await bridge()?.UpdateProject({
        id: active.id,
        name: active.name,
        description: active.description,
        accent: active.accent,
        modules: active.modules,
        notes: editNotes,
        session_id: active.session_id || '',
        working_dir: active.working_dir || '',
      })
      if (updated) {
        setProjects((prev) => prev.map((item) => (item.id === updated.id ? updated : item)))
      }
    } catch (reason) {
      setError(String(reason))
    } finally {
      setSaving(false)
    }
  }

  const setWorkingFolder = async () => {
    if (!active) return
    try {
      const path = await bridge()?.PickWorkingFolder?.()
      if (!path) return
      await bridge()?.SetAgentWorkspaceRoot?.(path)
      const updated = await bridge()?.UpdateProject({
        id: active.id,
        name: active.name,
        description: active.description,
        accent: active.accent,
        modules: active.modules,
        notes: editNotes,
        session_id: active.session_id || '',
        working_dir: path,
      })
      if (updated) setProjects((prev) => prev.map((item) => (item.id === updated.id ? updated : item)))
    } catch (reason) {
      setError(String(reason))
    }
  }

  const resumeChat = async () => {
    if (active?.working_dir) {
      try {
        await bridge()?.SetAgentWorkspaceRoot?.(active.working_dir)
      } catch {
        /* keep going */
      }
    }
    if (!active?.session_id) {
      if (active?.working_dir) {
        onResumeConversation?.('', active.working_dir)
        return
      }
      setError('Este proyecto aún no tiene una conversación guardada. Vincula una carpeta o inicia una desde Nuevo.')
      return
    }
    try {
      const session = await bridge()?.GetCoworkSession?.(active.session_id)
      if (!session) throw new Error('No se encontró la conversación guardada.')
      onResumeConversation?.(active.session_id, active.working_dir)
    } catch (reason) {
      setError(String(reason))
    }
  }

  // Borrado en dos pasos (mismo patrón que Vídeo y el sidebar de chats).
  const [confirmRemoveId, setConfirmRemoveId] = useState('')
  const requestRemoveProject = () => {
    if (!active) return
    if (confirmRemoveId !== active.id) {
      setConfirmRemoveId(active.id)
      window.setTimeout(() => setConfirmRemoveId((current) => (current === active.id ? '' : current)), 3200)
      return
    }
    setConfirmRemoveId('')
    void removeProject(active.id)
  }

  const removeProject = async (id: string) => {
    setError('')
    try {
      await bridge()?.DeleteProject(id)
      setProjects((prev) => {
        const next = prev.filter((item) => item.id !== id)
        if (activeId === id) setActiveId(next[0]?.id || '')
        return next
      })
    } catch (reason) {
      setError(String(reason))
    }
  }

  const toggleModule = (id: string) => {
    setDraft((prev) => ({
      ...prev,
      modules: prev.modules.includes(id) ? prev.modules.filter((item) => item !== id) : [...prev.modules, id],
    }))
  }

  const importGitHub = async () => {
    const repo = githubRepo.trim()
    if (!repo) {
      setError('Pega la URL del repositorio (https://github.com/org/repo o org/repo).')
      return
    }
    setGithubBusy(true)
    setError('')
    try {
      const created = await bridge()?.ImportGitHubProject?.(repo, '')
      if (created) {
        setGithubRepo('')
        setGithubOpen(false)
        await refresh()
        setActiveId(created.id)
      }
    } catch (reason) {
      setError(String(reason))
    } finally {
      setGithubBusy(false)
    }
  }

  const pullProject = async (id: string) => {
    setGitBusy(id)
    setGitOut('')
    setError('')
    try {
      setGitOut((await bridge()?.GitProjectPull?.(id)) || '(sin salida)')
    } catch (reason) {
      setError(String(reason))
    } finally {
      setGitBusy('')
    }
  }

  const pushProject = async (id: string) => {
    const message = gitPushMsg.trim()
    setGitBusy(id)
    setGitOut('')
    setError('')
    try {
      setGitOut((await bridge()?.GitProjectPush?.(id, message)) || '(sin salida)')
    } catch (reason) {
      setError(String(reason))
    } finally {
      setGitBusy('')
      setGitPushMsg('')
    }
  }

  const toggleProjectFavorite = (project: EstarusProject) => {
    toggleFavorite({ id: project.id, label: project.name, kind: 'project' })
    setFavTick((value) => value + 1)
    onFavoritesChange?.()
  }

  const activeIsFavorite = active ? isFavorite(active.id) : false
  void favTick

  return (
    <div className="projects-view">
      <header className="page-hero projects-hero">
        <span className="page-icon"><FolderKanban size={27} /></span>
        <div>
          <span>Espacios de trabajo</span>
          <h1>Proyectos</h1>
          <p>Un proyecto reúne una conversación, su carpeta de trabajo y accesos directos en un solo sitio. Se crea solo cuando empiezas un chat; aquí lo organizas.</p>
        </div>
        <button className="primary-action" onClick={() => setComposerOpen(true)}>
          Nuevo proyecto <Plus size={16} />
        </button>
      </header>

      {error && <p className="projects-error">{error}</p>}

      <div className="projects-layout">
        <aside className="projects-list">
          {projects.length === 0 && (
            <button className="projects-empty" onClick={() => setComposerOpen(true)}>
              <Plus size={22} />
              <strong>Crea tu primer proyecto</strong>
              <span>Un espacio para leads, vídeo, IA y notas de contexto.</span>
            </button>
          )}
          {projects.map((project) => (
            <button
              key={project.id}
              className={`project-list-item ${activeId === project.id ? 'active' : ''} accent-${project.accent}`}
              onClick={() => setActiveId(project.id)}
            >
              <i />
              <span>
                <strong>{project.name}</strong>
                <small>{project.description || 'Sin descripción'}</small>
              </span>
            </button>
          ))}
        </aside>

        <section className="projects-detail">
          {!active ? (
            <div className="projects-detail-empty">
              <FolderKanban size={36} />
              <strong>Ningún proyecto seleccionado</strong>
              <p>Elige uno de la lista o crea uno nuevo. Un proyecto solo agrupa: no duplica archivos ni borra nada de Estarus al eliminarse.</p>
            </div>
          ) : (
            <>
              <header className={`projects-detail-head accent-${active.accent}`}>
                <div>
                  <span>Actualizado {formatDate(active.updated_at)}</span>
                  <h2>{active.name}</h2>
                  <p>{active.description || 'Sin descripción todavía.'}</p>
                </div>
                <div className="projects-detail-actions">
                  <button
                    className={`icon-button ${activeIsFavorite ? 'favorite-on' : ''}`}
                    aria-label={activeIsFavorite ? 'Quitar de favoritos' : 'Añadir a favoritos'}
                    title={activeIsFavorite ? 'Quitar de la barra lateral' : 'Fijar en la barra lateral'}
                    onClick={() => toggleProjectFavorite(active)}
                  >
                    <Star size={17} fill={activeIsFavorite ? 'currentColor' : 'none'} />
                  </button>
                  <button
                    className={`icon-button ${confirmRemoveId === active.id ? 'remove-confirm' : ''}`}
                    aria-label={confirmRemoveId === active.id ? 'Pulsa otra vez para eliminar' : 'Eliminar proyecto'}
                    title={confirmRemoveId === active.id ? '¿Seguro? Pulsa otra vez para eliminar' : 'Eliminar proyecto'}
                    onClick={requestRemoveProject}
                  >
                    <Trash2 size={17} />
                  </button>
                </div>
              </header>

              <div className="projects-modules">
                <span className="projects-label">Conversación y carpeta</span>
                <div className="projects-module-grid">
                  <button type="button" className="project-resume" onClick={() => void resumeChat()} disabled={!active.session_id && !active.working_dir}>
                    <MessageSquare size={18} />
                    <span>{active.session_id ? 'Continuar conversación' : (active.working_dir ? 'Abrir carpeta en Nuevo' : 'Sin chat ni carpeta')}</span>
                    <ArrowRight size={15} />
                  </button>
                  <button type="button" onClick={() => void setWorkingFolder()}>
                    <FolderOpen size={18} />
                    <span>{active.working_dir ? 'Cambiar carpeta' : 'Vincular carpeta'}</span>
                    <ArrowRight size={15} />
                  </button>
                  <button type="button" onClick={() => setGithubOpen((value) => !value)}>
                    <Github size={18} />
                    <span>{githubOpen ? 'Ocultar importación' : 'Importar repositorio de GitHub'}</span>
                    <ArrowRight size={15} />
                  </button>
                </div>
                {active.working_dir && (
                  <p className="projects-path" title={active.working_dir}>{active.working_dir}</p>
                )}
                {githubOpen && (
                  <div className="projects-github-row">
                    <input
                      value={githubRepo}
                      onChange={(event) => setGithubRepo(event.target.value)}
                      placeholder="https://github.com/org/repo o org/repo"
                    />
                    <button className="primary-action" disabled={githubBusy} onClick={() => void importGitHub()}>
                      {githubBusy ? 'Clonando…' : 'Clonar'}
                    </button>
                    <p className="projects-path">Necesitas la clave de GitHub conectada en Ajustes → GitHub.</p>
                  </div>
                )}
                {active.working_dir && (
                  <>
                    <div className="projects-git-actions">
                      <button type="button" disabled={gitBusy !== ''} onClick={() => void pullProject(active.id)}>
                        {gitBusy === active.id ? 'Pulling…' : 'Pull'}
                      </button>
                      <input
                        value={gitPushMsg}
                        onChange={(event) => setGitPushMsg(event.target.value)}
                        placeholder="Mensaje de commit (opcional)"
                      />
                      <button type="button" disabled={gitBusy !== ''} onClick={() => void pushProject(active.id)}>
                        {gitBusy === active.id ? 'Pushing…' : 'Push'}
                      </button>
                    </div>
                    {gitOut && <pre className="projects-git-out">{gitOut}</pre>}
                  </>
                )}
              </div>

              <div className="projects-modules">
                <span className="projects-label">Accesos directos</span>
                <div className="projects-module-grid">
                  {(active.modules.length ? active.modules : ['leads']).map((id) => {
                    const meta = moduleOptions.find((item) => item.id === id)
                    if (!meta) return null
                    const Icon = meta.icon
                    return (
                      <button key={id} onClick={() => onNavigate(meta.id)}>
                        <Icon size={18} />
                        <span>{meta.label}</span>
                        <ArrowRight size={15} />
                      </button>
                    )
                  })}
                </div>
              </div>

              <label className="projects-notes">
                <span className="projects-label">Notas del proyecto</span>
                <textarea
                  value={editNotes}
                  onChange={(event) => setEditNotes(event.target.value)}
                  rows={8}
                  placeholder="Objetivos, clientes, ideas, checklist…"
                />
                <button className="primary-action" disabled={saving || editNotes === (active.notes || '')} onClick={saveNotes}>
                  {saving ? 'Guardando…' : 'Guardar notas'}
                </button>
              </label>
            </>
          )}
        </section>
      </div>

      {composerOpen && (
        <div className="panel-backdrop" onMouseDown={(event) => event.target === event.currentTarget && setComposerOpen(false)}>
          <aside className="project-composer">
            <header>
              <div><span>Nuevo</span><h2>Crear proyecto</h2></div>
              <button onClick={() => setComposerOpen(false)} aria-label="Cerrar"><X size={19} /></button>
            </header>
            <label>
              <span>Nombre</span>
              <input value={draft.name} onChange={(event) => setDraft({ ...draft, name: event.target.value })} placeholder="Agencia local, canal, campaña…" autoFocus />
            </label>
            <label>
              <span>Descripción</span>
              <input value={draft.description} onChange={(event) => setDraft({ ...draft, description: event.target.value })} placeholder="Para qué sirve este espacio" />
            </label>
            <div className="composer-accents">
              <span>Acento</span>
              <div>
                {accents.map((item) => (
                  <button key={item.id} className={`accent-${item.id} ${draft.accent === item.id ? 'selected' : ''}`} onClick={() => setDraft({ ...draft, accent: item.id })}>
                    {draft.accent === item.id && <Check size={14} />}
                    {item.label}
                  </button>
                ))}
              </div>
            </div>
            <div className="composer-modules">
              <span>Herramientas</span>
              <div>
                {moduleOptions.map((item) => {
                  const Icon = item.icon
                  const selected = draft.modules.includes(item.id)
                  return (
                    <button key={item.id} className={selected ? 'selected' : ''} onClick={() => toggleModule(item.id)}>
                      <Icon size={16} />
                      {item.label}
                      {selected && <Check size={14} />}
                    </button>
                  )
                })}
              </div>
            </div>
            <button className="primary-action" disabled={saving} onClick={createProject}>
              {saving ? 'Creando…' : 'Crear proyecto'}
            </button>
          </aside>
        </div>
      )}
    </div>
  )
}
