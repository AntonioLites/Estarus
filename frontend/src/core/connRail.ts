import { useEffect, useState } from 'react'

/**
 * Preferencia local de los botones de conexión del riel del chat (punto 75):
 * Spark SSH y GitHub se pueden ocultar desde Ajustes → Conexiones sin tocar
 * las páginas canónicas — el riel solo pinta los botones que el usuario deja
 * abiertos. Es una preferencia de interfaz del propio equipo: localStorage,
 * sin puente y sin cuenta, igual que el cristal o las etiquetas de iconos.
 */
export type ConnRailKey = 'spark' | 'github'
export type ConnRailPrefs = Record<ConnRailKey, boolean>

const STORAGE_KEY = 'estarus_conn_rail'
const CHANGE_EVENT = 'estarus-conn-rail-change'

export const DEFAULT_CONN_RAIL_PREFS: ConnRailPrefs = { spark: true, github: true }

/** Los dos botones visibles por defecto; lo no reconocido vuelve a true. */
export function readConnRailPrefs(): ConnRailPrefs {
  try {
    const raw = localStorage.getItem(STORAGE_KEY)
    if (!raw) return { ...DEFAULT_CONN_RAIL_PREFS }
    const parsed = JSON.parse(raw) as Partial<ConnRailPrefs>
    return {
      spark: parsed.spark !== false,
      github: parsed.github !== false,
    }
  } catch {
    return { ...DEFAULT_CONN_RAIL_PREFS }
  }
}

/** Guarda y avisa a las vistas abiertas (el chat no hace falta recargarlo). */
export function writeConnRailPrefs(prefs: ConnRailPrefs): void {
  const next: ConnRailPrefs = { spark: prefs.spark !== false, github: prefs.github !== false }
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(next))
  } catch {
    /* sin almacenamiento: la preferencia vive solo en esta sesión */
  }
  if (typeof window !== 'undefined') {
    try {
      window.dispatchEvent(new CustomEvent(CHANGE_EVENT, { detail: next }))
    } catch {
      /* navegadores sin CustomEvent: el chat se actualiza al navegar */
    }
  }
}

/** Hook: los botones del riel según la preferencia, en vivo. */
export function useConnRailPrefs(): ConnRailPrefs {
  const [prefs, setPrefs] = useState<ConnRailPrefs>(readConnRailPrefs)
  useEffect(() => {
    const onChange = () => setPrefs(readConnRailPrefs())
    window.addEventListener(CHANGE_EVENT, onChange)
    return () => window.removeEventListener(CHANGE_EVENT, onChange)
  }, [])
  return prefs
}
