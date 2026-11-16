// Confirmación en dos toques pal borrado de notes (la papelera .Trash
// de Obsidian): el primer clic arma'l botón, el segundo executa. La
// lógica vive aquí, pura, pa probeala ensin React ni reloj.

/** Título de la nota que tién la arma apretada ('' si nun hay nada armau). */
export type PendingDelete = string

/**
 * Dáu lo que taba armau y el título de la nota que se toca, diz qué
 * queda armau después: si taba ya armau esi mesmo título, se desarma
 * ('' — el toque que confirma); sino, es arma el título nuevo.
 */
export function nextPendingDelete(pending: PendingDelete, title: string): PendingDelete {
  const clean = String(title ?? '').trim()
  if (!clean) return ''
  return pending === clean ? '' : clean
}

/** ¿Foi esi toque la confirmación? (taba armau'l mesmo título que se toca) */
export function isDeleteConfirmed(pending: PendingDelete, title: string): boolean {
  const clean = String(title ?? '').trim()
  return clean !== '' && pending === clean
}
