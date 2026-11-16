import { useCallback, useEffect, useMemo, useState } from 'react'
import {
  ArrowDownToLine,
  ArrowUpFromLine,
  CircleAlert,
  ExternalLink,
  Github,
  KeyRound,
  Loader2,
  Plug,
  Plus,
  Radar,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  Unplug,
  X,
} from 'lucide-react'
import {
  connectionBridge,
  connectionError,
  fetchGitHubAccounts,
  fetchGitHubStatus,
  type GitHubAccountsInfo,
  type GitHubRepoInfo,
  type GitHubStatusInfo,
  type GitProjectInfo,
} from '../core/connections'
import { permissionPill, useEditsEnabled } from '../core/connectionPerm'
import '../styles/connection-panel.css'

function initialsOf(name: string, login: string): string {
  return (name.trim().charAt(0) || login.trim().charAt(0) || 'G').toUpperCase()
}

/** «git · ghp_…cdef» — de dónde sale la credencial, sin enseñarla entera. */
function accountHint(account: { source_label?: string; token_hint?: string }): string {
  return [account.source_label, account.token_hint].filter(Boolean).join(' · ')
}

export default function GitHubView() {
  const [status, setStatus] = useState<GitHubStatusInfo | null>(null)
  const [accounts, setAccounts] = useState<GitHubAccountsInfo | null>(null)
  const [repos, setRepos] = useState<GitHubRepoInfo[]>([])
  const [projects, setProjects] = useState<GitProjectInfo[]>([])
  const [busy, setBusy] = useState('')
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [detail, setDetail] = useState('')
  const [query, setQuery] = useState('')
  const [tokenDraft, setTokenDraft] = useState('')
  const [showTokenForm, setShowTokenForm] = useState(false)
  const [confirmForget, setConfirmForget] = useState('')

  const refresh = useCallback(async () => {
    const bridge = connectionBridge()
    const [next, shelf, repoList, projectList] = await Promise.all([
      fetchGitHubStatus(),
      fetchGitHubAccounts(),
      bridge.ListGitHubRepos?.().catch(() => null) ?? Promise.resolve(null),
      bridge.GetProjects?.().catch(() => null) ?? Promise.resolve(null),
    ])
    if (next) setStatus(next)
    if (shelf) setAccounts(shelf)
    if (repoList) setRepos(repoList)
    if (projectList) setProjects(projectList)
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  /** Una acción con resultado de estado: mismo patrón que el panel del lateral. */
  const act = useCallback(async (key: string, task: () => Promise<unknown> | undefined, done?: string) => {
    setBusy(key)
    setError('')
    try {
      await task()
      await refresh()
      if (done) setNotice(done)
    } catch (err) {
      setError(connectionError(err, 'No se ha podido completar la acción'))
      await refresh()
    } finally {
      setBusy('')
    }
  }, [refresh])

  const importRepo = async (repo: GitHubRepoInfo) => {
    setBusy(`repo:${repo.full_name}`)
    setError('')
    setDetail('')
    try {
      const project = await connectionBridge().ImportGitHubProject?.(repo.clone_url, '')
      if (project) {
        setDetail(`Importado ${repo.full_name} como proyecto «${project.name}».`)
        await refresh()
      }
    } catch (err) {
      setError(connectionError(err, `No se ha podido importar ${repo.full_name}`))
    } finally {
      setBusy('')
    }
  }

  const sync = async (kind: 'pull' | 'push', project: GitProjectInfo) => {
    setBusy(`${kind}:${project.id}`)
    setError('')
    setDetail('')
    try {
      const outcome = kind === 'pull'
        ? await connectionBridge().GitProjectPull?.(project.id)
        : await connectionBridge().GitProjectPush?.(project.id, 'Estarus')
      setDetail(`${kind === 'pull' ? 'Pull' : 'Push'} de «${project.name}»: ${String(outcome ?? '(sin salida)').slice(0, 400)}`)
    } catch (err) {
      setError(connectionError(err, `El ${kind} de «${project.name}» ha fallado`))
    } finally {
      setBusy('')
    }
  }

  const openRepo = (repo: GitHubRepoInfo) => {
    void connectionBridge().OpenAgentPath?.(`https://github.com/${repo.full_name}`).catch(() => undefined)
  }

  const addWithMachineCredential = () =>
    void act('add-git',
      () => connectionBridge().AddGitHubAccount?.(''),
      'Añadida la cuenta que ya usa git en este equipo.')

  const addWithToken = () => {
    const token = tokenDraft.trim()
    if (!token) {
      setError('Pega primero el Personal Access Token.')
      return
    }
    void act('add-token', async () => {
      await connectionBridge().AddGitHubAccount?.(token)
      setTokenDraft('')
      setShowTokenForm(false)
    }, 'Cuenta añadida y puesta en uso.')
  }

  const connected = Boolean(status?.connected)
  const shelf = accounts?.accounts ?? []
  const others = shelf.filter((account) => !account.active)
  const aiAccess = Boolean(accounts?.ai_access) && connected
  // «Modificación» apagado atenúa la pildora de permiso (la IA solo mira).
  const editsOn = useEditsEnabled()
  // Un solo boton por ficha (Desconectar): el permiso de la IA es pildora de
  // estado clicable junto al «en uso», no un segundo interruptor suelto.
  const perm = permissionPill(aiAccess, connected, editsOn)
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    if (!needle) return repos
    return repos.filter((repo) => repo.full_name.toLowerCase().includes(needle))
  }, [repos, query])
  const gitProjects = useMemo(() => projects.filter((project) => Boolean(project.repo_url)), [projects])

  return (
    <div className="connections-view cx-page">
      <header className="cx-page-head">
        <span className="cx-page-icon"><Github size={19} /></span>
        <div className="cx-page-title">
          <h1>GitHub</h1>
          <p>Guarda tantas cuentas como quieras; la que pongas en uso es la que trabaja aquí y con la que la IA puede operar.</p>
        </div>
        <div className="cx-page-actions">
          <span className={`cx-net ${connected ? 'ok' : ''}`} title={status?.message || 'Estado de la sesión'}>
            {connected ? status?.login || 'conectado' : 'desconectado'}
          </span>
          <button type="button" className="cx-icon" onClick={() => void refresh()} title="Volver a consultar" aria-label="Volver a consultar">
            <Radar size={16} />
          </button>
          {!connected && (
            <button type="button" className="cx-primary" onClick={addWithMachineCredential} disabled={busy === 'add-git'}>
              {busy === 'add-git' ? <Loader2 size={15} className="cx-spin" /> : <Plug size={15} />}
              Conectar con la credencial de git
            </button>
          )}
        </div>
      </header>

      {error && <p className="cx-error"><CircleAlert size={15} /> <span>{error}</span></p>}
      {notice && !error && <p className="cx-note">{notice}</p>}

      <div className="cx-cols">
        <section className="cx-card" aria-label="Cuentas de GitHub">
          <div className="cx-card-head">
            <h2>Cuentas</h2>
            <span className="cx-count">{shelf.length}</span>
            {aiAccess && (
              <span className="cx-count ai cx-count-right" title="La IA puede leer y escribir en GitHub">
                <Sparkles size={11} /> IA trabajando
              </span>
            )}
          </div>

          {shelf.length === 0 ? (
            <div className="cx-empty">
              <Github size={22} />
              <p>Aún no hay cuentas. Añádela con la credencial que ya tienes en git, o pega un Personal Access Token.</p>
            </div>
          ) : (
            <>
              {shelf.filter((account) => account.active).map((account) => (
                <div key={account.id} className="cx-account">
                  <span
                    className={`cx-avatar ${account.avatar_url ? 'cx-avatar-photo' : ''}`}
                    style={account.avatar_url ? { backgroundImage: `url(${account.avatar_url})` } : undefined}
                  >
                    {!account.avatar_url && initialsOf(account.name, account.login)}
                  </span>
                  <span className="cx-id">
                    <strong>{account.name || account.login}</strong>
                    <small>{accountHint(account) || 'sesión activa'}</small>
                    <span className="cx-row-line">
                      <span className="cx-state ok">en uso</span>
                      {perm.visible && (
                        <button
                          type="button"
                          className={`cx-perm ${perm.on ? 'on' : ''} ${perm.muted ? 'muted' : ''}`}
                          aria-label={perm.label}
                          aria-pressed={perm.on}
                          title={perm.title}
                          disabled={busy === 'ia'}
                          onClick={() => void act('ia', () => connectionBridge().SetGitHubAIAccess?.(!aiAccess))}
                        >
                          <Sparkles size={11} /> {perm.label}
                        </button>
                      )}
                    </span>
                  </span>
                  <span className="cx-row-actions">
                    <button
                      type="button"
                      className="cx-ghost"
                      disabled={busy === 'revalidate'}
                      title="Volver a comprobar la sesión"
                      onClick={() => void act('revalidate', () => connectionBridge().ConnectGitHub?.())}
                    >
                      {busy === 'revalidate' ? <Loader2 size={14} className="cx-spin" /> : <RefreshCw size={14} />}
                      Revalidar
                    </button>
                    <button
                      type="button"
                      className="cx-ghost"
                      disabled={busy === 'disconnect'}
                      onClick={() => void act('disconnect', () => connectionBridge().ClearGitHubToken?.(), 'Desconectado. La cuenta sigue guardada para volver en un click.')}
                    >
                      {busy === 'disconnect' ? <Loader2 size={14} className="cx-spin" /> : <Unplug size={14} />}
                      Desconectar
                    </button>
                  </span>
                </div>
              ))}

              {connected && (
                <p className="cx-hint">
                  La pildora «{perm.label}» de la cuenta en uso es el permiso de la IA: pulsale para que pueda abrir issues, revisar PRs y crear ramas con ella, como si fueras tú.
                </p>
              )}

              {others.length > 0 && (
                <>
                  <p className="cx-section">Otras cuentas</p>
                  <ul className="cx-list">
                    {others.map((account) => (
                      <li key={account.id} className="cx-item">
                        <span
                          className={`cx-avatar ${account.avatar_url ? 'cx-avatar-photo' : ''}`}
                          style={account.avatar_url ? { backgroundImage: `url(${account.avatar_url})` } : undefined}
                        >
                          {!account.avatar_url && initialsOf(account.name, account.login)}
                        </span>
                        <span className="cx-id">
                          <strong>@{account.login}</strong>
                          <small>{accountHint(account)}</small>
                        </span>
                        <span className="cx-row-actions">
                          <button
                            type="button"
                            className="cx-primary"
                            disabled={busy === `use:${account.id}`}
                            onClick={() => void act(`use:${account.id}`, () => connectionBridge().UseGitHubAccount?.(account.id), `Cuenta @${account.login} puesta en uso.`)}
                          >
                            {busy === `use:${account.id}` ? <Loader2 size={14} className="cx-spin" /> : <Plug size={14} />}
                            Usar
                          </button>
                          {confirmForget === account.id ? (
                            <button
                              type="button"
                              className="cx-danger"
                              disabled={busy === `forget:${account.id}`}
                              onClick={() => void act(`forget:${account.id}`, () => connectionBridge().RemoveGitHubAccount?.(account.id), `Cuenta @${account.login} olvidada.`)}
                            >
                              <Trash2 size={13} /> Confirmar
                            </button>
                          ) : (
                            <button type="button" className="cx-icon" aria-label={`Olvidar @${account.login}`} onClick={() => setConfirmForget(account.id)}>
                              <Trash2 size={14} />
                            </button>
                          )}
                        </span>
                      </li>
                    ))}
                  </ul>
                </>
              )}
            </>
          )}

          <div className="cx-actions-row" style={{ marginTop: 10 }}>
            <button type="button" className="cx-add" onClick={addWithMachineCredential} disabled={busy === 'add-git'}>
              {busy === 'add-git' ? <Loader2 size={14} className="cx-spin" /> : <Plus size={14} />}
              Añadir con la credencial de git
            </button>
            <button type="button" className="cx-ghost" onClick={() => { setShowTokenForm((value) => !value); setError('') }}>
              <KeyRound size={14} /> Pegar token
            </button>
          </div>

          {showTokenForm && (
            <div className="cx-form" style={{ marginTop: 8 }}>
              <label>
                <span>Personal Access Token</span>
                <input
                  type="password"
                  value={tokenDraft}
                  placeholder="ghp_…"
                  spellCheck={false}
                  onChange={(event) => setTokenDraft(event.target.value)}
                />
              </label>
              <div className="cx-actions-row">
                <button type="button" className="cx-primary" onClick={addWithToken} disabled={busy === 'add-token'}>
                  {busy === 'add-token' ? <Loader2 size={14} className="cx-spin" /> : <Plug size={14} />}
                  Añadir cuenta
                </button>
                <button
                  type="button"
                  className="cx-ghost"
                  title="Abrir GitHub para crear un token"
                  onClick={() => void connectionBridge().OpenGitHubTokenPage?.().catch(() => undefined)}
                >
                  <ExternalLink size={14} /> Crear token
                </button>
                <button type="button" className="cx-icon" aria-label="Cerrar" onClick={() => { setShowTokenForm(false); setTokenDraft('') }}>
                  <X size={14} />
                </button>
              </div>
              <p className="cx-hint">Se guarda en tu carpeta de configuración con permisos 0600; aquí solo se ve la pista <code>ghp_…cdef</code>.</p>
            </div>
          )}
        </section>

        <section className="cx-card" aria-label="Repositorios">
          <div className="cx-card-head">
            <h2>Repositorios</h2>
            {connected && <span className="cx-count">{filtered.length}</span>}
          </div>

          {connected && (
            <div className="cx-form" style={{ padding: 8 }}>
              <div className="cx-row">
                <label>
                  <span>Filtrar</span>
                  <input value={query} placeholder="nombre del repo…" onChange={(event) => setQuery(event.target.value)} />
                </label>
              </div>
            </div>
          )}

          {!connected ? (
            <div className="cx-empty" style={{ marginTop: 8 }}>
              <Github size={22} />
              <p>Conecta una cuenta para ver tus repositorios e importarlos como proyectos de Estarus.</p>
            </div>
          ) : filtered.length === 0 ? (
            <div className="cx-empty" style={{ marginTop: 8 }}>
              <Search size={20} />
              <p>{repos.length ? 'Ningún repositorio coincide con el filtro.' : 'No tienes repositorios accesibles con esta cuenta.'}</p>
            </div>
          ) : (
            <ul className="cx-list" style={{ marginTop: 8 }}>
              {filtered.map((repo) => (
                <li key={repo.full_name} className="cx-item">
                  <span className="cx-avatar"><Github size={15} /></span>
                  <span className="cx-id">
                    <strong>{repo.name}</strong>
                    <small title={repo.full_name}>{repo.full_name}</small>
                  </span>
                  <span className="cx-row-actions">
                    <span className="cx-meta">{repo.private ? 'privado' : ''}</span>
                    <button
                      type="button"
                      className="cx-primary"
                      onClick={() => void importRepo(repo)}
                      disabled={busy === `repo:${repo.full_name}`}
                      title="Clonar en tu carpeta de trabajo y crear el proyecto"
                    >
                      {busy === `repo:${repo.full_name}` ? <Loader2 size={14} className="cx-spin" /> : <ArrowDownToLine size={14} />}
                      Importar
                    </button>
                    <button type="button" className="cx-icon" title="Abrir en el navegador" aria-label={`Abrir ${repo.full_name}`} onClick={() => openRepo(repo)}>
                      <ExternalLink size={14} />
                    </button>
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>
      </div>

      <section className="cx-card" aria-label="Proyectos con remoto">
        <div className="cx-card-head">
          <h2>Proyectos con remoto</h2>
          <span className="cx-count">{gitProjects.length}</span>
        </div>

        {gitProjects.length === 0 ? (
          <div className="cx-empty">
            <ArrowUpFromLine size={20} />
            <p>Los proyectos que importes de GitHub, o los que tengan URL de remoto, aparecen aquí para traer y subir cambios.</p>
          </div>
        ) : (
          <ul className="cx-list">
            {gitProjects.map((project) => (
              <li key={project.id} className="cx-item">
                <span className="cx-avatar">{initialsOf(project.name, project.name)}</span>
                <span className="cx-id">
                  <strong>{project.name}</strong>
                  <small title={project.repo_url}>{project.repo_url}</small>
                </span>
                <span className="cx-row-actions">
                  <button type="button" className="cx-ghost" onClick={() => void sync('pull', project)} disabled={busy === `pull:${project.id}`}>
                    {busy === `pull:${project.id}` ? <Loader2 size={14} className="cx-spin" /> : <ArrowDownToLine size={14} />}
                    Pull
                  </button>
                  <button type="button" className="cx-ghost" onClick={() => void sync('push', project)} disabled={busy === `push:${project.id}`}>
                    {busy === `push:${project.id}` ? <Loader2 size={14} className="cx-spin" /> : <ArrowUpFromLine size={14} />}
                    Push
                  </button>
                </span>
              </li>
            ))}
          </ul>
        )}

        {detail && (
          <div className="cx-out">
            <div className="cx-out-head"><code>resultado</code></div>
            <pre>{detail}</pre>
          </div>
        )}
      </section>
    </div>
  )
}
