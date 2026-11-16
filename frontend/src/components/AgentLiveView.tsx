import { useEffect, useState } from 'react'
import { Monitor, X } from 'lucide-react'

// Panel «Lo que ve Estarus»: espejo en vivo de las capturas que el agente
// toma del escritorio (screenshot/capture_app). Igual que el preview del
// navegador en ZCode: aparece solo cuando hay algo que ver y se puede cerrar.
export type LiveCapture = {
  id: string
  src: string
  title: string
  at: string
}

const MAX_CAPTURES = 24

export function pushLiveCapture(
  prev: LiveCapture[],
  capture: Omit<LiveCapture, 'id'>,
): LiveCapture[] {
  const next = [...prev, { ...capture, id: `live-${Date.now()}-${prev.length}` }]
  return next.slice(-MAX_CAPTURES)
}

export function AgentLiveView({
  captures,
  open,
  onClose,
}: {
  captures: LiveCapture[]
  open: boolean
  onClose: () => void
}) {
  const [selected, setSelected] = useState(captures.length - 1)

  useEffect(() => {
    setSelected(captures.length - 1)
  }, [captures.length])

  if (!open || captures.length === 0) return null
  const index = Math.min(Math.max(selected, 0), captures.length - 1)
  const current = captures[index]

  return (
    <aside className="agent-live-view" role="complementary" aria-label="Lo que ve Estarus">
      <header className="alv-head">
        <span className="alv-dot" aria-hidden />
        <Monitor size={14} />
        <strong>Lo que ve Estarus</strong>
        <span className="alv-count">{captures.length}</span>
        <button type="button" className="alv-close" onClick={onClose} aria-label="Cerrar vista del agente">
          <X size={14} />
        </button>
      </header>
      <div className="alv-stage">
        <img src={current.src} alt={current.title} />
        <span className="alv-caption" title={current.title}>{current.title}</span>
      </div>
      {captures.length > 1 ? (
        <div className="alv-strip">
          {captures.map((capture, captureIndex) => (
            <button
              key={capture.id}
              type="button"
              className={`alv-thumb ${captureIndex === index ? 'on' : ''}`}
              onClick={() => setSelected(captureIndex)}
              aria-label={capture.title}
              title={capture.title}
            >
              <img src={capture.src} alt="" />
            </button>
          ))}
        </div>
      ) : null}
    </aside>
  )
}
