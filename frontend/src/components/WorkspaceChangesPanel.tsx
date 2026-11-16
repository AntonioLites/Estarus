import { useCallback, useEffect, useState } from 'react'
import {
  CircleDot,
  ExternalLink,
  FileDiff,
  GitBranch,
  Loader2,
  RefreshCw,
} from 'lucide-react'
import {
  baseName,
  changeStatusColor,
  getWorkspaceChanges,
  openInOS,
  parseDiffLines,
  type WorkspaceChangeFileInfo,
  type WorkspaceChangesInfo,
} from '../core/workspace'

/**
 * Panel «Cambios»: los archivos tocados respecto al último commit, con su diff,
 * y lo que modificó el asistente en esta sesión. Refresca solo, suave.
 */
export function WorkspaceChangesPanel({ active = true }: { active?: boolean }) {
  const [data, setData] = useState<WorkspaceChangesInfo | null>(null)
  const [open, setOpen] = useState<string>('')
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const [tab, setTab] = useState<'git' | 'session'>('git')

  const refresh = useCallback(async () => {
    setLoading(true)
    setError('')
    const next = await getWorkspaceChanges()
    if (!next) setError('No se pudo leer el estado de cambios del proyecto.')
    else setData(next)
    setLoading(false)
  }, [])

  useEffect(() => {
    if (!active || data) return
    void refresh()
  }, [active, data, refresh])

  // Cambios de sesión → el panel se refresca cuando el asistente toca archivos.
  useEffect(() => {
    if (!active) return
    const timer = window.setInterval(() => { void refresh() }, 12000)
    return () => window.clearInterval(timer)
  }, [active, refresh])

  const files = data?.files ?? []
  const sessionChanges = data?.session_changes ?? []
  const shown = tab === 'git' ? files : []

  return (
    <div className="ws-changes">
      <div className="ws-changes-bar">
        <span className={`ws-branch ${data?.is_repo ? '' : 'is-off'}`} title={data?.dir || ''}>
          <GitBranch size={13} />
          {data?.is_repo ? data.branch || 'sin rama' : 'sin git'}
        </span>
        {data?.is_repo && (
          <span className="ws-delta" title={`${data.added_total} añadidas · ${data.deleted_total} borradas`}>
            <em>+{data.added_total}</em>
            <i>−{data.deleted_total}</i>
          </span>
        )}
        <button type="button" className="ws-icon-btn" onClick={() => void refresh()} disabled={loading} title="Actualizar" aria-label="Actualizar cambios">
          {loading ? <Loader2 size={14} className="ws-spin" /> : <RefreshCw size={14} />}
        </button>
      </div>

      <div className="ws-changes-tabs" role="tablist" aria-label="Tipo de cambios">
        <button type="button" role="tab" aria-selected={tab === 'git'} className={tab === 'git' ? 'active' : ''} onClick={() => setTab('git')}>
          Sin commitear
          <b>{files.length}</b>
        </button>
        <button type="button" role="tab" aria-selected={tab === 'session'} className={tab === 'session' ? 'active' : ''} onClick={() => setTab('session')}>
          De la sesión
          <b>{sessionChanges.length}</b>
        </button>
      </div>

      {error && <p className="ws-files-note warn">{error}</p>}
      {!error && data?.message && <p className="ws-files-note">{data.message}</p>}

      {tab === 'git' && (
        <ul className="ws-change-list" aria-label="Archivos modificados">
          {shown.map((file) => (
            <ChangeRow
              key={file.path}
              file={file}
              expanded={open === file.path}
              onToggle={() => setOpen(open === file.path ? '' : file.path)}
            />
          ))}
        </ul>
      )}

      {tab === 'session' && (
        <ul className="ws-change-list" aria-label="Cambios del asistente">
          {sessionChanges.map((change) => (
            <li key={change.id} className={`ws-change-item session ${change.undone ? 'undone' : ''}`}>
              <button type="button" className="ws-change-head" onClick={() => setOpen(open === change.id ? '' : change.id)}>
                <span className="ws-change-status" style={{ color: changeStatusColor(change.kind === 'delete' ? 'D' : change.created ? 'A' : 'M') }}>
                  {change.kind === 'delete' ? 'D' : change.created ? 'A' : 'M'}
                </span>
                <span className="ws-change-name" title={change.path}>{baseName(change.path)}</span>
                <span className="ws-change-kind">{changeLabel(change.kind)}{change.undone ? ' · deshecho' : ''}</span>
              </button>
              {open === change.id && change.diff && <DiffBlock diff={change.diff} />}
              {open === change.id && !change.diff && (
                <div className="ws-diff-empty">
                  <p className="ws-files-note">{change.path}</p>
                  <button type="button" className="ws-mini-btn" onClick={() => openInOS(change.path)}>
                    <ExternalLink size={13} />
                    Abrir
                  </button>
                </div>
              )}
            </li>
          ))}
          {sessionChanges.length === 0 && (
            <li className="ws-change-empty">
              <CircleDot size={14} />
              <span>Aún no hay cambios en esta conversación.</span>
            </li>
          )}
        </ul>
      )}

      {tab === 'git' && files.length === 0 && !loading && (
        <p className="ws-change-empty">
          <FileDiff size={14} />
          <span>Todo igual que el último commit.</span>
        </p>
      )}
    </div>
  )
}

function changeLabel(kind: string): string {
  switch (kind) {
    case 'write': return 'escribió'
    case 'edit': return 'editó'
    case 'delete': return 'borró'
    case 'rename': return 'renombró'
    case 'mkdir': return 'creó carpeta'
    default: return 'tocó'
  }
}

function ChangeRow({
  file,
  expanded,
  onToggle,
}: {
  file: WorkspaceChangeFileInfo
  expanded: boolean
  onToggle: () => void
}) {
  return (
    <li className="ws-change-item">
      <button type="button" className="ws-change-head" onClick={onToggle} aria-expanded={expanded}>
        <span className="ws-change-status" style={{ color: changeStatusColor(file.untracked ? '?' : file.status) }}>
          {file.untracked ? 'A' : file.status || 'M'}
        </span>
        <span className="ws-change-name" title={file.path}>{baseName(file.path)}</span>
        <span className="ws-change-count">
          {file.added > 0 && <em>+{file.added}</em>}
          {file.deleted > 0 && <i>−{file.deleted}</i>}
        </span>
      </button>
      {expanded && (
        <>
          {file.diff ? <DiffBlock diff={file.diff} truncated={file.truncated} /> : (
            <p className="ws-files-note">{file.label} · sin diff de texto</p>
          )}
          <div className="ws-change-foot">
            <button type="button" className="ws-mini-btn" onClick={() => openInOS(file.path)}>
              <ExternalLink size={13} />
              Abrir archivo
            </button>
          </div>
        </>
      )}
    </li>
  )
}

function DiffBlock({ diff, truncated = false }: { diff: string; truncated?: boolean }) {
  const lines = parseDiffLines(diff)
  return (
    <div className="ws-diff" role="region" aria-label="Diferencias">
      {lines.map((line, index) => (
        <div key={index} className={`ws-diff-line ws-diff-${line.kind}`}>
          <span className="ws-diff-mark" aria-hidden>
            {line.kind === 'add' ? '+' : line.kind === 'del' ? '−' : ''}
          </span>
          <span className="ws-diff-text">{line.text || ' '}</span>
        </div>
      ))}
      {truncated && <p className="ws-files-note">Diff recortado.</p>}
    </div>
  )
}
