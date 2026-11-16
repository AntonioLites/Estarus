import { useEffect, useState } from 'react'
import { Download, ExternalLink, PackageCheck, Puzzle, RefreshCw, Trash2, X } from 'lucide-react'
import { appBridge } from '../core/bridge'
import '../styles/settings-plugins.css'

export type EstarusPluginInfo = {
  name: string
  version: string
  description: string
  author: string
  license: string
  source: 'user' | 'bundled'
  path: string
  enabled: boolean
  mcp_servers: Array<{ name: string; command: string; args: string[] }>
  seed_hash?: string
  marketplace?: string
}

export type MarketplaceInfo = {
  name: string
  url: string
  added_at?: string
}

export type MarketplacePlugin = {
  name: string
  version: string
  description: string
  license: string
  package_url: string
  sha256: string
}

export type EstarusPluginTool = {
  name: string
  description: string
  plugin: string
  side_effect: boolean
  needs_approval: boolean
}

type PluginsBridge = {
  ListPlugins?: () => Promise<EstarusPluginInfo[]>
  SetPluginEnabled?: (name: string, enabled: boolean) => Promise<void>
  InstallPlugin?: (name: string) => Promise<EstarusPluginInfo>
  InstallPluginURL?: (url: string, sha256: string) => Promise<EstarusPluginInfo>
  RemovePlugin?: (name: string) => Promise<void>
  ListMarketplaces?: () => Promise<MarketplaceInfo[]>
  AddMarketplace?: (name: string, url: string) => Promise<MarketplacePlugin[]>
  RemoveMarketplace?: (url: string) => Promise<void>
  RefreshMarketplace?: (name: string, url: string) => Promise<MarketplacePlugin[]>
  ListMarketplacePlugins?: (url: string) => Promise<MarketplacePlugin[]>
  ListPluginTools?: () => Promise<EstarusPluginTool[]>
}

function bridge(): PluginsBridge | undefined {
  return appBridge<PluginsBridge>()
}

// Panel "Plugins" en Ajustes — instalación, enable/disable, marketplaces.
export default function PluginsView() {
  const [plugins, setPlugins] = useState<EstarusPluginInfo[]>([])
  const [tools, setTools] = useState<EstarusPluginTool[]>([])
  const [catalog, setCatalog] = useState<Array<{ name: string; url: string; plugins: MarketplacePlugin[] }>>([])
  const [mktName, setMktName] = useState('')
  const [mktUrl, setMktUrl] = useState('')
  const [message, setMessage] = useState('')
  const [busy, setBusy] = useState('')

  const refreshPlugins = () => {
    void bridge()?.ListPlugins?.()
      .then(setPlugins)
      .catch(() => setMessage('No se pudo listar los plugins.'))
  }
  const refreshTools = () => {
    void bridge()?.ListPluginTools?.()
      .then(setTools)
      .catch(() => {})
  }
  const refreshMarketplaces = () => {
    void bridge()?.ListMarketplaces?.()
      .then(async (list) => {
        const rows: Array<{ name: string; url: string; plugins: MarketplacePlugin[] }> = []
        for (const item of list) {
          const fetched = await bridge()?.ListMarketplacePlugins?.(item.url)
          rows.push({ name: item.name, url: item.url, plugins: fetched ?? [] })
        }
        setCatalog(rows)
      })
      .catch(() => setMessage('No se pudo listar los marketplaces.'))
  }

  useEffect(() => {
    refreshPlugins()
    refreshTools()
    refreshMarketplaces()
  }, [])

  const addMarketplace = () => {
    if (!mktName.trim() || !mktUrl.trim()) return
    setBusy('marketplace')
    setMessage('')
    void bridge()?.AddMarketplace?.(mktName.trim(), mktUrl.trim())
      .then((plugins) => {
        setMessage(`Marketplace «${mktName.trim()}» añadido (${plugins.length} plugins).`)
        setMktName('')
        setMktUrl('')
        refreshMarketplaces()
      })
      .catch((err) => setMessage(String(err)))
      .finally(() => setBusy(''))
  }

  const removeMarketplace = (url: string) => {
    void bridge()?.RemoveMarketplace?.(url)
      .then(() => refreshMarketplaces())
      .catch((err) => setMessage(String(err)))
  }

  const refreshCatalog = (name: string, url: string) => {
    setBusy('mkt-' + url)
    setMessage('')
    void bridge()?.RefreshMarketplace?.(name, url)
      .then((plugins) => {
        setCatalog((rows) => rows.map((row) => (row.url === url ? { ...row, plugins } : row)))
        setMessage(`Catálogo «${name}» refrescado: ${plugins.length} plugins.`)
      })
      .catch((err) => setMessage(String(err)))
      .finally(() => setBusy(''))
  }

  const toggle = (plugin: EstarusPluginInfo) => {
    void bridge()?.SetPluginEnabled?.(plugin.name, !plugin.enabled)
      .then(() => {
        refreshPlugins()
        refreshTools()
      })
      .catch((err) => setMessage(String(err)))
  }

  const install = (name: string) => {
    setBusy('install-' + name)
    setMessage('')
    void bridge()?.InstallPlugin?.(name)
      .then(() => {
        setMessage(`Plugin «${name}» instalado (contribuciones activas).`)
        refreshPlugins()
        refreshTools()
      })
      .catch((err) => setMessage(String(err)))
      .finally(() => setBusy(''))
  }

  const remove = (plugin: EstarusPluginInfo) => {
    void bridge()?.RemovePlugin?.(plugin.name)
      .then(() => setMessage(`Plugin «${plugin.name}» ${plugin.source === 'bundled' ? 'desactivado' : 'quitado'}.`))
      .catch((err) => setMessage(String(err)))
      .then(() => {
        refreshPlugins()
        refreshTools()
      })
  }

  return (
    <div className="plugins-panel">
      <div className="plugins-panel-head">
        <span className="settings-section-kicker"><Puzzle size={14} /> Extensiones</span>
        <h3>Plugins</h3>
        <p className="plugins-panel-note">
          Los plugins aportan skills, comandos y servidores MCP. La verificación de integridad usa el seed SHA-256.
        </p>
      </div>

      <div className="plugins-section">
        <h4>Instalados</h4>
        {plugins.length === 0 ? (
          <p className="plugins-empty">No hay plugins instalados. Añade un marketplace abajo.</p>
        ) : (
          <ul className="plugins-list">
            {plugins.map((plugin) => (
              <li key={plugin.name} className={plugin.enabled ? '' : 'muted'}>
                <div className="plugin-row-main">
                  <span className="plugin-name">{plugin.name} <small>v{plugin.version}</small></span>
                  <span className="plugin-source">{plugin.source === 'bundled' ? 'empaquetado' : 'usuario'}</span>
                  <span className="plugin-meta">
                    {plugin.mcp_servers?.length > 0 ? `${plugin.mcp_servers.length} MCP` : ''}{' '}
                    {plugin.marketplace ? `· ${plugin.marketplace}` : ''}
                  </span>
                </div>
                <p className="plugin-desc">{plugin.description}</p>
                <div className="plugin-row-actions">
                  <button type="button" className="plugin-toggle" onClick={() => toggle(plugin)}>
                    {plugin.enabled ? <PackageCheck size={14} /> : <X size={14} />}
                    {plugin.enabled ? 'Activo' : 'Desactivado'}
                  </button>
                  <button type="button" className="plugin-remove" onClick={() => remove(plugin)}>
                    <Trash2 size={14} /> {plugin.source === 'bundled' ? 'Desactivar' : 'Quitar'}
                  </button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="plugins-section">
        <h4>Herramientas contribuidas</h4>
        {tools.length === 0 ? (
          <p className="plugins-empty">Ningún plugin activo declara herramientas en su manifest (`tools`).</p>
        ) : (
          <ul className="plugins-tools-list">
            {tools.map((tool) => (
              <li key={tool.name} className="plugins-tool-chip">
                <span className="plugin-name">{tool.name}</span>
                <span className={tool.side_effect ? 'plugin-tool-tag mutating' : 'plugin-tool-tag readonly'}>
                  {tool.side_effect ? 'escritura' : 'solo lectura'}
                </span>
                <span className="plugin-tool-desc">{tool.description}</span>
                <span className="plugin-tool-from">via {tool.plugin}</span>
              </li>
            ))}
          </ul>
        )}
      </div>

      <div className="plugins-section">
        <h4>Marketplaces</h4>
        <div className="plugins-add-market">
          <input
            type="text"
            value={mktName}
            placeholder="Nombre (p. ej. mi-mercado)"
            onChange={(e) => setMktName(e.target.value)}
          />
          <input
            type="text"
            value={mktUrl}
            placeholder="URL del catálogo (https://…)"
            onChange={(e) => setMktUrl(e.target.value)}
          />
          <button type="button" className="plugins-add-btn" onClick={addMarketplace} disabled={busy === 'marketplace'}>
            <Download size={14} /> Añadir
          </button>
        </div>
        {catalog.map((row) => (
          <div key={row.url} className="plugins-market-row">
            <div className="plugins-market-head">
              <span>{row.name}</span>
              <span className="plugins-market-url">{row.url}</span>
              <button type="button" onClick={() => refreshCatalog(row.name, row.url)} disabled={busy === 'mkt-' + row.url}>
                <RefreshCw size={13} /> Refrescar
              </button>
              <button type="button" onClick={() => removeMarketplace(row.url)} title="Quitar marketplace">
                <Trash2 size={13} />
              </button>
            </div>
            <ul className="plugins-catalog">
              {row.plugins.length === 0 && <li className="plugins-empty">Catálogo vacío. Refresca o quita el marketplace.</li>}
              {row.plugins.map((item) => (
                <li key={item.name}>
                  <div className="plugin-row-main">
                    <span className="plugin-name">{item.name} <small>v{item.version}</small></span>
                    <span className="plugin-meta">{item.license}</span>
                  </div>
                  <p className="plugin-desc">{item.description}</p>
                  <button
                    type="button"
                    className="plugins-install-btn"
                    onClick={() => install(item.name)}
                    disabled={busy === 'install-' + item.name}
                  >
                    <Download size={13} /> Instalar
                  </button>
                </li>
              ))}
            </ul>
          </div>
        ))}
        <a className="plugins-external" href="https://github.com/anthropics/claude-code/blob/main/plugins" target="_blank" rel="noreferrer">
          <ExternalLink size={13} /> Catálogo de plugins populares (Claude Code)
        </a>
      </div>

      {message && <div className="plugins-message">{message}</div>}
    </div>
  )
}
