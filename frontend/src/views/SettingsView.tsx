import { useEffect, useState, type ReactNode } from 'react'
import {
  Download,
  MonitorCog,
  PackageCheck,
  Palette,
  Puzzle,
  RefreshCw,
  RotateCcw,
  Settings,
  ShieldCheck,
  SlidersHorizontal,
  UserRound,
  Workflow,
} from 'lucide-react'
import { formatUserError } from '../core/workspaceShared'
import { useConnRailPrefs, writeConnRailPrefs } from '../core/connRail'
import '../styles/settings.css'
import AutomationsView from './AutomationsView'
import ProfileEditor from './ProfileEditor'
import InstructionsSkillsPanel from './InstructionsSkillsPanel'
import HooksPanel from './HooksPanel'
import SandboxPanel from './SandboxPanel'
import PluginsView from './PluginsView'
import type { UserProfile } from './ProfilePanel'
import { APP_VERSION } from '../core/version'
import { appBridge } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'
import { readAdminPrefs, setShowToksIndicator, setShowChatLogsPref } from '../core/adminPrefs'

export type TextSize = 'comfortable' | 'large' | 'extra-large'
export type ChatFont = 'default' | 'minecraft'
export type ThemeId = 'calma' | 'noche' | 'grafito' | 'pizarra' | 'marmol' | 'tinta' | 'studio' | 'studio-sky'
export type UiScale = '0.92' | '1' | '1.08'
export type RadiusScale = '8' | '12' | '16'
export type ShellLayout = 'classic' | 'glance'
export type SettingsTab = 'profile' | 'appearance' | 'automations' | 'tools' | 'connections' | 'privacy' | 'admin'


type UpdateStatus = {
  current_version: string
  latest_version: string
  channel: string
  available: boolean
  configured: boolean
  installed: boolean
  distribution: string
  notes: string
  message: string
}

/* Un solo hueco de mensaje por panel: 'ok' se pinta en verde suave y 'error'
   en coral, así una confirmación («Canal guardado.») no parece un fallo. */
type PanelMessage = { text: string; kind: 'ok' | 'error' } | null
const panelMessageClass = (m: PanelMessage) => (m?.kind === 'ok' ? 'settings-ok' : 'settings-error')

type CompanyHubStatus = {
  enabled: boolean
  base_url: string
  org_id: string
  last_sync_at: string
  device_id?: string
  message: string
}

type MCPStatus = {
  enabled: boolean
  config_path: string
  servers: string[]
  tool_count: number
  message: string
}

type GitHubStatus = {
  connected: boolean
  login: string
  name: string
  message: string
}

type AppBridge = {
  GetUpdateStatus: () => Promise<UpdateStatus>
  CheckForUpdates: () => Promise<UpdateStatus>
  DownloadAndInstallUpdate: () => Promise<void>
  // R71: salida del flujo «Actualizar» — cancelar la descarga y cerrar la app
  // para que el instalador termine de instalar (el «Reiniciar ahora»).
  CancelUpdateDownload?: () => Promise<boolean>
  RestartEstarus?: () => Promise<void>
  GetUpdateChannel?: () => Promise<{ manifest_url?: string; token?: string }>
  SetUpdateChannel?: (manifestURL: string, token: string) => Promise<UpdateStatus>
  // v0.1.88: conmutador Estable/Experimental del selector de canal.
  SetUpdateChannelPreset?: (name: string) => Promise<UpdateStatus>
  GetCompanyHubStatus?: () => Promise<CompanyHubStatus>
  SetCompanyHubConfig?: (baseURL: string, orgID: string, token: string, enabled: boolean) => Promise<CompanyHubStatus>
  SyncCompanyHub?: () => Promise<CompanyHubStatus>
  GetGitHubStatus?: () => Promise<GitHubStatus>
  GetMCPStatus?: () => Promise<MCPStatus>
  SetMCPEnabled?: (enabled: boolean) => Promise<MCPStatus>
  GetComputerUseEnabled?: () => Promise<boolean>
  SetComputerUseEnabled?: (on: boolean) => Promise<void>
  OpenMCPConfig?: () => Promise<void>
  GetTallerRules?: () => Promise<{ title?: string; markdown?: string; note?: string }>
}

function bridge(): AppBridge | undefined {
  return appBridge<AppBridge>()
}

function runtimeBridge() {
  return wailsRuntime()
}

const sizeOptions: Array<{ id: TextSize; label: string; description: string; sample: string }> = [
  { id: 'comfortable', label: 'Cómodo', description: 'Más grande que antes, equilibrado para pantallas de escritorio.', sample: 'Aa' },
  { id: 'large', label: 'Grande', description: 'Aumenta textos, etiquetas y controles para leer sin esfuerzo.', sample: 'Aa' },
  { id: 'extra-large', label: 'Muy grande', description: 'Máxima legibilidad para trabajar a distancia de la pantalla.', sample: 'Aa' },
]

const themeOptions: Array<{ id: ThemeId; label: string; description: string }> = [
  { id: 'calma', label: 'Calma', description: 'El diseño sereno: grises suaves, un único acento azul y controles grandes y claros. Recomendado para trabajo diario.' },
  { id: 'noche', label: 'Noche Estarus', description: 'El look original: violeta, menta y coral sobre fondo oscuro.' },
  { id: 'grafito', label: 'Grafito', description: 'Oscuro sobrio. Grises contenidos, casi sin color de acento.' },
  { id: 'pizarra', label: 'Pizarra', description: 'Oscuro elegante con un único acento azul acero.' },
  { id: 'marmol', label: 'Mármol', description: 'Claro serio. Fondos cálidos y tipografía editorial.' },
  { id: 'tinta', label: 'Tinta', description: 'Alto contraste blanco y negro. Minimal y directo.' },
  { id: 'studio', label: 'Studio', description: 'Workbench LocalStudio: charcoal plano, hairlines y acento blanco.' },
  { id: 'studio-sky', label: 'Studio Sky', description: 'Misma capa Studio con acento azul cielo (#339cff).' },
]

const uiScaleOptions: Array<{ id: UiScale; label: string; description: string }> = [
  { id: '0.92', label: 'Compacta', description: 'Más densa, estilo herramienta profesional.' },
  { id: '1', label: 'Normal', description: 'Escala base de Estarus.' },
  { id: '1.08', label: 'Ampliada', description: 'Un poco más aire y lectura.' },
]

const radiusOptions: Array<{ id: RadiusScale; label: string; description: string }> = [
  { id: '8', label: 'Angulosa', description: 'Radios cortos, look técnico.' },
  { id: '12', label: 'Equilibrada', description: 'Por defecto en Estarus.' },
  { id: '16', label: 'Suave', description: 'Esquinas más redondeadas.' },
]

const chatFontOptions: Array<{ id: ChatFont; label: string; description: string; sample: string }> = [
  { id: 'default', label: 'Estándar', description: 'La misma fuente de la interfaz en todo el chat.', sample: 'Aa' },
  { id: 'minecraft', label: 'Minecraft', description: 'Monocraft en todo el chat: mensajes, pensamiento, código, registro y compositor.', sample: 'Aa' },
]

const shellLayoutOptions: Array<{ id: ShellLayout; label: string; description: string }> = [
  { id: 'glance', label: 'Glance', description: 'Pastilla centrada (o acoplable). Más lienzo para el chat. Por defecto en Estarus.' },
  { id: 'classic', label: 'Clásica', description: 'Barra izquierda con espacio, favoritos, recientes y fijados.' },
]

const tabs = [
  { id: 'profile' as SettingsTab, label: 'Perfil', detail: 'Tu identidad', icon: UserRound },
  { id: 'appearance' as SettingsTab, label: 'Pantalla', detail: 'Vista, tamaño y color', icon: Palette },
  { id: 'automations' as SettingsTab, label: 'Automatizaciones', detail: 'Tareas programadas', icon: Workflow },
  { id: 'tools' as SettingsTab, label: 'Herramientas', detail: 'Plugins y otras apps', icon: Puzzle },
  { id: 'connections' as SettingsTab, label: 'Conexiones', detail: 'Versiones y cuentas', icon: MonitorCog },
  { id: 'privacy' as SettingsTab, label: 'Privacidad', detail: 'Permisos', icon: ShieldCheck },
]

/** Fila compacta: título y frase corta a la izquierda, control a la derecha. */
function SettingRow({ title, hint, off, children }: { title: string; hint?: string; off?: boolean; children: ReactNode }) {
  return (
    <div className={`set-row${off ? ' off' : ''}`}>
      <div className="set-row-copy">
        <strong>{title}</strong>
        {hint ? <small>{hint}</small> : null}
      </div>
      <div className="set-row-control">{children}</div>
    </div>
  )
}

/** Control segmentado de una sola línea. */
function Segmented<T extends string>({ value, options, onChange, label }: {
  value: T
  options: Array<{ id: T; label: string; tip?: string; disabled?: boolean }>
  onChange: (next: T) => void
  label: string
}) {
  return (
    <div className="set-seg" role="radiogroup" aria-label={label}>
      {options.map((option) => (
        <button
          key={option.id}
          type="button"
          role="radio"
          aria-checked={value === option.id}
          className={value === option.id ? 'selected' : ''}
          disabled={option.disabled}
          title={option.tip}
          onClick={() => onChange(option.id)}
        >
          {option.label}
        </button>
      ))}
    </div>
  )
}

/** Interruptor de una sola línea. */
function Switch({ on, onChange, off, label }: { on: boolean; onChange: (next: boolean) => void; off?: boolean; label: string }) {
  return (
    <button
      type="button"
      className={`toggle-control${on ? ' on' : ''}`}
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={off}
      onClick={() => onChange(!on)}
    >
      <span />
    </button>
  )
}

/** Bloque plegable para lo que casi nadie toca. */
function Advanced({ title, children }: { title: string; children: ReactNode }) {
  return (
    <details className="set-advanced">
      <summary>{title}</summary>
      <div className="set-advanced-body">{children}</div>
    </details>
  )
}

export default function SettingsView({
  textSize,
  onTextSizeChange,
  theme,
  onThemeChange,
  chatFont = 'default',
  onChatFontChange,
  uiScale,
  onUiScaleChange,
  radiusScale,
  onRadiusScaleChange,
  shellLayout = 'glance',
  onShellLayoutChange,
  liquidGlass = false,
  onLiquidGlassChange,
  windowGlass = false,
  onWindowGlassChange,
  iconLabels = false,
  onIconLabelsChange,
  glanceDockDrag = true,
  onGlanceDockDragChange,
  initialTab = 'appearance',
  onProfileChange,
  onOpenConnections,
}: {
  textSize: TextSize
  onTextSizeChange: (size: TextSize) => void
  theme: ThemeId
  onThemeChange: (theme: ThemeId) => void
  chatFont?: ChatFont
  onChatFontChange?: (font: ChatFont) => void
  uiScale: UiScale
  onUiScaleChange: (scale: UiScale) => void
  radiusScale: RadiusScale
  onRadiusScaleChange: (radius: RadiusScale) => void
  shellLayout?: ShellLayout
  onShellLayoutChange?: (layout: ShellLayout) => void
  liquidGlass?: boolean
  onLiquidGlassChange?: (enabled: boolean) => void
  windowGlass?: boolean
  onWindowGlassChange?: (enabled: boolean) => void
  iconLabels?: boolean
  onIconLabelsChange?: (enabled: boolean) => void
  glanceDockDrag?: boolean
  onGlanceDockDragChange?: (enabled: boolean) => void
  initialTab?: SettingsTab
  onProfileChange?: (profile: UserProfile) => void
  /** Lleva al panel de Conexiones (cuentas de GitHub y máquinas SSH). */
  onOpenConnections?: (kind: 'github' | 'spark') => void
}) {
  const [tab, setTab] = useState<SettingsTab>(initialTab)
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null)
  const [checking, setChecking] = useState(false)
  const [installing, setInstalling] = useState(false)
  const [updateProgress, setUpdateProgress] = useState(0)
  // v0.1.88: spinner del conmutador Estable/Experimental del selector de canal.
  const [switchingChannel, setSwitchingChannel] = useState(false)
  /* Mensaje de panel: { kind: 'ok' } se pinta en verde suave; 'error' en coral.
     Un solo color para ambos casos hacía que una confirmación pareciera un fallo. */
  const [updateMessage, setUpdateMessage] = useState<PanelMessage>(null)
  const [manifestURL, setManifestURL] = useState('')
  const [updateToken, setUpdateToken] = useState('')
  const [savingChannel, setSavingChannel] = useState(false)
  const [hub, setHub] = useState<CompanyHubStatus | null>(null)
  const [hubURL, setHubURL] = useState('')
  const [hubOrg, setHubOrg] = useState('')
  const [hubToken, setHubToken] = useState('')
  const [hubEnabled, setHubEnabled] = useState(false)
  const [hubBusy, setHubBusy] = useState(false)
  // Punto 75: qué botones de conexión se ven en el riel del chat.
  const railPrefs = useConnRailPrefs()
  const [hubMessage, setHubMessage] = useState<PanelMessage>(null)
  const [gitHub, setGitHub] = useState<GitHubStatus | null>(null)
  const [gitHubBusy, setGitHubBusy] = useState(false)
  const [mcp, setMcp] = useState<MCPStatus | null>(null)
  const [mcpBusy, setMcpBusy] = useState(false)
  const [computerUse, setComputerUse] = useState(false)
  const [computerUseBusy, setComputerUseBusy] = useState(false)
  // R82: el toggle de «Control del ordenador» era el único sin feedback si el
  // bridge fallaba — el switch rebotaba en silencio.
  const [computerUseMessage, setComputerUseMessage] = useState<PanelMessage>(null)
  // El asiento local es siempre administrador (app monousuario): las
  // constantes dejan de ser estado porque ya no hay modo usuario que
  // alternar — el interruptor se retiró con la política de «herramientas
  // siempre disponibles».
  const adminEnabled = true
  const adminRoleReady = true
  const [adminShowToks, setAdminShowToks] = useState(() => readAdminPrefs().showToksIndicator)
  const [adminShowChatLogs, setAdminShowChatLogs] = useState(() => readAdminPrefs().showChatLogs)
  const [tallerRulesOpen, setTallerRulesOpen] = useState(false)
  const [tallerRules, setTallerRules] = useState<{ title: string; markdown: string; note: string } | null>(null)
  const [tallerRulesBusy, setTallerRulesBusy] = useState(false)

  useEffect(() => {
    bridge()?.GetUpdateStatus().then(setUpdateStatus).catch(() => undefined)
    bridge()?.GetUpdateChannel?.().then((ch) => {
      if (ch?.manifest_url) setManifestURL(ch.manifest_url)
      if (ch?.token) setUpdateToken(ch.token)
    }).catch(() => undefined)
    bridge()?.GetCompanyHubStatus?.().then((status) => {
      if (!status) return
      setHub(status)
      setHubURL(status.base_url || '')
      setHubOrg(status.org_id || '')
      setHubEnabled(Boolean(status.enabled))
    }).catch(() => undefined)
    bridge()?.GetGitHubStatus?.().then((status) => { if (status) setGitHub(status) }).catch(() => undefined)
    bridge()?.GetMCPStatus?.().then((status) => { if (status) setMcp(status) }).catch(() => undefined)
    bridge()?.GetComputerUseEnabled?.().then((on) => setComputerUse(Boolean(on))).catch(() => undefined)
    const refreshAdminPrefs = () => {
      const prefs = readAdminPrefs()
      setAdminShowToks(prefs.showToksIndicator)
      setAdminShowChatLogs(prefs.showChatLogs)
    }
    window.addEventListener('estarus-admin-prefs', refreshAdminPrefs)
    const cancel = runtimeBridge()?.EventsOn?.('app:update', (payload) => {
      if (typeof payload.percent === 'number') setUpdateProgress(payload.percent)
    })
    return () => {
      window.removeEventListener('estarus-admin-prefs', refreshAdminPrefs)
      if (typeof cancel === 'function') cancel()
    }
  }, [])

  useEffect(() => setTab(initialTab), [initialTab])

  useEffect(() => {
    if (adminRoleReady && !adminEnabled && tab === 'admin') setTab('privacy')
  }, [adminRoleReady, adminEnabled, tab])

  const checkUpdates = async () => {
    setChecking(true)
    setUpdateMessage(null)
    try {
      const status = await bridge()?.CheckForUpdates()
      if (status) setUpdateStatus(status)
    } catch (reason) {
      setUpdateMessage({ text: String(reason), kind: 'error' })
    } finally {
      setChecking(false)
    }
  }

  const [installDispatched, setInstallDispatched] = useState(false)

  const installUpdate = async () => {
    setInstalling(true)
    setUpdateProgress(0)
    setUpdateMessage(null)
    setInstallDispatched(false)
    try {
      await bridge()?.DownloadAndInstallUpdate()
      // R71: si el bridge respondió sin excepción, el instalador ya está en
      // marcha y la app va a cerrar sola en 900 ms. Aun así no dejamos que
      // la pantalla crea que nada pasó: queda el «Reiniciar ahora» a mano
      // para el caso de que el cierre no llegue (UAC, ventana escondida).
      setInstallDispatched(true)
      setUpdateMessage({ text: 'Instalador lanzado. Estarus se cerrará solo; si no, usa «Reiniciar ahora».', kind: 'ok' })
    } catch (reason) {
      setUpdateMessage({ text: formatUserError(reason), kind: 'error' })
    } finally {
      // R71: cualquier salida del await (éxito, error, cancelación) baja el
      // spinner — antes solo lo hacía el catch y un éxito con cierre lento
      // dejaba el botón en «Descargando %» para siempre.
      setInstalling(false)
    }
  }

  const cancelUpdateDownload = async () => {
    try {
      const cancelled = await bridge()?.CancelUpdateDownload?.()
      setUpdateMessage(cancelled
        ? { text: 'Descarga cancelada. Puedes volver a intentarlo.', kind: 'ok' }
        : { text: 'Ya no quedaba descarga que cancelar.', kind: 'ok' })
    } catch (reason) {
      setUpdateMessage({ text: formatUserError(reason), kind: 'error' })
    } finally {
      setInstalling(false)
    }
  }

  const restartEstarus = async () => {
    try {
      await bridge()?.RestartEstarus?.()
    } catch {
      /* si el cierre no llega, no hay más que hacer desde la UI */
    }
  }

  const renderProfile = () => (
    <>
      <div className="settings-section-heading">
        <span>Entorno local</span><h2>Perfil</h2>
        <p>Tu identidad en Estarus: nombre visible, foto y color del avatar.</p>
      </div>
      <ProfileEditor onChange={onProfileChange} />
      <InstructionsSkillsPanel />
    </>
  )

  const renderAppearance = () => (
    <div className="set-groups">
      <section className="set-group">
        <h3>Vista</h3>
        <SettingRow title="Interfaz" hint="Glance da más lienzo al chat; Clásica usa barra lateral.">
          <Segmented
            label="Interfaz de Estarus"
            value={shellLayout}
            options={shellLayoutOptions.map((option) => ({ id: option.id, label: option.label, tip: option.description }))}
            onChange={(next) => onShellLayoutChange?.(next)}
          />
        </SettingRow>
        <SettingRow title="Fondo de cristal" hint="Vidrio translúcido. Se aplica al reiniciar; el escritorio se ve en Windows 11.">
          <Switch label="Fondo de cristal" on={windowGlass} onChange={(next) => onWindowGlassChange?.(next)} />
        </SettingRow>
        <SettingRow
          title="Efecto líquido"
          hint={shellLayout === 'glance' ? 'Vidrio esmerilado con brillos en la pastilla y los menús.' : 'Disponible solo con la interfaz Glance.'}
          off={shellLayout !== 'glance'}
        >
          <Switch label="Efecto líquido" on={liquidGlass} off={shellLayout !== 'glance'} onChange={(next) => onLiquidGlassChange?.(next)} />
        </SettingRow>
        <SettingRow title="Pastilla arrastrable" hint="Mueve la pastilla y acóplala a un borde." off={shellLayout !== 'glance'}>
          <Switch label="Pastilla arrastrable" on={glanceDockDrag} off={shellLayout !== 'glance'} onChange={(next) => onGlanceDockDragChange?.(next)} />
        </SettingRow>
        <SettingRow title="Solo iconos" hint="Los botones se quedan con el dibujo y el nombre sale al pasar el puntero.">
          <Switch label="Solo iconos" on={iconLabels} onChange={(next) => onIconLabelsChange?.(next)} />
        </SettingRow>
      </section>

      <section className="set-group">
        <h3>Tamaño</h3>
        <SettingRow title="Texto" hint="Se aplica al instante y se recuerda.">
          <Segmented
            label="Tamaño del texto"
            value={textSize}
            options={sizeOptions.map((option) => ({ id: option.id, label: option.label, tip: option.description }))}
            onChange={onTextSizeChange}
          />
        </SettingRow>
        <SettingRow title="Escala de la interfaz">
          <Segmented
            label="Escala de interfaz"
            value={uiScale}
            options={uiScaleOptions.map((option) => ({ id: option.id, label: option.label, tip: option.description }))}
            onChange={onUiScaleChange}
          />
        </SettingRow>
        <SettingRow title="Esquinas">
          <Segmented
            label="Radio de esquinas"
            value={radiusScale}
            options={radiusOptions.map((option) => ({ id: option.id, label: option.label, tip: option.description }))}
            onChange={onRadiusScaleChange}
          />
        </SettingRow>
        <SettingRow title="Volver a lo normal" hint="Texto cómodo, escala normal y esquinas equilibradas.">
          <button
            type="button"
            className="set-plain-button"
            onClick={() => {
              onTextSizeChange('comfortable')
              onUiScaleChange('1')
              onRadiusScaleChange('12')
            }}
          >
            <RotateCcw size={14} /> Restablecer
          </button>
        </SettingRow>
      </section>

      <section className="set-group">
        <h3>Color</h3>
        <div className="set-themes" role="radiogroup" aria-label="Tema visual">
          {themeOptions.map((option) => (
            <button
              key={option.id}
              type="button"
              role="radio"
              aria-checked={theme === option.id}
              title={option.description}
              className={`set-theme theme-${option.id}${theme === option.id ? ' selected' : ''}`}
              onClick={() => onThemeChange(option.id)}
            >
              <span className="theme-swatch" aria-hidden="true" />
              <span>{option.label}</span>
            </button>
          ))}
        </div>
      </section>

      <section className="set-group">
        <h3>Chat</h3>
        <SettingRow title="Fuente del chat" hint="Minecraft solo cambia el chat de la IA, no el resto.">
          <Segmented
            label="Fuente del chat"
            value={chatFont}
            options={chatFontOptions.map((option) => ({ id: option.id, label: option.label, tip: option.description }))}
            onChange={(next) => onChatFontChange?.(next)}
          />
        </SettingRow>
      </section>
    </div>
  )

  const saveChannel = async () => {
    setSavingChannel(true)
    setUpdateMessage(null)
    try {
      const status = await bridge()?.SetUpdateChannel?.(manifestURL.trim(), updateToken.trim())
      if (status) setUpdateStatus(status)
      setUpdateMessage({ text: 'Canal guardado.', kind: 'ok' })
    } catch (reason) {
      setUpdateMessage({ text: String(reason), kind: 'error' })
    } finally {
      setSavingChannel(false)
    }
  }

  /* v0.1.88: el conmutador Estable/Experimental. El valor seleccionado sale del
     nombre del canal que reporta el backend, así el UI no duplica las URLs.
     Conmutar consulta el canal nuevo al momento; si el feed nuevo no trae nada
     todavía (canal experimental vacío) el status simplemente dice «actualizado»
     en esa línea y el usuario ya puede probar versiones. */
  const presetFromChannel = (channel?: string): 'estable' | 'experimental' | '' =>
    channel === 'Estable' ? 'estable' : channel === 'Experimental' ? 'experimental' : ''
  const channelPreset = presetFromChannel(updateStatus?.channel)

  const switchChannel = async (name: 'estable' | 'experimental') => {
    if (name === channelPreset) return
    setSwitchingChannel(true)
    setUpdateMessage(null)
    try {
      const status = await bridge()?.SetUpdateChannelPreset?.(name)
      if (status) {
        setUpdateStatus(status)
        if (status.channel && presetFromChannel(status.channel) !== name) {
          // El backend no quedó en el canal pedido: se lo decimos, no lo fingimos.
          setUpdateMessage({ text: 'El canal no cambió; revisa la URL del manifest.', kind: 'error' })
        } else {
          setUpdateMessage({ text: name === 'experimental'
            ? 'Ahora en canal experimental: puede tocar «Buscar actualizaciones».'
            : 'Vuelta al canal estable.', kind: 'ok' })
        }
      }
    } catch (reason) {
      setUpdateMessage({ text: formatUserError(reason), kind: 'error' })
    } finally {
      setSwitchingChannel(false)
    }
  }

  const refreshGitHub = async () => {
    setGitHubBusy(true)
    try {
      const status = await bridge()?.GetGitHubStatus?.()
      if (status) setGitHub(status)
    } finally {
      setGitHubBusy(false)
    }
  }

  const renderConnections = () => (
    <div className="set-groups">
      <section className="set-group">
        <h3>Estarus</h3>
        <div className="version-card">
          <span className="version-card-icon"><PackageCheck size={24} /></span>
          <div><span>Estarus</span><strong>v{updateStatus?.current_version || APP_VERSION}</strong><small>{updateStatus?.distribution || 'Comprobando distribución…'}</small></div>
          <span className="closed-channel"><i /> {updateStatus?.channel || 'Pruebas cerradas'}</span>
        </div>
        {/* v0.1.88: conmutador de canal. «Estable» son las versiones recomendadas;
            «Experimental» las del equipo en prueba. Cambiar de uno a otro deja el
            resto igual: al elegir «Estable» aparece el botón de instalar aunque
            haya que bajar de número (volver a estable es un clic). */}
        <SettingRow title="Canal de versiones" hint={switchingChannel ? 'Consultando el canal nuevo…' : 'Estable: solo versiones recomendadas. Experimental: versiones en prueba.'}>
          <Segmented
            label="Canal de versiones"
            value={channelPreset === 'experimental' ? 'experimental' : 'estable'}
            options={[
              { id: 'estable' as const, label: 'Estable', tip: 'AntonioLites/Estarus-releases: versiones recomendadas.' },
              { id: 'experimental' as const, label: 'Experimental', tip: 'AntonioLites/Estarus-releases-experimental: versiones en prueba.' },
            ]}
            onChange={(next) => void switchChannel(next)}
          />
        </SettingRow>
        <SettingRow title="Actualizaciones" hint={updateStatus?.message || 'Recibe versiones nuevas sin perder proyectos ni datos.'}>
          {updateStatus?.available ? (
            <span className="update-actions">
              <button className="install-update-button" onClick={installUpdate} disabled={installing}>
                <Download size={15} />{installing ? `Descargando ${updateProgress}%` : `Instalar ${updateStatus.latest_version}`}
              </button>
              {installing && (
                <button type="button" className="set-plain-button" onClick={() => void cancelUpdateDownload()}>
                  Cancelar
                </button>
              )}
            </span>
          ) : (
            <button className="set-plain-button" onClick={checkUpdates} disabled={checking}>
              <RefreshCw className={checking ? 'spin' : ''} size={14} />{checking ? 'Comprobando…' : 'Buscar actualizaciones'}
            </button>
          )}
          {/* R71: si el instalador quedó lanzado y la app no cerró sola
              (UAC, ventana escondida), esta es la salida explícita. */}
          {installDispatched && (
            <button type="button" className="set-plain-button" onClick={() => void restartEstarus()}>
              Reiniciar ahora
            </button>
          )}
        </SettingRow>
        {installing && <div className="app-update-progress"><span style={{ width: `${updateProgress}%` }} /></div>}
        {updateStatus?.notes && <p className="release-notes">{updateStatus.notes}</p>}
        {updateMessage && <p className={panelMessageClass(updateMessage)}>{updateMessage.text}</p>}
        <p className="set-note">Tus datos sobreviven a las actualizaciones: el instalador no toca proyectos, favoritos, notas, vídeos ni modelos.</p>
      </section>

      <section className="set-group">
        <h3>Cuentas y conexiones</h3>
        <SettingRow
          title="GitHub"
          hint={gitHub?.connected
            ? `En uso: ${gitHub.login}${gitHub.name ? ` (${gitHub.name})` : ''}. Puedes tener varias cuentas.`
            : 'Sin conectar. Se reutiliza la credencial que ya tienes en git.'}
        >
          <div className="set-row-actions">
            <button className="set-plain-button" type="button" disabled={gitHubBusy} onClick={() => void refreshGitHub()}>Estado</button>
            <button className="set-plain-button" type="button" onClick={() => onOpenConnections?.('github')}>Gestionar cuentas</button>
          </div>
        </SettingRow>
        <SettingRow
          title="Máquinas SSH"
          hint="Tus equipos por Tailscale y si la IA puede trabajar en cada uno."
        >
          <div className="set-row-actions">
            <button className="set-plain-button" type="button" onClick={() => onOpenConnections?.('spark')}>Gestionar equipos</button>
          </div>
        </SettingRow>
        {/* Punto 75: los botones del riel del chat se pueden ocultar uno a uno;
            las páginas canónicas de Conexiones siguen siempre en el sidebar. */}
        <SettingRow
          title="Botones de conexión en el chat"
          hint="Muestra u oculta en el riel de la caja de escritura los accesos rápidos a Spark SSH y GitHub."
        >
          <div className="set-row-actions">
            <Switch label="Spark SSH" on={railPrefs.spark} onChange={(next) => writeConnRailPrefs({ ...railPrefs, spark: next })} />
            <Switch label="GitHub" on={railPrefs.github} onChange={(next) => writeConnRailPrefs({ ...railPrefs, github: next })} />
          </div>
        </SettingRow>
        <p className="set-note">Cuentas, equipos y permisos de la IA se manejan en Conexiones; aquí no hace falta escribir ninguna clave.</p>
        <Advanced title="Canal de descargas y Hub de empresa (prototipo, solo administración)">
          <label className="settings-field">
            Dirección del canal (URL)
            <input value={manifestURL} onChange={(e) => setManifestURL(e.target.value)} placeholder="https://…/manifest.json" />
          </label>
          <label className="settings-field">
            Clave del canal (opcional)
            <input value={updateToken} onChange={(e) => setUpdateToken(e.target.value)} placeholder="ghp_…" type="password" autoComplete="off" />
          </label>
          <div className="set-row-actions">
            <button className="set-plain-button" type="button" onClick={() => void saveChannel()} disabled={savingChannel || !manifestURL.trim()}>
              {savingChannel ? 'Guardando…' : 'Guardar canal'}
            </button>
          </div>
          {adminEnabled ? (
            <>
              <label className="settings-field">
                URL del Hub (http o https)
            <input value={hubURL} onChange={(e) => setHubURL(e.target.value)} placeholder="http://192.168.1.10:39300" />
          </label>
          <label className="settings-field">
            ID de organización
            <input value={hubOrg} onChange={(e) => setHubOrg(e.target.value)} placeholder="org-…" />
          </label>
          <label className="settings-field">
            Clave del Hub (opcional)
            <input value={hubToken} onChange={(e) => setHubToken(e.target.value)} type="password" autoComplete="off" />
          </label>
          <SettingRow title="Hub activo en este equipo" hint={hub?.message || 'Comparte los chats marcados «en grupo» entre el equipo.'}>
            <Switch label="Activar Hub en este equipo" on={hubEnabled} onChange={setHubEnabled} />
          </SettingRow>
          <div className="set-row-actions">
            <button
              className="set-plain-button"
              type="button"
              disabled={hubBusy}
              onClick={() => {
                setHubBusy(true)
                setHubMessage(null)
                void bridge()?.SetCompanyHubConfig?.(hubURL.trim(), hubOrg.trim(), hubToken.trim(), hubEnabled)
                  .then((status) => { setHub(status); setHubMessage({ text: status.message || 'Guardado.', kind: 'ok' }) })
                  .catch((reason) => setHubMessage({ text: String(reason), kind: 'error' }))
                  .finally(() => setHubBusy(false))
              }}
            >
              Guardar Hub
            </button>
            <button
              className="set-plain-button"
              type="button"
              disabled={hubBusy || !hubEnabled}
              onClick={() => {
                setHubBusy(true)
                setHubMessage(null)
                void bridge()?.SyncCompanyHub?.()
                  .then((status) => { setHub(status); setHubMessage({ text: status.message || 'Sincronizado.', kind: 'ok' }) })
                  .catch((reason) => setHubMessage({ text: String(reason), kind: 'error' }))
                  .finally(() => setHubBusy(false))
              }}
            >
              Probar sincronización
            </button>
          </div>
          {hubMessage && <p className={panelMessageClass(hubMessage)}>{hubMessage.text}</p>}
          {hub?.last_sync_at && <p className="release-notes">Última sincronización: {hub.last_sync_at}</p>}
          {hub?.device_id && <p className="release-notes">Identidad del equipo en el Hub: {hub.device_id}</p>}
            </>
          ) : null}
        </Advanced>
      </section>
    </div>
  )

  const renderExternalTools = () => (
    <div className="set-groups">
      <section className="set-group">
        <h3>Otras aplicaciones (MCP)</h3>
        <SettingRow title="Permitir herramientas MCP" hint={mcp?.message || 'Herramientas de otras apps. Desactivado por defecto.'}>
          <Switch
            label="Permitir herramientas MCP en el agente"
            on={Boolean(mcp?.enabled)}
            off={mcpBusy}
            onChange={(next) => {
              setMcpBusy(true)
              void bridge()?.SetMCPEnabled?.(next)
                .then((status) => setMcp(status))
                .catch(() => undefined)
                .finally(() => setMcpBusy(false))
            }}
          />
        </SettingRow>
        <Advanced title="Archivos y servidores MCP">
          {mcp?.config_path && <p className="release-notes">Archivo: {mcp.config_path}</p>}
          {mcp?.servers?.length ? <p className="release-notes">Servidores: {mcp.servers.join(', ')} · {mcp.tool_count} herramientas</p> : null}
          <div className="set-row-actions">
            <button className="set-plain-button" type="button" onClick={() => void bridge()?.OpenMCPConfig?.()}>
              Abrir archivo de configuración
            </button>
          </div>
        </Advanced>
      </section>
    </div>
  )

  const renderPrivacy = () => (
    <div className="set-groups">
      <section className="set-group">
        <h3>Permisos</h3>
        <p className="set-note">
          Estarus es tu aplicación de escritorio: todas las herramientas, motores locales y secciones
          están siempre disponibles en este equipo. Quien controla el acceso a la IA de Estarus
          Control son tus claves de acceso, no los permisos locales.
        </p>
        <SettingRow
          title="Control del ordenador"
          hint={computerUse
            ? 'La IA maneja pantalla, ratón y teclado sin preguntar en cada acción.'
            : 'Las herramientas de pantalla, ratón y teclado no existen para la IA.'}
        >
          <Switch
            label="Control del ordenador"
            on={computerUse}
            off={computerUseBusy}
            onChange={(next) => {
              setComputerUseBusy(true)
              void bridge()?.SetComputerUseEnabled?.(next)
                .then(() => {
                  setComputerUse(next)
                  // R82: el vecino (modo administrador) avisa en ambos casos;
                  // este toggle era el único sin feedback en el catch.
                  setComputerUseMessage({ text: next ? 'Control del ordenador activado.' : 'Control del ordenador desactivado.', kind: 'ok' })
                })
                .catch((reason) => setComputerUseMessage({ text: formatUserError(reason), kind: 'error' }))
                .finally(() => setComputerUseBusy(false))
            }}
          />
        </SettingRow>
        {computerUseMessage && <p className={panelMessageClass(computerUseMessage)}>{computerUseMessage.text}</p>}
      </section>

      <section className="set-group">
        <h3>Tus datos</h3>
        <p className="set-note">Estarus trabaja con datos locales y guarda sus bibliotecas en el perfil de Windows. Desinstalar el programa no borra ese contenido.</p>
        <Advanced title="Sandbox de terminal">
          <SandboxPanel />
        </Advanced>
        <Advanced title="Ganchos (hooks)">
          <HooksPanel />
        </Advanced>
      </section>
    </div>
  )

  const renderAdmin = () => (
    <div className="set-groups">
      <section className="set-group">
        <h3>Experimental</h3>
        <p className="set-note">Solo se ve con el modo administrador activado.</p>
        <SettingRow title="Velocidad de escritura" hint="Tokens por segundo junto al selector de modelo.">
          <Switch
            label="Velocidad de escritura de la IA"
            on={adminShowToks}
            onChange={(next) => {
              setAdminShowToks(next)
              setShowToksIndicator(next)
            }}
          />
        </SettingRow>
        <SettingRow title="Logs de chats" hint="Pestaña con las acciones de cada chat y sus duraciones.">
          <Switch
            label="Logs de chats"
            on={adminShowChatLogs}
            onChange={(next) => {
              setAdminShowChatLogs(next)
              setShowChatLogsPref(next)
            }}
          />
        </SettingRow>
        <Advanced title="Reglas de Taller (solo lectura)">
          <div className="set-row-actions">
            <button
              className="set-plain-button"
              type="button"
              disabled={tallerRulesBusy}
              onClick={() => {
                if (tallerRulesOpen) {
                  setTallerRulesOpen(false)
                  return
                }
                setTallerRulesOpen(true)
                if (tallerRules?.markdown) return
                setTallerRulesBusy(true)
                void bridge()?.GetTallerRules?.()
                  .then((got) => {
                    setTallerRules({
                      title: got?.title || 'Reglas de Taller',
                      markdown: got?.markdown || 'No se pudieron cargar las reglas.',
                      note: got?.note || '',
                    })
                  })
                  .catch((reason) => {
                    setTallerRules({ title: 'Reglas de Taller', markdown: String(reason), note: '' })
                  })
                  .finally(() => setTallerRulesBusy(false))
              }}
            >
              {tallerRulesOpen ? 'Ocultar reglas' : 'Ver reglas'}
            </button>
          </div>
          {tallerRulesOpen ? (
            <>
              {tallerRules?.note ? <p className="release-notes">{tallerRules.note}</p> : null}
              <pre className="taller-rules-pre">{tallerRulesBusy ? 'Cargando…' : (tallerRules?.markdown || 'Cargando…')}</pre>
            </>
          ) : null}
        </Advanced>
      </section>
    </div>
  )

  const visibleTabs = adminRoleReady && adminEnabled
    ? [...tabs, { id: 'admin' as SettingsTab, label: 'Administrador', detail: 'Solo administración', icon: SlidersHorizontal }]
    : tabs
  const activeTab = visibleTabs.find((item) => item.id === tab) || visibleTabs[0]
  const ActiveIcon = activeTab.icon

  return (
    <div className="settings-view">
      <header className="settings-top">
        <div className="settings-top-id">
          <span className="settings-top-icon"><Settings size={21} /></span>
          <div>
            <h1>Ajustes</h1>
            <p>Personaliza Estarus en este equipo.</p>
          </div>
        </div>
        <span className={`settings-mode-pill ${adminEnabled ? 'on' : ''}`} title={adminEnabled ? 'Todas las herramientas y secciones disponibles' : 'Solo chat: las herramientas quedan ocultas'}>
          {adminEnabled ? 'Administrador' : 'Modo básico'}
        </span>
      </header>

      <nav className="settings-tabs" aria-label="Secciones de ajustes">
        {visibleTabs.map((item) => {
          const Icon = item.icon
          return (
            <button key={item.id} className={tab === item.id ? 'active' : ''} onClick={() => setTab(item.id)}>
              <Icon size={15} />
              <span>{item.label}</span>
            </button>
          )
        })}
      </nav>

      <section className="settings-panel">
        <div className="settings-panel-head">
          <span className="settings-panel-tile"><ActiveIcon size={18} /></span>
          <div>
            <strong>{activeTab.label}</strong>
            <small>{activeTab.detail}</small>
          </div>
        </div>
        <div className="settings-panel-body">
          {/* Secciones montadas y ocultas (no desmontadas): cambiar de pestaña
              no derriba el subárbol ni recrea las capas de blur del modo cristal
              — era la causa del parpadeo al alternar secciones. */}
          <div hidden={tab !== 'profile'}>{renderProfile()}</div>
          <div hidden={tab !== 'appearance'}>{renderAppearance()}</div>
          <div hidden={tab !== 'automations'}>
            <div className="settings-automations-embed"><AutomationsView /></div>
          </div>
          <div hidden={tab !== 'tools'}>
            <PluginsView />
            {renderExternalTools()}
          </div>
          <div hidden={tab !== 'connections'}>{renderConnections()}</div>
          <div hidden={tab !== 'privacy'}>{renderPrivacy()}</div>
          {adminEnabled && <div hidden={tab !== 'admin'}>{renderAdmin()}</div>}
        </div>
      </section>
    </div>
  )
}
