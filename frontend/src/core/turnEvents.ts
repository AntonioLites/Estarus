export type TurnEventPayload = {
  session_id?: string
  turn_id?: string
  event_id?: number | string
}

export function acceptsTurnEvent(
  payload: TurnEventPayload | undefined,
  activeSessionID: string,
  activeTurnID: string,
): boolean {
  const sessionID = String(payload?.session_id || '').trim()
  const turnID = String(payload?.turn_id || '').trim()
  if (sessionID && activeSessionID && sessionID !== activeSessionID) return false
  if (turnID && activeTurnID && turnID !== activeTurnID) return false
  // R54: sin sesión activa (chat nuevo/arranque entre carga), un evento
  // etiquetado con OTRA sesión solo vale si es el turno que esta ventana
  // arrancó — si no, los deltas del turno viejo reviven en la pantalla
  // vacía. Los eventos sin identidad siguen pasando (compat global).
  if (sessionID && !activeSessionID) {
    if (!(turnID && activeTurnID && turnID === activeTurnID)) return false
  }
  return true
}

