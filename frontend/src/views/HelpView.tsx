import { useEffect, useMemo, useState } from 'react'
import { BookOpen, ChevronRight, Map as MapIcon, Rocket, Search, Terminal } from 'lucide-react'
import { appBridge } from '../core/bridge'
import '../styles/help-view.css'

export type CommandInfo = {
  name: string
  builtin: boolean
  usage: string
  description: string
  source?: string
}

type HelpBridge = {
  ListCommands?: () => Promise<CommandInfo[]>
}

function bridge(): HelpBridge | undefined {
  return appBridge<HelpBridge>()
}

// Ayuda — la guía para gente normal de Estarus. Los cuatro pasos de arriba son
// el orden real en que se usa la aplicación; el mapa de abajo se mantiene a
// mano también en el comando empaquetado /guia (commands/guia.md).

const FIRST_STEPS = [
  { title: 'Elige dónde trabajará la IA', text: 'El chip del modelo, en el chat, elige el motor (local o LM Studio) y la conexión (Spark o Centralita). Justo al lado, el modo «Taller» hace que la IA ejecute la tarea con herramientas; para eso necesitas elegir antes una carpeta de trabajo con el chip «Elegir carpeta».' },
  { title: 'Decide cuánta libertad le das', text: 'El botón (+) de la barra de escribir tiene tres niveles: «Solicitar aprobación» (la IA pregunta antes de cada acción), «Aprobar por mí» y «Acceso completo». Si dudas, empieza pidiendo aprobación.' },
  { title: 'Encárgale el trabajo', text: 'Describe lo que necesitas en la caja del chat y pulsa Entrar. «/» abre la lista de comandos y «/help» reabre esta guía. En modo Taller la IA trabaja sola, sin preguntar «¿continúo?» a cada paso.' },
  { title: 'Tus datos viven en tu equipo', text: 'Chats, proyectos, notas y ajustes se guardan en tu carpeta de usuario de Windows (%APPDATA%\\Estarus). Cerrar el programa o actualizarlo no los borra.' },
]

// Mapa curado de dónde está cada activador, agrupado por temas para poder
// leerlo del tirón. Fuente única: esta lista y el comando /guia. En pantalla
// ancha los grupos se reparten en columnas (grid auto-ajustable).
const WHERE_EVERYTHING_IS = [
  { group: 'El chat', where: 'Chat (Nuevo) — modo Chat | Taller', action: 'Botones de modo sobre la barra de escribir; el modo Taller es la IA trabajando con herramientas (necesita carpeta de trabajo).' },
  { group: 'El chat', where: 'Carpeta de trabajo', action: 'Chip «Elegir carpeta» junto a la barra de escribir (modo Taller).' },
  { group: 'El chat', where: 'Permisos / aprobación', action: 'Adjuntar (+) → «Solicitar aprobación», «Aprobar por mí», «Acceso completo».' },
  { group: 'El chat', where: 'Modelo y tipo de conexión', action: 'Chip del modelo en el chat → elegir Spark/Centralita, el tipo de conexión y el motor local o LM Studio.' },
  { group: 'El chat', where: 'Pensamiento / modo plan', action: 'Chips de la barra de escribir: el cerebro muestra u oculta el razonamiento de la IA; la lista activa el modo plan (la IA propone un plan y espera tu aprobación).' },
  { group: 'El chat', where: 'Voz', action: 'Botón del micrófono en la barra de escribir: graba tu voz y la convierte en texto con Whisper local (sin nube). La primera vez prepara el modelo (~148 MB).' },
  { group: 'Conexiones y equipos', where: 'Conexión de otro equipo / Spark', action: 'Centralita → Estado → «Conectar un Spark» y «Cuentas Spark (claves de acceso)»; también en el centro de modelos (dirección + clave).' },
  { group: 'Conexiones y equipos', where: 'Máquinas SSH y permisos de la IA', action: 'Botón a la izquierda de la caja del chat → Spark: cada equipo tiene su interruptor «IA» para que trabaje allí como en su propio ordenador.' },
  { group: 'Conexiones y equipos', where: 'Taller remoto (trabajar dentro de otra máquina)', action: 'Con un equipo SSH conectado, pulsa el chip SSH en la barra de escribir: el chat pasa a trabajar dentro de ese equipo (sus carpetas y su git sustituyen a los locales en «Archivos» y «Cambios»). «Taller aquí», desde el explorador, cambia la carpeta. El chip vuelve a dejar el chat en tu PC cuando quieras.' },
  { group: 'Automatizaciones', where: 'Planificar un bot (automatización)', action: 'Ajustes → Automatizaciones → «Nueva automatización» → tipo Bot con IA; «Ejecutar ahora» lo prueba al momento.' },
  { group: 'Automatizaciones', where: 'Automatismos por eventos (hooks)', action: 'Ajustes → Privacidad → panel «Automatismos por eventos» (activar + abrir hooks.json).' },
  { group: 'Tu trabajo', where: 'Biblioteca / Constelación', action: 'Navegación → «Biblioteca»: mapa estelar con las notas como estrellas. El botón «Vista clásica» (arriba) devuelve la interfaz de siempre; «Constelación» vuelve al mapa.' },
  { group: 'Tu trabajo', where: 'Proyectos + GitHub', action: 'Navegación → «Proyectos»; las cuentas de GitHub en Herramientas → «GitHub» o Ajustes → Conexiones → «Gestionar cuentas».' },
  { group: 'Ajustes y extras', where: 'Instrucciones del usuario para la IA', action: 'Ajustes → Perfil → «Instrucciones para la IA».' },
  { group: 'Ajustes y extras', where: 'Habilidades (skills)', action: 'Ajustes → Perfil → «Skills disponibles».' },
  { group: 'Ajustes y extras', where: 'Herramientas (catálogo)', action: 'Navegación → «Herramientas»: Mapa comercial, Estudio de vídeo, Mesa de Pruebas, Empleo, Uso, Centralita.' },
  { group: 'Ajustes y extras', where: 'Actualizaciones / Hub / MCP', action: 'Ajustes → Conexiones.' },
  { group: 'Ajustes y extras', where: 'Plugins / marketplaces', action: 'Ajustes → Herramientas → Plugins: lista de instalados con activar/apagar, añadir una tienda por dirección e instalar desde catálogo.' },
]

const QUICK_TRICKS = [
  { title: 'Comandos', text: 'Escribe «/» en el chat para ver la lista, o «/help» para la ayuda local. «/new» arranca una conversación nueva.' },
  { title: 'Comandos custom', text: 'Archivos .md en la carpeta de comandos de Estarus: su contenido se envía a la IA, y «$ARGUMENTS» representa lo que escribas después del comando.' },
  { title: 'Esta ayuda, en dos sitios', text: 'Está en la navegación (barra lateral y pastilla Glance) y se abre con «/help» sin salir del chat.' },
]

// Ayuda — la zona informativa de Estarus: guía de arranque, mapa de la
// interfaz y lista completa de comandos. En pantalla ancha cada banda reparte
// su contenido en columnas (CSS auto-fit) para aprovechar todo el ancho.
export default function HelpView({ onNavigate }: { onNavigate?: (page: string) => void }) {
  const [commands, setCommands] = useState<CommandInfo[]>([])
  const [query, setQuery] = useState('')

  useEffect(() => {
    void bridge()?.ListCommands?.()
      .then((items) => setCommands(items || []))
      .catch(() => setCommands([]))
  }, [])

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase()
    if (!q) return commands
    return commands.filter((cmd) =>
      cmd.name.toLowerCase().includes(q) || cmd.description.toLowerCase().includes(q))
  }, [commands, query])

  const groups = useMemo(() => {
    const order: string[] = []
    const byGroup = new Map<string, typeof WHERE_EVERYTHING_IS>()
    for (const item of WHERE_EVERYTHING_IS) {
      if (!byGroup.has(item.group)) { byGroup.set(item.group, []); order.push(item.group) }
      byGroup.get(item.group)!.push(item)
    }
    return order.map((name) => ({ name, items: byGroup.get(name)! }))
  }, [])

  return (
    <div className="help-view">
      <div className="settings-section-heading">
        <span>Guía</span><h2>Ayuda de Estarus</h2>
        <p>Cuatro pasos para empezar, el mapa de cada botón y la lista completa de comandos.</p>
      </div>

      <div className="help-section">
        <div className="help-section-title"><Rocket size={16} /> Para empezar</div>
        <ol className="help-steps">
          {FIRST_STEPS.map((step, index) => (
            <li key={step.title}>
              <b>{index + 1}</b>
              <div>
                <strong>{step.title}</strong>
                <small>{step.text}</small>
              </div>
            </li>
          ))}
        </ol>
      </div>

      <div className="help-section">
        <div className="help-section-title"><MapIcon size={16} /> Dónde está cada cosa</div>
        <p className="help-note">Cada fila dice dónde encontrar una función. Si una sección no aparece, revisa la cuenta/permisos del asiento.</p>
        <div className="help-map-groups">
          {groups.map((group) => (
            <div className="help-map-group" key={group.name}>
              <h4>{group.name}</h4>
              <ul className="help-map-list">
                {group.items.map((item) => (
                  <li key={`${group.name}|${item.where}`}>
                    <strong>{item.where}</strong>
                    <small>{item.action}</small>
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      </div>

      <div className="help-split">
        <div className="help-section">
          <div className="help-section-title"><Terminal size={16} /> Comandos disponibles</div>
          <label className="help-search">
            <Search size={15} />
            <input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Filtrar comandos…" />
          </label>
          {filtered.length === 0
            ? <p className="help-status">{commands.length === 0 ? 'Cargando comandos…' : 'Ningún comando coincide con tu búsqueda.'}</p>
            : (
              <ul className="help-command-list">
                {filtered.map((cmd) => (
                  <li key={`${cmd.builtin ? 'b' : 'c'}-${cmd.name}`}>
                    <code>/{cmd.name}</code>
                    <div>
                      <strong>{cmd.usage}</strong>
                      <small>{cmd.description}{cmd.source ? ` · Fuente: ${cmd.source}` : ' · Comando interno'}</small>
                    </div>
                  </li>
                ))}
              </ul>
            )}
        </div>

        <div className="help-section">
          <div className="help-section-title"><BookOpen size={16} /> Trucos rápidos</div>
          <ul className="help-map-list">
            {QUICK_TRICKS.map((trick) => (
              <li key={trick.title}>
                <strong>{trick.title}</strong>
                <small>{trick.text}</small>
              </li>
            ))}
          </ul>
          <button type="button" className="help-tools-link" onClick={() => onNavigate?.('tools')}>
            Ver el catálogo de Herramientas <ChevronRight size={15} />
          </button>
        </div>
      </div>
    </div>
  )
}
