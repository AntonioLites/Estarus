import { useEffect, useState } from 'react'
import { appBridge } from './bridge'

/**
 * Doctrina de la pildora de permiso (pasada 24): cada fila de conexión tiene
 * UN solo botón de acción — Conectar/Parar (o su equivalente) — y el permiso
 * de la IA ya no es un segundo botón, es una pildora que vive en la zona de
 * estado y se lee como un dato («esta conexión la está usando la IA»). Sin
 * tunele la pildora no existe: autorizar una maquina apagada no hace nada.
 * Si el interruptor maestro de «Modificación» está apagado, la pildora se
 * atenúa (la IA solo mira) pero sigue contando la verdad del permiso.
 */
export type PermPill = {
  visible: boolean
  on: boolean
  label: string
  title: string
  muted: boolean
}

const OFF_LABEL = 'IA fuera'
const ON_LABEL = 'IA dentro'

export function permissionPill(aiAccess: boolean, connected: boolean, editsOn: boolean | null): PermPill {
  if (!connected) return { visible: false, on: aiAccess, label: '', title: '', muted: false }
  const base = aiAccess
    ? 'La IA puede usar esta conexión, como si fuera tu propio ordenador. Pulsa para retirarle el permiso.'
    : 'La IA no puede usar esta conexión todavía. Pulsa para dejársela usar.'
  return {
    visible: true,
    on: aiAccess,
    label: aiAccess ? ON_LABEL : OFF_LABEL,
    title: editsOn === false ? `El botón de «Modificación» está apagado, así que la IA solo mira. ${base}` : base,
    muted: editsOn === false,
  }
}

type EditsBridge = {
  GetEditsEnabled?: () => Promise<{ enabled?: boolean }>
}

/** Estado del interruptor maestro de «Modificación» (null = aún sin saber / puente ausente). */
export function useEditsEnabled(): boolean | null {
  const [editsOn, setEditsOn] = useState<boolean | null>(null)
  useEffect(() => {
    let alive = true
    const load = () => {
      const bridge = appBridge<EditsBridge>()
      void bridge?.GetEditsEnabled?.()
        .then((result) => { if (alive) setEditsOn(result?.enabled !== false) })
        .catch(() => { if (alive) setEditsOn(null) })
    }
    load()
    // Si el usuario juega con el boton de Modificación en el composer y vuelvía
    // a mirar las conexiones, la pildora debe estar al dia sin rehacer la venta.
    window.addEventListener('focus', load)
    return () => {
      alive = false
      window.removeEventListener('focus', load)
    }
  }, [])
  return editsOn
}
