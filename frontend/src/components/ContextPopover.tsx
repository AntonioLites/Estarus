import { useEffect, useMemo, useRef, type RefObject } from 'react'
import { Settings2, X } from 'lucide-react'
import { estimateThreadTokens, estimateTokens, formatTokenCount } from '../core/workspaceShared'
import '../styles/context-popover.css'

// Popover del chip de contexto (estilo Cursor «Context windows»): una barra,
// el desglose de qué se está llevando la memoria y qué queda libre. Sencillo
// y en cristiano; el panel técnico de memoria queda a un click.

type PopoverMessage = { role?: string; content?: string; tool_name?: string; tool_title?: string }

export function ContextPopover({
  messages,
  prompt,
  contextWindow,
  ignoreRef,
  onManage,
  onClose,
}: {
  messages: PopoverMessage[]
  prompt: string
  contextWindow: number
  ignoreRef?: RefObject<HTMLElement | null>
  onManage: () => void
  onClose: () => void
}) {
  const rootRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        onClose()
      }
    }
    const onDown = (event: MouseEvent) => {
      const target = event.target as Node
      if (rootRef.current && !rootRef.current.contains(target)) {
        if (ignoreRef?.current && ignoreRef.current.contains(target)) return
        onClose()
      }
    }
    window.addEventListener('keydown', onKey, true)
    // Diferido: el click que abrió el popover aún se está propagando.
    const timer = window.setTimeout(() => document.addEventListener('mousedown', onDown), 0)
    return () => {
      window.removeEventListener('keydown', onKey, true)
      window.clearTimeout(timer)
      document.removeEventListener('mousedown', onDown)
    }
  }, [onClose, ignoreRef])

  const parts = useMemo(() => {
    const chat = messages.filter((m) => m.role === 'user' || m.role === 'assistant')
    const tools = messages.filter((m) => m.role === 'tool')
    const chatTokens = estimateThreadTokens(chat)
    const toolsTokens = estimateThreadTokens(tools)
    const promptTokens = estimateTokens(prompt)
    const used = chatTokens + toolsTokens + promptTokens
    const window_ = Math.max(1, contextWindow || 0)
    const pctOf = (tokens: number) => Math.round((tokens / window_) * 1000) / 10
    return [
      { key: 'chat', label: 'Mensajes del chat', tokens: chatTokens, pct: pctOf(chatTokens), color: 'var(--accent-bright)' },
      { key: 'tools', label: 'Acciones y herramientas', tokens: toolsTokens, pct: pctOf(toolsTokens), color: 'var(--mint)' },
      { key: 'prompt', label: 'Lo que estás escribiendo', tokens: promptTokens, pct: pctOf(promptTokens), color: 'var(--amber)' },
      { key: 'free', label: 'Libre para la respuesta', tokens: Math.max(0, window_ - used), pct: Math.max(0, Math.round(((window_ - used) / window_) * 1000) / 10), color: 'var(--muted)' },
    ]
  }, [messages, prompt, contextWindow])

  const used = parts.reduce((sum, part) => (part.key === 'free' ? sum : sum + part.tokens), 0)
  const usedPct = Math.min(100, Math.round((used / Math.max(1, contextWindow)) * 1000) / 10)

  return (
    <div className="context-popover" ref={rootRef} role="dialog" aria-label="Memoria de la conversación">
      <header className="ctx-pop-head">
        <strong>Memoria de la conversación</strong>
        <span>{formatTokenCount(used)} / {formatTokenCount(contextWindow)} · {usedPct}%</span>
        <button type="button" className="ctx-pop-close" onClick={onClose} aria-label="Cerrar">
          <X size={13} />
        </button>
      </header>
      <div className="ctx-pop-bar">
        <i style={{ width: `${usedPct}%` }} />
      </div>
      <ul className="ctx-pop-rows">
        {parts.map((part) => (
          <li key={part.key}>
            <span className="ctx-dot" style={{ background: part.color }} />
            <span className="ctx-label">{part.label}</span>
            <span className="ctx-pct">{part.pct}%</span>
          </li>
        ))}
      </ul>
      <p className="ctx-pop-note">
        Cuando la memoria se llena, la IA compacta el historial y olvidará las partes más antiguas. Para empezar de cero, abre un chat nuevo.
      </p>
      <button type="button" className="ctx-pop-manage" onClick={onManage}>
        <Settings2 size={14} />
        <span>Ajustes de memoria del modelo…</span>
      </button>
    </div>
  )
}
