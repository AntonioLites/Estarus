import { useEffect, useMemo, useRef, useState } from 'react'
import {
  BookOpen,
  Captions,
  Check,
  ChevronRight,
  Clapperboard,
  Clock3,
  Crop,
  Download,
  FileVideo2,
  Film,
  FolderOpen,
  HardDrive,
  Library,
  Languages,
  LoaderCircle,
  Maximize2,
  Mic2,
  Pause,
  Play,
  Plus,
  Scissors,
  ScanSearch,
  Sparkles,
  Trash2,
  Upload,
  WandSparkles,
  X,
} from 'lucide-react'
import { formatUserError } from '../core/workspaceShared'
import '../styles/video-studio.css'
import { appBridge } from '../core/bridge'
import { wailsRuntime } from '../core/wails-runtime'

type VideoAsset = {
  id: string
  name: string
  path: string
  url: string
  thumbnail_url: string
  duration: number
  width: number
  height: number
  size: number
  imported_at: string
}

type VideoFormat = 'original' | 'horizontal' | 'vertical' | 'square'

type SceneSuggestion = {
  id: string
  label: string
  start: number
  end: number
}

type SubtitleFile = {
  name: string
  path: string
  content: string
  relative_to_clip: boolean
}

type TranscriptionStatus = {
  ready: boolean
  engine_installed: boolean
  model_installed: boolean
  model_name: string
  model_size: number
}

type TranscriptionResult = {
  subtitle: SubtitleFile
  text: string
  language: string
}
type VideoReasoningResult = { summary: string; model: string }

type AppBridge = {
  GetVideoLibrary: () => Promise<VideoAsset[]>
  ImportVideo: () => Promise<VideoAsset>
  RemoveVideo: (id: string) => Promise<void>
  AnalyzeVideoScenes: (id: string) => Promise<SceneSuggestion[]>
  SelectVideoSubtitles: () => Promise<SubtitleFile>
  GetTranscriptionStatus: () => Promise<TranscriptionStatus>
  InstallTranscriptionModel: () => Promise<TranscriptionStatus>
  TranscribeVideoClip: (request: { asset_id: string; start: number; end: number; language: string }) => Promise<TranscriptionResult>
  AnalyzeVideoTranscript: (assetID: string, transcript: string) => Promise<VideoReasoningResult>
  ExportVideoClip: (request: {
    asset_id: string
    start: number
    end: number
    format: string
    name: string
    subtitle_path: string
    subtitle_offset: number
  }) => Promise<{ path: string; file_name: string }>
  CreateKnowledgeNote: (request: {
    title: string
    folder: string
    kind: string
    content: string
  }) => Promise<{ path: string }>
}

function bridge(): AppBridge | undefined {
  return appBridge<AppBridge>()
}

function runtimeBridge() {
  return wailsRuntime()
}

function formatTime(value: number) {
  if (!Number.isFinite(value) || value < 0) return '00:00'
  const hours = Math.floor(value / 3600)
  const minutes = Math.floor((value % 3600) / 60)
  const seconds = Math.floor(value % 60)
  return hours > 0
    ? [hours, minutes, seconds].map((part) => String(part).padStart(2, '0')).join(':')
    : [minutes, seconds].map((part) => String(part).padStart(2, '0')).join(':')
}

function formatBytes(value: number) {
  if (!value) return '—'
  if (value > 1024 ** 3) return `${(value / 1024 ** 3).toFixed(1)} GB`
  return `${(value / 1024 ** 2).toFixed(0)} MB`
}

const formatOptions: Array<{ id: VideoFormat; label: string; ratio: string }> = [
  { id: 'original', label: 'Original', ratio: 'Auto' },
  { id: 'horizontal', label: 'YouTube', ratio: '16:9' },
  { id: 'vertical', label: 'Shorts', ratio: '9:16' },
  { id: 'square', label: 'Cuadrado', ratio: '1:1' },
]

export default function VideoStudioView({ onOpenLibrary }: { onOpenLibrary: () => void }) {
  const [assets, setAssets] = useState<VideoAsset[]>([])
  const [activeID, setActiveID] = useState('')
  const [loading, setLoading] = useState(true)
  const [importing, setImporting] = useState(false)
  const [exporting, setExporting] = useState(false)
  const [savedToLibrary, setSavedToLibrary] = useState(false)
  const [message, setMessage] = useState('')
  const [format, setFormat] = useState<VideoFormat>('original')
  const [clipStart, setClipStart] = useState(0)
  const [clipEnd, setClipEnd] = useState(0)
  const [currentTime, setCurrentTime] = useState(0)
  const [playing, setPlaying] = useState(false)
  const [analyzing, setAnalyzing] = useState(false)
  const [scenes, setScenes] = useState<SceneSuggestion[]>([])
  const [subtitles, setSubtitles] = useState<SubtitleFile | null>(null)
  const [transcriptionStatus, setTranscriptionStatus] = useState<TranscriptionStatus | null>(null)
  const [installingTranscription, setInstallingTranscription] = useState(false)
  const [transcribing, setTranscribing] = useState(false)
  const [transcriptionProgress, setTranscriptionProgress] = useState(0)
  const [transcriptionStage, setTranscriptionStage] = useState('')
  const [transcriptionLanguage, setTranscriptionLanguage] = useState('es')
  const [transcript, setTranscript] = useState('')
  const [reasoning, setReasoning] = useState<VideoReasoningResult | null>(null)
  const [reasoningBusy, setReasoningBusy] = useState(false)
  const videoRef = useRef<HTMLVideoElement>(null)

  const active = useMemo(() => assets.find((asset) => asset.id === activeID) || assets[0], [activeID, assets])

  useEffect(() => {
    const api = bridge()
    api?.GetVideoLibrary()
      .then((items) => {
        setAssets(items || [])
        if (items?.[0]) setActiveID(items[0].id)
      })
      .catch((reason) => setMessage(formatUserError(reason)))
      .finally(() => setLoading(false))
    api?.GetTranscriptionStatus().then(setTranscriptionStatus).catch(() => undefined)
  }, [])

  useEffect(() => {
    const cancel = runtimeBridge()?.EventsOn?.('video:transcription', (payload) => {
      if (typeof payload.percent === 'number') setTranscriptionProgress(payload.percent)
      if (payload.stage) setTranscriptionStage(payload.stage)
    })
    return () => { if (typeof cancel === 'function') cancel() }
  }, [])

  useEffect(() => {
    if (!active) return
    setClipStart(0)
    setClipEnd(active.duration || 0)
    setCurrentTime(0)
    setSavedToLibrary(false)
    setScenes([])
    setSubtitles(null)
    setTranscript('')
    setReasoning(null)
  }, [active?.id])

  const subtitleCueCount = useMemo(() => {
    if (!subtitles?.content) return 0
    return (subtitles.content.match(/\d{2}:\d{2}:\d{2}[,.]\d{3}\s+-->\s+\d{2}:\d{2}:\d{2}[,.]\d{3}/g) || []).length
  }, [subtitles])

  const importVideo = async () => {
    const api = bridge()
    if (!api) {
      setMessage('Abre el Estudio de vídeo desde Estarus.exe.')
      return
    }
    setImporting(true)
    setMessage('')
    try {
      const asset = await api.ImportVideo()
      if (!asset?.id) return
      setAssets((current) => [asset, ...current.filter((item) => item.id !== asset.id)])
      setActiveID(asset.id)
    } catch (reason) {
      if (String(reason)) setMessage(formatUserError(reason))
    } finally {
      setImporting(false)
    }
  }

  // «Quitar» en dos pasos (mismo patrón que el sidebar de chats): el primer
  // click pregunta, el segundo confirma. Sin window.confirm nativo.
  const [confirmRemove, setConfirmRemove] = useState(false)
  const requestRemove = () => {
    if (!confirmRemove) {
      setConfirmRemove(true)
      window.setTimeout(() => setConfirmRemove(false), 3200)
      return
    }
    if (activeID) void removeVideo(activeID)
  }

  const removeVideo = async (id: string) => {
    try {
      await bridge()?.RemoveVideo(id)
      setAssets((current) => current.filter((asset) => asset.id !== id))
      setActiveID('')
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  const seek = (value: number) => {
    setCurrentTime(value)
    if (videoRef.current) videoRef.current.currentTime = value
  }

  const togglePlayback = () => {
    const video = videoRef.current
    if (!video) return
    if (video.paused) void video.play()
    else video.pause()
  }

  const analyzeScenes = async () => {
    if (!active) return
    setAnalyzing(true)
    setMessage('Analizando cambios visuales del vídeo…')
    try {
      const suggestions = await bridge()?.AnalyzeVideoScenes(active.id)
      setScenes(suggestions || [])
      setMessage(`${suggestions?.length || 0} momentos sugeridos. El análisis se ha hecho localmente.`)
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setAnalyzing(false)
    }
  }

  const applyScene = (scene: SceneSuggestion) => {
    setClipStart(scene.start)
    setClipEnd(scene.end)
    seek(scene.start)
  }

  const selectSubtitles = async () => {
    try {
      const selected = await bridge()?.SelectVideoSubtitles()
      if (selected?.path) {
        setSubtitles(selected)
        setMessage(`Subtítulos preparados: ${selected.name}`)
      }
    } catch (reason) {
      if (String(reason)) setMessage(formatUserError(reason))
    }
  }

  const installTranscription = async () => {
    setInstallingTranscription(true)
    setTranscriptionProgress(0)
    setTranscriptionStage('download')
    setMessage('Descargando una vez el modelo multilingüe de Whisper…')
    try {
      const status = await bridge()?.InstallTranscriptionModel()
      if (status) setTranscriptionStatus(status)
      setMessage('Transcripción local preparada.')
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setInstallingTranscription(false)
    }
  }

  const transcribeClip = async () => {
    if (!active) return
    setTranscribing(true)
    setTranscriptionProgress(5)
    setTranscriptionStage('audio')
    setMessage('Preparando y transcribiendo el fragmento seleccionado…')
    try {
      const result = await bridge()?.TranscribeVideoClip({
        asset_id: active.id,
        start: clipStart,
        end: clipEnd || active.duration,
        language: transcriptionLanguage,
      })
      if (result) {
        setSubtitles(result.subtitle)
        setTranscript(result.text)
        setMessage('Transcripción terminada y subtítulos automáticos añadidos al clip.')
      }
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setTranscribing(false)
    }
  }

  const analyzeTranscript = async () => {
    if (!active || !transcript.trim()) return
    setReasoningBusy(true)
    setMessage('El modelo local está analizando la transcripción…')
    try {
      const result = await bridge()?.AnalyzeVideoTranscript(active.id, transcript)
      if (result) { setReasoning(result); setMessage(`Análisis local terminado con ${result.model}.`) }
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally { setReasoningBusy(false) }
  }

  const exportClip = async () => {
    if (!active) return
    setExporting(true)
    setMessage('')
    try {
      const result = await bridge()?.ExportVideoClip({
        asset_id: active.id,
        start: clipStart,
        end: clipEnd || active.duration,
        format,
        name: `${active.name}-clip`,
        subtitle_path: subtitles?.path || '',
        subtitle_offset: subtitles?.relative_to_clip ? 0 : clipStart,
      })
      if (result) setMessage(`Clip exportado: ${result.file_name}`)
    } catch (reason) {
      setMessage(formatUserError(reason))
    } finally {
      setExporting(false)
    }
  }

  const saveVideoNote = async () => {
    if (!active) return
    try {
      await bridge()?.CreateKnowledgeNote({
        title: active.name,
        folder: 'Vídeos',
        kind: 'video',
        content: [
          `Vídeo importado en [[Estudio de vídeo]].`,
          '',
          `- Duración: ${formatTime(active.duration)}`,
          `- Resolución: ${active.width} × ${active.height}`,
          `- Clip seleccionado: ${formatTime(clipStart)} → ${formatTime(clipEnd)}`,
          `- Formato: ${format}`,
          '',
          'Relacionado con [[Estarus]] y la [[Biblioteca de conocimiento]].',
        ].join('\n'),
      })
      setSavedToLibrary(true)
      setMessage('Ficha añadida a la constelación de conocimiento.')
    } catch (reason) {
      setMessage(formatUserError(reason))
    }
  }

  return (
    <div className="video-studio-view">
      <header className="studio-header">
        <div className="studio-title">
          <span className="studio-logo"><Clapperboard size={25} /></span>
          <div><span>Módulo creativo</span><h1>Estudio de vídeo</h1><p>Importa, revisa, recorta y exporta vídeos dentro de Estarus.</p></div>
        </div>
        <div className="studio-header-actions">
          <button className="studio-library-button" onClick={onOpenLibrary}><Library size={17} /> Biblioteca</button>
          <button className="studio-import-button" onClick={importVideo} disabled={importing}>
            {importing ? <LoaderCircle className="spin" size={18} /> : <Upload size={18} />}
            {importing ? 'Analizando…' : 'Importar vídeo'}
          </button>
        </div>
      </header>

      {loading ? (
        <div className="studio-loading"><LoaderCircle className="spin" size={28} /> Preparando Estudio de vídeo…</div>
      ) : !active ? (
        <section className="studio-empty">
          <div className="empty-film"><Film size={45} /><span /><i /></div>
          <span>Tu espacio de edición está preparado</span>
          <h2>Convierte un vídeo largo en contenido útil</h2>
          <p>Selecciona un archivo MP4, MOV, MKV, WebM o AVI. Estarus lo analizará localmente y no lo subirá a ningún servidor.</p>
          <button onClick={importVideo} disabled={importing}><FolderOpen size={19} /> Seleccionar primer vídeo</button>
          <div className="empty-capabilities"><span><Scissors size={16} /> Recortes precisos</span><span><Crop size={16} /> Formatos sociales</span><span><HardDrive size={16} /> Procesamiento local</span></div>
        </section>
      ) : (
        <div className="studio-workspace">
          <aside className="studio-media-panel">
            <div className="studio-panel-heading"><div><span>Archivos</span><strong>Biblioteca de medios</strong></div><button onClick={importVideo}><Plus size={17} /></button></div>
            <div className="studio-media-list">
              {assets.map((asset) => (
                <button key={asset.id} className={active.id === asset.id ? 'active' : ''} onClick={() => setActiveID(asset.id)}>
                  <span className="media-thumb">{asset.thumbnail_url ? <img src={asset.thumbnail_url} alt="" /> : <FileVideo2 size={22} />}<i>{formatTime(asset.duration)}</i></span>
                  <span><strong>{asset.name}</strong><small>{asset.width}×{asset.height} · {formatBytes(asset.size)}</small></span>
                  <ChevronRight size={15} />
                </button>
              ))}
            </div>
            <div className="studio-local-note"><HardDrive size={17} /><span><strong>Archivos locales</strong><small>Los originales nunca se modifican.</small></span></div>
          </aside>

          <main className="studio-editor">
            <div className={`video-stage format-${format}`}>
              <video
                ref={videoRef}
                key={active.url}
                src={active.url}
                preload="metadata"
                onTimeUpdate={(event) => setCurrentTime(event.currentTarget.currentTime)}
                onPlay={() => setPlaying(true)}
                onPause={() => setPlaying(false)}
                onLoadedMetadata={(event) => {
                  if (!clipEnd) setClipEnd(event.currentTarget.duration)
                }}
              />
              <button className="stage-play" onClick={togglePlayback}>{playing ? <Pause size={25} /> : <Play size={25} fill="currentColor" />}</button>
              <span className="stage-format"><Maximize2 size={14} /> {formatOptions.find((item) => item.id === format)?.ratio}</span>
            </div>

            <div className="studio-transport">
              <button onClick={togglePlayback}>{playing ? <Pause size={18} /> : <Play size={18} fill="currentColor" />}</button>
              <span>{formatTime(currentTime)}</span>
              <input type="range" min="0" max={active.duration || 1} step=".05" value={Math.min(currentTime, active.duration || 1)} onChange={(event) => seek(Number(event.target.value))} />
              <span>{formatTime(active.duration)}</span>
            </div>

            <section className="studio-timeline">
              <header><div><span>Línea de tiempo</span><strong>{active.name}</strong></div><div><button onClick={() => setClipStart(currentTime)}>Marcar entrada</button><button onClick={() => setClipEnd(currentTime)}>Marcar salida</button></div></header>
              <div className="timeline-ruler">{Array.from({ length: 9 }).map((_, index) => <span key={index}>{formatTime((active.duration / 8) * index)}</span>)}</div>
              <div className="timeline-track">
                <div className="timeline-wave">{Array.from({ length: 72 }).map((_, index) => <i key={index} style={{ height: `${22 + ((index * 17) % 56)}%` }} />)}</div>
                <div className="timeline-selected" style={{ left: `${(clipStart / Math.max(active.duration, 1)) * 100}%`, right: `${100 - (clipEnd / Math.max(active.duration, 1)) * 100}%` }} />
                <button className="playhead" style={{ left: `${(currentTime / Math.max(active.duration, 1)) * 100}%` }} aria-label="Posición actual" />
                <div className="scene-markers">{scenes.map((scene) => <button key={scene.id} title={`${scene.label} · ${formatTime(scene.start)}`} onClick={() => applyScene(scene)} style={{ left: `${(scene.start / Math.max(active.duration, 1)) * 100}%` }} />)}</div>
              </div>
              <div className="clip-range-row">
                <label><span>Entrada</span><input type="number" min="0" max={clipEnd} step=".1" value={clipStart.toFixed(1)} onChange={(event) => setClipStart(Math.max(0, Number(event.target.value)))} /><small>{formatTime(clipStart)}</small></label>
                <span className="clip-duration"><Scissors size={15} /> Clip de {formatTime(Math.max(0, clipEnd - clipStart))}</span>
                <label><span>Salida</span><input type="number" min={clipStart} max={active.duration} step=".1" value={clipEnd.toFixed(1)} onChange={(event) => setClipEnd(Math.min(active.duration, Number(event.target.value)))} /><small>{formatTime(clipEnd)}</small></label>
              </div>
            </section>
          </main>

          <aside className="studio-inspector">
            <div className="studio-panel-heading"><div><span>Salida</span><strong>Preparar clip</strong></div><WandSparkles size={18} /></div>
            <div className="source-info"><span>{active.thumbnail_url ? <img src={active.thumbnail_url} alt="" /> : <FileVideo2 size={27} />}</span><div><strong>{active.name}</strong><small>{active.width}×{active.height} · {formatTime(active.duration)}</small></div></div>

            <div className="format-picker">
              <span>Formato final</span>
              {formatOptions.map((option) => <button key={option.id} className={format === option.id ? 'active' : ''} onClick={() => setFormat(option.id)}><span className={`ratio-icon ${option.id}`} /><span><strong>{option.label}</strong><small>{option.ratio}</small></span>{format === option.id && <Check size={15} />}</button>)}
            </div>

            <div className="clip-summary">
              <div><Clock3 size={16} /><span><small>Duración</small><strong>{formatTime(Math.max(0, clipEnd - clipStart))}</strong></span></div>
              <div><Crop size={16} /><span><small>Encuadre</small><strong>{formatOptions.find((item) => item.id === format)?.ratio}</strong></span></div>
            </div>

            <section className="studio-smart-tools">
              <div className="smart-tool-heading"><span><ScanSearch size={16} /><strong>Momentos sugeridos</strong></span><button onClick={analyzeScenes} disabled={analyzing}>{analyzing ? <LoaderCircle className="spin" size={14} /> : <Sparkles size={14} />}{analyzing ? 'Analizando…' : scenes.length ? 'Repetir' : 'Analizar'}</button></div>
              {scenes.length > 0 ? <div className="scene-suggestions">{scenes.map((scene) => <button key={scene.id} onClick={() => applyScene(scene)}><span>{scene.label}</span><small>{formatTime(scene.start)} → {formatTime(scene.end)}</small></button>)}</div> : <p>Detecta cambios de plano y crea puntos de partida para clips. Todo ocurre en tu equipo.</p>}
            </section>

            <section className="studio-transcription">
              <div className="transcription-heading"><span><Mic2 size={17} /><span><strong>Transcripción local</strong><small>{transcriptionStatus?.ready ? `${transcriptionStatus.model_name} · preparado` : `Whisper · modelo opcional de ${formatBytes(transcriptionStatus?.model_size || 147951465)}`}</small></span></span>{transcriptionStatus?.ready && <i>Local</i>}</div>
              {!transcriptionStatus?.ready ? (
                <button className="activate-transcription" onClick={installTranscription} disabled={installingTranscription}>
                  {installingTranscription ? <LoaderCircle className="spin" size={15} /> : <Download size={15} />}
                  {installingTranscription ? `Descargando… ${transcriptionProgress}%` : 'Activar transcripción'}
                </button>
              ) : (
                <div className="transcription-controls">
                  <label><Languages size={14} /><select value={transcriptionLanguage} onChange={(event) => setTranscriptionLanguage(event.target.value)}><option value="es">Español</option><option value="en">Inglés</option><option value="auto">Detectar</option></select></label>
                  <button onClick={transcribeClip} disabled={transcribing || clipEnd <= clipStart}>{transcribing ? <LoaderCircle className="spin" size={14} /> : <Mic2 size={14} />}{transcribing ? 'Transcribiendo…' : 'Transcribir clip'}</button>
                </div>
              )}
              {(installingTranscription || transcribing) && <div className="transcription-progress"><span style={{ width: `${transcribing ? Math.max(12, transcriptionProgress) : transcriptionProgress}%` }} /><small>{transcriptionStage === 'download' ? 'Descargando modelo' : transcriptionStage === 'audio' ? 'Preparando audio' : 'Reconociendo voz en el equipo'}</small></div>}
              {transcript && <p className="transcript-preview">{transcript}</p>}
              {transcript && <section className="studio-reasoning"><div><Sparkles size={16} /><span><strong>Razonamiento local</strong><small>Usa la transcripción con el modelo activo de LM Studio.</small></span></div><button onClick={analyzeTranscript} disabled={reasoningBusy}>{reasoningBusy ? <LoaderCircle className="spin" size={14} /> : <Sparkles size={14} />}{reasoningBusy ? 'Analizando…' : reasoning ? 'Actualizar análisis' : 'Analizar contenido'}</button>{reasoning && <article><small>Modelo: {reasoning.model}</small><p>{reasoning.summary}</p></article>}</section>}
            </section>

            <section className="studio-subtitles">
              <div><Captions size={17} /><span><strong>Subtítulos</strong><small>{subtitles ? `${subtitles.name} · ${subtitleCueCount} bloques` : 'Añade un archivo .srt opcional'}</small></span></div>
              {subtitles ? <button className="subtitle-remove" onClick={() => setSubtitles(null)} title="Quitar subtítulos"><X size={14} /></button> : <button onClick={selectSubtitles}>Añadir</button>}
            </section>

            <button className="export-clip-button" disabled={exporting || clipEnd <= clipStart} onClick={exportClip}>
              {exporting ? <LoaderCircle className="spin" size={19} /> : <Download size={19} />}
              <span><strong>{exporting ? 'Exportando vídeo…' : 'Exportar clip MP4'}</strong><small>FFmpeg · procesamiento local</small></span>
            </button>
            <button className={`save-video-note ${savedToLibrary ? 'saved' : ''}`} onClick={saveVideoNote}><BookOpen size={17} /> {savedToLibrary ? 'Ficha guardada' : 'Guardar ficha en Biblioteca'}</button>
            <button className={`remove-video-button ${confirmRemove ? 'confirm' : ''}`} onClick={requestRemove}><Trash2 size={15} /> {confirmRemove ? '¿Seguro? Vuelve a pulsar para quitar' : 'Quitar del Estudio de vídeo'}</button>

            <div className="ai-video-card"><Sparkles size={18} /><div><strong>Estudio de vídeo local</strong><p>Escenas, voz y subtítulos se procesan en tu equipo: nada de vídeo sale de este PC.</p></div></div>
            {message && <div className="studio-message">{message}</div>}
          </aside>
        </div>
      )}
    </div>
  )
}
