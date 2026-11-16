/**
 * Lógica pura del panel «Estarus Control» (P3a): resumen de saldo, formatos y
 * presentación del resultado de VerifyCentralitaConnection. Vive fuera del
 * componente para poder probarse con vitest sin React.
 */

export type ControlAccountLike = {
  name?: string
  email?: string
  unlimited?: boolean
  unlimited_until?: string
  tokens_used?: number
  token_budget?: number
  remaining?: number
  active?: boolean
  infer_ready?: boolean
  quota_exceeded?: boolean
  message?: string
}

export type ControlUsageSummary = {
  /** 0..100 — cuánto presupuesto se ha gastado. */
  percentUsed: number
  usedLabel: string
  budgetLabel: string
  remainingLabel: string
  /** Texto breve de estado en cristiano. */
  statusLabel: string
  /** 'ok' | 'warn' | 'danger' — para el color de la barra/píldora. */
  tone: 'ok' | 'warn' | 'danger'
  /** Caducidad visible si la cuenta es ilimitada con fecha. */
  expiryLabel: string
}

const TONE_WARN_AT = 80

export function formatControlTokens(value: number): string {
  if (!Number.isFinite(value) || value < 0) return '—'
  return Math.round(value).toLocaleString('es-ES')
}

export function controlUsageSummary(acc: ControlAccountLike): ControlUsageSummary {
  const used = Number.isFinite(acc.tokens_used) ? Math.max(0, acc.tokens_used || 0) : 0
  const budget = Number.isFinite(acc.token_budget) ? Math.max(0, acc.token_budget || 0) : 0
  const unlimited = Boolean(acc.unlimited)
  const remaining = unlimited ? null : acc.remaining ?? (budget > 0 ? Math.max(0, budget - used) : null)
  const percentUsed = unlimited || budget <= 0 ? 0 : Math.min(100, Math.round((used / budget) * 100))
  let tone: ControlUsageSummary['tone'] = 'ok'
  if (acc.active === false || acc.quota_exceeded) tone = 'danger'
  else if (!unlimited && (remaining !== null && remaining <= 0 && budget > 0)) tone = 'danger'
  else if (!unlimited && percentUsed >= TONE_WARN_AT) tone = 'warn'
  let statusLabel = acc.message?.trim() || ''
  if (!statusLabel) {
    if (acc.active === false) statusLabel = 'Cuenta desactivada: pide a tu administrador que la reactive.'
    else if (acc.quota_exceeded) statusLabel = 'Cuota agotada: pide más tokens a tu administrador.'
    else if (unlimited) statusLabel = 'Cuenta ilimitada.'
    else if (remaining !== null) statusLabel = `Restan ${formatControlTokens(remaining)} tokens.`
  }
  return {
    percentUsed,
    usedLabel: formatControlTokens(used),
    budgetLabel: budget > 0 || unlimited ? formatControlTokens(budget) : '—',
    remainingLabel: unlimited ? '∞' : remaining === null ? '—' : formatControlTokens(remaining),
    statusLabel,
    tone,
    expiryLabel: unlimited ? (acc.unlimited_until || '').trim() : '',
  }
}

/** Motivos de VerifyCentralitaConnection que permiten pulsar «Conectar». */
export function verifyAllowsConnect(reason: string): boolean {
  return reason === 'ok'
}

/** Qué mensaje mostrar según el motivo de la comprobación. */
export const VERIFY_REASON_HINTS: Record<string, string> = {
  ok: 'Todo correcto: la gateway responde y tu clave es válida.',
  bad_url: 'La URL no parece válida.',
  unreachable: 'No se contactó con la gateway.',
  invalid_key: 'La API key no es válida para esta gateway.',
  missing_key: 'Falta la API key: pídela a tu administrador.',
  user_disabled: 'Tu cuenta está desactivada en Estarus Control.',
  quota_exceeded: 'Tu cuota de tokens está agotada.',
  not_a_gateway: 'Esa URL no responde como una gateway de Estarus Control.',
  server_error: 'La gateway devolvió un error interno.',
}
