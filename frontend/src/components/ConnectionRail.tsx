import { Github, Server } from 'lucide-react'
import { useConnectionStatus } from './ConnectionButtons'
import { useConnRailPrefs } from '../core/connRail'
import '../styles/panels.css'

type OpenablePage = 'spark' | 'github'

/**
 * Riel de conexiones pegado al lado izquierdo de la caja del chat: dos avisos
 * con navegación. La gestión vive en UNA sola superficie por módulo — las
 * páginas completas Spark (SSH) y GitHub — y el riel solo pinta el estado en
 * vivo y lleva a ella (S6: el panel del chat, que era una segunda
 * implementación de la misma lista, se jubila).
 *
 * Punto 75: cada botón se puede ocultar desde Ajustes → Conexiones; con los
 * dos ocultos el riel no se pinta en absoluto.
 */
export function ConnectionRail({
  onOpenPage,
  disabled = false,
}: {
  onOpenPage: (page: OpenablePage) => void
  disabled?: boolean
}) {
  const { remote, github, githubState, sparkState } = useConnectionStatus()
  const railPrefs = useConnRailPrefs()
  const hosts = remote?.hosts ?? []
  const connectedHost = hosts.find((host) => host.connected) ?? null
  const usableHosts = hosts.filter((host) => host.ai_access).length

  if (!railPrefs.spark && !railPrefs.github) return null

  return (
    <div className="conn-rail">
      <div className="conn-rail-buttons" role="toolbar" aria-label="Conexiones rápidas">
        {railPrefs.spark && (
          <button
            type="button"
            className="conn-rail-btn"
            onClick={() => onOpenPage('spark')}
            disabled={disabled}
            aria-label={`SSH — ${connectedHost ? `conectado a ${connectedHost.name}` : 'sin conectar'}`}
            data-label={connectedHost ? `SSH · ${connectedHost.name}` : 'SSH'}
          >
            <Server size={16} />
            <span className={`conn-dot rail-dot ${sparkState}`} />
            {usableHosts > 0 && <span className="conn-rail-badge">{usableHosts}</span>}
          </button>
        )}
        {railPrefs.github && (
          <button
            type="button"
            className="conn-rail-btn"
            onClick={() => onOpenPage('github')}
            disabled={disabled}
            aria-label={`GitHub — ${github?.connected ? `conectado como ${github.login}` : 'sin conectar'}`}
            data-label={github?.connected ? `GitHub · ${github.login}` : 'GitHub'}
          >
            <Github size={16} />
            <span className={`conn-dot rail-dot ${githubState}`} />
          </button>
        )}
      </div>
    </div>
  )
}
