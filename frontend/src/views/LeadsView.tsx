import { useEffect, useMemo, useRef, useState } from 'react'
import {
  Circle,
  CircleMarker,
  MapContainer,
  TileLayer,
  Tooltip,
  useMap,
  useMapEvents,
} from 'react-leaflet'
import type { LatLngExpression } from 'leaflet'
import 'leaflet/dist/leaflet.css'
import {
  AtSign,
  ChevronLeft,
  ChevronRight,
  CircleHelp,
  ExternalLink,
  Globe2,
  Heart,
  Image as ImageIcon,
  LocateFixed,
  MapPin,
  MapPinned,
  NotebookPen,
  Phone,
  Plus,
  Search,
  SlidersHorizontal,
  Sparkles,
  Star,
  X,
} from 'lucide-react'
import { ThinkingOrb } from 'thinking-orbs'
import { appBridge } from '../core/bridge'

type EngineStatus = { available: boolean; state: string; detail: string }
type LeadJob = {
  id: string
  name: string
  status: string
  progress: number
  places_found: number
  places_completed: number
}
type LeadPlace = {
  title: string
  address: string
  latitude: number
  longitude: number
  link: string
  category: string
  phone: string
  website: string
  review_rating: number
  review_count: number
  place_id: string
  thumbnail: string
  images: string[]
  emails: string[]
}
type LeadFavorite = LeadPlace & { saved_at: string; source_tab: string }
type LeadSearchTab = {
  id: string
  title: string
  job_id: string
  location: string
  keywords: string[]
  expanded_terms: string[]
  status: string
  places: LeadPlace[]
  created_at: string
  updated_at: string
}
type LeadWorkspace = {
  active_tab_id: string
  tabs: LeadSearchTab[]
  favorites: LeadFavorite[]
}
type SearchRequest = {
  name: string
  keywords: string[]
  lang: string
  lat: string
  lon: string
  radius: number
  zoom: number
  depth: number
  email: boolean
}
type KeywordExpansion = { seed: string; keywords: string[]; source: string; message: string }

type LeadsBridge = {
  GetLeadEngineStatus: () => Promise<EngineStatus>
  GetLeadJobs: () => Promise<LeadJob[]>
  StartLeadSearch: (request: SearchRequest) => Promise<LeadJob>
  GetLeadJob: (id: string) => Promise<LeadJob>
  GetLeadJobPlaces: (id: string) => Promise<LeadPlace[]>
  ExpandLeadKeywords: (seed: string) => Promise<KeywordExpansion>
  GetLeadWorkspace: () => Promise<LeadWorkspace>
  SetLeadActiveTab: (tabID: string) => Promise<LeadWorkspace>
  UpsertLeadSearchTab: (tab: LeadSearchTab) => Promise<LeadWorkspace>
  DeleteLeadSearchTab: (tabID: string) => Promise<LeadWorkspace>
  SaveLeadFavorite: (place: LeadPlace, sourceTab: string) => Promise<LeadWorkspace>
  RemoveLeadFavorite: (key: string) => Promise<LeadWorkspace>
}

type ResultFilter = 'all' | 'without-web' | 'with-web' | 'with-email'
type ActiveView = 'favorites' | string

const madrid: LatLngExpression = [40.4168, -3.7038]
const FAVORITES_TAB = 'favorites'

function getBridge() {
  return appBridge<LeadsBridge>()
}

function placeKey(place: Pick<LeadPlace, 'place_id' | 'title' | 'address'>) {
  return place.place_id || `${place.title}|${place.address}`
}

// Las fotos de Google Maps caducan: la URL llevan un token de acceso y, en
// cuanto expira, lh3.googleusercontent.com responde 403. Antes reescribíamos el
// tamaño (…=wNNN… → =w1600-h1200-k-no), lo que rompía también las fotos
// recientes, que aún cargan con su token intacto. Se usa la URL original sin
// tocar, y cada <img> se oculta solo si el servidor responde error.

function favoriteToPlace(fav: LeadFavorite): LeadPlace {
  return {
    title: fav.title,
    address: fav.address,
    latitude: fav.latitude,
    longitude: fav.longitude,
    link: fav.link,
    category: fav.category,
    phone: fav.phone,
    website: fav.website,
    review_rating: fav.review_rating,
    review_count: fav.review_count,
    place_id: fav.place_id,
    thumbnail: fav.thumbnail,
    images: fav.images || [],
    emails: fav.emails || [],
  }
}

function normalizeWorkspace(raw?: Partial<LeadWorkspace> | null): LeadWorkspace {
  return {
    active_tab_id: raw?.active_tab_id || '',
    tabs: Array.isArray(raw?.tabs) ? raw!.tabs.map((tab) => ({
      ...tab,
      keywords: tab.keywords || [],
      expanded_terms: tab.expanded_terms || [],
      places: Array.isArray(tab.places) ? tab.places : [],
    })) : [],
    favorites: Array.isArray(raw?.favorites) ? raw!.favorites.map((fav) => ({
      ...fav,
      images: fav.images || [],
      emails: fav.emails || [],
    })) : [],
  }
}

function readLeadNotes(): Record<string, string> {
  try {
    const raw = localStorage.getItem('estarus_lead_notes')
    if (!raw) return {}
    const parsed = JSON.parse(raw)
    return parsed && typeof parsed === 'object' ? parsed as Record<string, string> : {}
  } catch {
    return {}
  }
}

function hasValidCoords(place: Pick<LeadPlace, 'latitude' | 'longitude'>) {
  return Number.isFinite(place.latitude) && Number.isFinite(place.longitude)
    && Math.abs(place.latitude) <= 90 && Math.abs(place.longitude) <= 180
    && !(place.latitude === 0 && place.longitude === 0)
}

function MapInteraction({ onCenter }: { onCenter: (lat: number, lon: number) => void }) {
  useMapEvents({
    click(event) {
      onCenter(event.latlng.lat, event.latlng.lng)
    },
  })
  return null
}

function RecenterMap({ center }: { center: LatLngExpression }) {
  const map = useMap()
  useEffect(() => {
    try {
      const zoom = map.getZoom() || 12
      map.flyTo(center, zoom, { duration: 0.55 })
    } catch {
      /* map not ready yet */
    }
  }, [center, map])
  return null
}

/** El clásico «mapa gris»: Leaflet mide el contenedor al montar y si la
 * rejilla aún estaba calculando la altura queda a 0 px para siempre. Este
 * vigilante llama invalidateSize() cada vez que el contenedor cambia de
 * tamaño (montaje tardío, resize, panel). */
function MapResizeFixer() {
  const map = useMap()
  useEffect(() => {
    const node = map.getContainer()
    const fix = () => {
      try { map.invalidateSize() } catch { /* map not ready */ }
    }
    fix()
    const observer = new ResizeObserver(fix)
    observer.observe(node)
    const retry = window.setTimeout(fix, 350)
    return () => {
      observer.disconnect()
      window.clearTimeout(retry)
    }
  }, [map])
  return null
}

function cssVar(name: string, fallback: string) {
  if (typeof document === 'undefined') return fallback
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback
}

function BusinessMarker({
  place,
  selected,
  onSelect,
}: {
  place: LeadPlace
  selected: boolean
  onSelect: () => void
}) {
  const accent = cssVar('--tool-leads', cssVar('--violet', '#8c72ff'))
  const mint = cssVar('--mint', '#51d9b5')
  const accentBright = cssVar('--accent-bright', '#b9aeff')
  return (
    <CircleMarker
      center={[place.latitude, place.longitude]}
      radius={selected ? 10 : 7}
      pathOptions={{
        color: selected ? '#ffffff' : accentBright,
        weight: selected ? 3 : 2,
        fillColor: place.website ? accent : mint,
        fillOpacity: 1,
      }}
      eventHandlers={{ click: onSelect }}
    >
      <Tooltip direction="top" offset={[0, -8]} opacity={1}>
        <strong>{place.title}</strong>
        <br />
        {place.category || place.address}
      </Tooltip>
    </CircleMarker>
  )
}

export default function LeadsView() {
  const [engine, setEngine] = useState<EngineStatus>({ available: false, state: 'starting', detail: 'Iniciando motor interno…' })
  const [workspace, setWorkspaceRaw] = useState<LeadWorkspace>(() => normalizeWorkspace())
  const setWorkspace = (next: LeadWorkspace | ((current: LeadWorkspace) => LeadWorkspace)) => {
    if (typeof next === 'function') {
      setWorkspaceRaw((current) => normalizeWorkspace(next(current)))
    } else {
      setWorkspaceRaw(normalizeWorkspace(next))
    }
  }
  const [activeView, setActiveView] = useState<ActiveView>(FAVORITES_TAB)
  const [activeJob, setActiveJob] = useState<LeadJob | null>(null)
  const [center, setCenter] = useState({ lat: 40.4168, lon: -3.7038 })
  const [location, setLocation] = useState('Madrid, España')
  const [terms, setTerms] = useState('peluquería')
  const [expanded, setExpanded] = useState<KeywordExpansion | null>(null)
  const [radiusKm, setRadiusKm] = useState(5)
  const [language, setLanguage] = useState('es')
  const [findEmails, setFindEmails] = useState(true)
  const [advancedOpen, setAdvancedOpen] = useState(false)
  const [searchingLocation, setSearchingLocation] = useState(false)
  const [startingJob, setStartingJob] = useState(false)
  const [error, setError] = useState('')
  const [filter, setFilter] = useState<ResultFilter>('all')
  const [selectedKey, setSelectedKey] = useState('')
  const [confirmRemove, setConfirmRemove] = useState('')
  const [notes, setNotes] = useState<Record<string, string>>(readLeadNotes)
  const [noteTarget, setNoteTarget] = useState<LeadPlace | null>(null)
  const [photoTarget, setPhotoTarget] = useState<{ place: LeadPlace; index: number } | null>(null)
  // Fotos de Google cuyo servidor ya no las sirve (token caducado → 403).
  // Clave `placeKey|url`: al fallar el <img> se oculta en vez de mostrar el icono roto.
  const [deadPhotos, setDeadPhotos] = useState<Set<string>>(() => new Set())
  const cardRefs = useRef<Record<string, HTMLDivElement | null>>({})

  const markPhotoDead = (key: string, url: string) => setDeadPhotos((current) => {
    if (current.has(`${key}|${url}`)) return current
    const next = new Set(current)
    next.add(`${key}|${url}`)
    return next
  })
  const livePhotos = (key: string, place: Pick<LeadPlace, 'images' | 'thumbnail'>) =>
    (place.images?.length ? place.images : place.thumbnail ? [place.thumbnail] : []).filter((url) => !deadPhotos.has(`${key}|${url}`))
  const pendingHandled = useRef(false)

  const favoriteKeys = useMemo(() => new Set(workspace.favorites.map((item) => placeKey(item))), [workspace.favorites])
  const activeTab = workspace.tabs.find((tab) => tab.id === activeView) || null
  const places = useMemo(() => {
    const list = activeView === FAVORITES_TAB
      ? workspace.favorites.map(favoriteToPlace)
      : (activeTab?.places || [])
    return list.filter(hasValidCoords)
  }, [activeTab, activeView, workspace.favorites])

  useEffect(() => {
    const bridge = getBridge()
    if (!bridge) {
      setEngine({ available: false, state: 'unavailable', detail: 'El puente interno solo está disponible en el ejecutable de Estarus.' })
      return
    }
    Promise.all([bridge.GetLeadWorkspace(), bridge.GetLeadEngineStatus()])
      .then(([nextWorkspace, nextEngine]) => {
        const normalized = normalizeWorkspace(nextWorkspace)
        setWorkspaceRaw(normalized)
        setEngine(nextEngine)
        if (normalized.active_tab_id && normalized.tabs.some((tab) => tab.id === normalized.active_tab_id)) {
          setActiveView(normalized.active_tab_id)
        } else if (normalized.tabs[0]) {
          setActiveView(normalized.tabs[0].id)
        } else {
          setActiveView(FAVORITES_TAB)
        }
      })
      .catch((reason) => setEngine({ available: false, state: 'error', detail: String(reason) }))
  }, [])

  useEffect(() => {
    localStorage.setItem('estarus_lead_notes', JSON.stringify(notes))
  }, [notes])

  useEffect(() => {
    if (!activeJob || !['pending', 'working'].includes(activeJob.status)) return
    const jobID = activeJob.id
    const tabID = activeView === FAVORITES_TAB || activeView === '__new__' ? '' : activeView
    if (!tabID) return

    const timer = window.setInterval(async () => {
      const bridge = getBridge()
      if (!bridge) return
      try {
        const job = await bridge.GetLeadJob(jobID)
        setActiveJob(job)
        const result = await bridge.GetLeadJobPlaces(jobID)
        const snap = await bridge.GetLeadWorkspace()
        const current = snap.tabs.find((tab) => tab.id === tabID)
        if (!current) return
        const next = await bridge.UpsertLeadSearchTab({
          ...current,
          job_id: job.id,
          status: job.status,
          places: result?.length ? result : current.places || [],
        })
        setWorkspace(next)
      } catch (reason) {
        setError(String(reason))
      }
    }, 1800)
    return () => window.clearInterval(timer)
  }, [activeJob?.id, activeJob?.status, activeView])

  const filteredPlaces = useMemo(() => places.filter((place) => {
    if (filter === 'without-web') return !place.website
    if (filter === 'with-web') return Boolean(place.website)
    if (filter === 'with-email') return (place.emails?.length || 0) > 0
    return true
  }), [filter, places])

  const choosePlace = (place: LeadPlace) => {
    const key = placeKey(place)
    setSelectedKey(key)
    cardRefs.current[key]?.scrollIntoView({ behavior: 'smooth', block: 'center' })
  }

  const selectView = async (view: ActiveView) => {
    setActiveView(view)
    setFilter('all')
    setSelectedKey('')
    setActiveJob(null)
    const bridge = getBridge()
    if (!bridge) return
    try {
      if (view === FAVORITES_TAB) {
        const next = await bridge.SetLeadActiveTab('')
        setWorkspace(next)
      } else {
        const next = await bridge.SetLeadActiveTab(view)
        setWorkspace(next)
        const tab = next.tabs.find((item) => item.id === view)
        if (tab?.job_id && tab.status !== 'ok') {
          const job = await bridge.GetLeadJob(tab.job_id)
          setActiveJob(job)
        }
      }
    } catch (reason) {
      setError(String(reason))
    }
  }

  const locate = async () => {
    if (!location.trim()) return
    setSearchingLocation(true)
    setError('')
    try {
      const response = await fetch(`https://nominatim.openstreetmap.org/search?format=json&limit=1&q=${encodeURIComponent(location)}`)
      const data = await response.json()
      if (!data[0]) throw new Error('No se ha encontrado esa ubicación.')
      setCenter({ lat: Number(data[0].lat), lon: Number(data[0].lon) })
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : 'No se pudo localizar la zona.')
    } finally {
      setSearchingLocation(false)
    }
  }

  const previewExpansion = async () => {
    const bridge = getBridge()
    if (!bridge || !terms.trim()) return
    setError('')
    try {
      const next = await bridge.ExpandLeadKeywords(terms)
      setExpanded(next)
    } catch (reason) {
      setError(String(reason))
    }
  }

  const startSearch = async (overrides?: {
    terms?: string
    location?: string
    radiusKm?: number
    center?: { lat: number; lon: number }
    language?: string
    findEmails?: boolean
  }) => {
    const bridge = getBridge()
    if (!bridge) {
      setError('Abre esta función desde Estarus.exe para utilizar el motor integrado.')
      return
    }
    const searchTerms = (overrides?.terms ?? terms).trim()
    const searchLocation = (overrides?.location ?? location).trim()
    const searchRadius = overrides?.radiusKm ?? radiusKm
    const searchCenter = overrides?.center ?? center
    const searchLang = overrides?.language ?? language
    const searchEmails = overrides?.findEmails ?? findEmails
    if (!searchTerms) {
      setError('Escribe al menos un término de búsqueda.')
      return
    }
    setStartingJob(true)
    setError('')
    try {
      const expansion = await bridge.ExpandLeadKeywords(searchTerms)
      setExpanded(expansion)
      const keywords = expansion.keywords.length ? expansion.keywords : searchTerms.split(/[,\n]/).map((item) => item.trim()).filter(Boolean)
      const title = `${keywords[0]} · ${searchLocation || 'zona seleccionada'}`
      const job = await bridge.StartLeadSearch({
        name: title,
        keywords,
        lang: searchLang,
        lat: searchCenter.lat.toFixed(6),
        lon: searchCenter.lon.toFixed(6),
        radius: Math.round(searchRadius * 1000),
        zoom: searchRadius > 20 ? 11 : searchRadius > 8 ? 12 : searchRadius > 3 ? 13 : 14,
        depth: searchEmails ? 2 : 1,
        email: searchEmails,
      })
      const next = await bridge.UpsertLeadSearchTab({
        id: '',
        title,
        job_id: job.id,
        location: searchLocation,
        keywords,
        expanded_terms: expansion.keywords,
        status: job.status || 'pending',
        places: [],
        created_at: '',
        updated_at: '',
      })
      setWorkspace(next)
      const created = next.tabs[0]
      if (created) {
        setActiveView(created.id)
        setActiveJob(job)
      }
      setEngine({ available: true, state: 'ready', detail: 'Motor local conectado' })
    } catch (reason) {
      setError(String(reason))
    } finally {
      setStartingJob(false)
    }
  }

  useEffect(() => {
    if (pendingHandled.current) return
    const raw = sessionStorage.getItem('estarus_leads_pending')
    if (!raw) return
    pendingHandled.current = true
    sessionStorage.removeItem('estarus_leads_pending')

    let pending: { terms?: string; location?: string; radiusKm?: number; autoStart?: boolean }
    try {
      pending = JSON.parse(raw)
    } catch {
      return
    }
    if (!pending.terms?.trim()) return

    const nextTerms = pending.terms.trim()
    const nextLocation = (pending.location || 'Madrid').trim()
    const nextRadius = Math.min(100, Math.max(1, Number(pending.radiusKm) || 10))
    setTerms(nextTerms)
    setLocation(nextLocation)
    setRadiusKm(nextRadius)
    setActiveView('__new__')

    if (pending.autoStart === false) return

    ;(async () => {
      let nextCenter = { lat: 40.4168, lon: -3.7038 }
      try {
        setSearchingLocation(true)
        const response = await fetch(`https://nominatim.openstreetmap.org/search?format=json&limit=1&q=${encodeURIComponent(nextLocation)}`)
        const data = await response.json()
        if (data[0]) {
          nextCenter = { lat: Number(data[0].lat), lon: Number(data[0].lon) }
          setCenter(nextCenter)
        }
      } catch {
        // Keep Madrid fallback coordinates.
      } finally {
        setSearchingLocation(false)
      }
      await startSearch({
        terms: nextTerms,
        location: nextLocation,
        radiusKm: nextRadius,
        center: nextCenter,
      })
    })()
  }, [])

  const toggleFavorite = async (place: LeadPlace) => {
    const key = placeKey(place)
    const bridge = getBridge()
    if (!bridge) return
    if (favoriteKeys.has(key)) {
      setConfirmRemove(key)
      return
    }
    try {
      const next = await bridge.SaveLeadFavorite(place, activeView === FAVORITES_TAB ? '' : activeView)
      setWorkspace(next)
    } catch (reason) {
      setError(String(reason))
    }
  }

  const removeFavorite = async (key: string) => {
    const bridge = getBridge()
    if (!bridge) return
    try {
      const next = await bridge.RemoveLeadFavorite(key)
      setWorkspace(next)
      setConfirmRemove('')
    } catch (reason) {
      setError(String(reason))
    }
  }

  const deleteTab = async (tabID: string) => {
    const bridge = getBridge()
    if (!bridge) return
    try {
      const next = await bridge.DeleteLeadSearchTab(tabID)
      setWorkspace(next)
      if (activeView === tabID) {
        setActiveView(next.active_tab_id || FAVORITES_TAB)
        setActiveJob(null)
      }
    } catch (reason) {
      setError(String(reason))
    }
  }

  const progress = activeJob?.status === 'ok' ? 100 : Math.max(0, Math.min(99, activeJob?.progress || 0))
  const isFavorites = activeView === FAVORITES_TAB

  return (
    <div className="leads-view">
      <header className="leads-header">
        <div className="leads-title">
          <span className="page-icon tool-leads"><MapPinned size={26} /></span>
          <div><span>Módulo comercial</span><h1>Mapa comercial</h1><p>Explora una zona, encuentra negocios y organiza tus oportunidades como conversaciones por pestañas.</p></div>
        </div>
        <div className={`engine-pill ${engine.available ? 'online' : ''}`}><i /><span><strong>{engine.available ? 'Motor conectado' : 'Motor interno'}</strong><small>{engine.detail}</small></span></div>
      </header>

      <div className="lead-tabs">
        <button className={`lead-tab favorites ${isFavorites ? 'active' : ''}`} onClick={() => selectView(FAVORITES_TAB)}>
          <Heart size={14} fill={isFavorites ? 'currentColor' : 'none'} /> Favoritos <b>{workspace.favorites.length}</b>
        </button>
        {workspace.tabs.map((tab) => (
          <button key={tab.id} className={`lead-tab ${activeView === tab.id ? 'active' : ''}`} onClick={() => selectView(tab.id)}>
            <span>{tab.title}</span>
            <i onClick={(event) => { event.stopPropagation(); void deleteTab(tab.id) }} title="Cerrar pestaña"><X size={12} /></i>
          </button>
        ))}
        <button className="lead-tab new" onClick={() => { void (async () => {
          setActiveView('__new__')
          setActiveJob(null)
          setFilter('all')
          setExpanded(null)
          const bridge = getBridge()
          if (bridge) {
            try { setWorkspace(await bridge.SetLeadActiveTab('')) } catch { /* ignore */ }
          }
        })() }} title="Nueva búsqueda"><Plus size={15} /></button>
      </div>

      <div className="leads-workspace">
        <aside className="lead-search-panel">
          <div className="lead-panel-title"><span>01</span><div><strong>{isFavorites ? 'Favoritos' : 'Nueva búsqueda'}</strong><small>{isFavorites ? 'Negocios guardados en este equipo' : 'Configura el sector y la zona'}</small></div></div>

          {isFavorites ? (
            <div className="favorites-intro">
              <Heart size={22} />
              <p>Aquí solo aparecen negocios marcados como favoritos. Se conservan aunque cierres Estarus o cambies de búsqueda.</p>
            </div>
          ) : (
            <>
              <label className="lead-field">
                <span>Sector o término <CircleHelp size={14} /></span>
                <textarea value={terms} onChange={(event) => setTerms(event.target.value)} rows={3} placeholder="peluquería" />
                <small>La IA ampliará el sector (p. ej. barbería, estética…) para una búsqueda más completa.</small>
              </label>
              <button className="expand-keywords" onClick={previewExpansion} disabled={!terms.trim()}><Sparkles size={15} /> Ampliar términos con IA</button>
              {expanded && (
                <div className="expanded-keywords">
                  <small>{expanded.message}</small>
                  <div>{expanded.keywords.map((keyword) => <span key={keyword}>{keyword}</span>)}</div>
                </div>
              )}

              <label className="lead-field">
                <span>Ciudad o zona</span>
                <div className="location-input"><MapPin size={17} /><input value={location} onChange={(event) => setLocation(event.target.value)} onKeyDown={(event) => event.key === 'Enter' && locate()} /><button onClick={locate} aria-label="Localizar zona"><LocateFixed size={17} /></button></div>
              </label>

              <div className="radius-control">
                <div><span>Radio de búsqueda</span><strong>{radiusKm} km</strong></div>
                <input type="range" min="1" max="100" step="1" value={radiusKm} onChange={(event) => setRadiusKm(Number(event.target.value))} />
                <div className="range-labels"><span>1 km</span><span>100 km</span></div>
              </div>

              <button className={`email-option ${findEmails ? 'enabled' : ''}`} onClick={() => setFindEmails(!findEmails)}>
                <span className="check-box">{findEmails && <span>✓</span>}</span>
                <span><strong>Buscar correos públicos</strong><small>Visita las webs de los negocios (tarda más, pero muestra correos).</small></span>
                <AtSign size={19} />
              </button>

              <button className="advanced-trigger" onClick={() => setAdvancedOpen(!advancedOpen)}><SlidersHorizontal size={16} /> Ajustes avanzados <ChevronRight className={advancedOpen ? 'rotated' : ''} size={16} /></button>
              {advancedOpen && (
                <div className="advanced-fields">
                  <label><span>Idioma</span><select value={language} onChange={(event) => setLanguage(event.target.value)}><option value="es">Español</option><option value="en">Inglés</option></select></label>
                  <div><span>Centro exacto</span><small>{center.lat.toFixed(5)}, {center.lon.toFixed(5)}</small></div>
                </div>
              )}

              {error && <div className="lead-error">{error}</div>}
              <button className="start-lead-search" disabled={startingJob || searchingLocation} onClick={() => { void startSearch() }}>
                {startingJob ? <ThinkingOrb state="working" size={64} theme="dark" /> : <Search size={19} />}
                <span><strong>{startingJob ? 'Preparando búsqueda…' : 'Explorar negocios'}</strong><small>Se abrirá como una pestaña guardada</small></span>
              </button>
            </>
          )}
        </aside>

        <section className="lead-map-area">
          <MapContainer center={madrid} zoom={12} zoomControl attributionControl className="native-lead-map">
            {/* Esri World Street Map: mapas base CARTO exigen API key desde 2025
                («API KEY REQUIRED») y tile.openstreetmap.org bloquea apps de
                escritorio (403 usage policy). Esri permite uso en apps con
                atribución y es un mapa EN COLOR estilo Google Maps. */}
            <TileLayer
              attribution="Esri, HERE, Garmin, FAO, USGS, NGA &copy; OpenStreetMap contributors"
              url="https://server.arcgisonline.com/ArcGIS/rest/services/World_Street_Map/MapServer/tile/{z}/{y}/{x}"
            />
            <MapResizeFixer />
            <RecenterMap center={[center.lat, center.lon]} />
            <MapInteraction onCenter={(lat, lon) => setCenter({ lat, lon })} />
            {!isFavorites && <Circle center={[center.lat, center.lon]} radius={radiusKm * 1000} pathOptions={{ color: cssVar('--accent-bright', '#9d8aff'), fillColor: cssVar('--tool-leads', cssVar('--violet', '#8c72ff')), fillOpacity: 0.11, weight: 2 }} />}
            {!isFavorites && (
              <CircleMarker center={[center.lat, center.lon]} radius={9} pathOptions={{ color: '#fff', weight: 3, fillColor: cssVar('--tool-leads', cssVar('--violet', '#8c72ff')), fillOpacity: 1 }}>
                <Tooltip direction="top" opacity={1}>Centro de búsqueda · {radiusKm} km</Tooltip>
              </CircleMarker>
            )}
            {filteredPlaces.map((place) => <BusinessMarker key={placeKey(place)} place={place} selected={selectedKey === placeKey(place)} onSelect={() => choosePlace(place)} />)}
          </MapContainer>
          <div className="map-help"><LocateFixed size={16} /><span>{isFavorites ? 'Mapa de tus favoritos guardados' : 'Haz clic en el mapa para mover el centro del círculo'}</span></div>

          {activeJob && activeJob.status !== 'ok' && !isFavorites && (
            <div className="search-progress-card">
              <ThinkingOrb state="working" size={64} theme="dark" />
              <div><span>Explorando la zona</span><strong>{activeJob.name}</strong><div className="progress-track"><i style={{ width: `${progress}%` }} /></div><small>{progress}% · {activeJob.places_found || 0} negocios · {findEmails ? 'incluyendo correos' : 'sin extracción de correos'}</small></div>
            </div>
          )}
        </section>

        <aside className="lead-results-panel">
          <div className="results-heading">
            <div><span>02</span><div><strong>{isFavorites ? 'Favoritos' : 'Resultados'}</strong><small>{filteredPlaces.length} de {places.length} negocios</small></div></div>
          </div>

          <div className="result-filters">
            <button className={filter === 'all' ? 'active' : ''} onClick={() => setFilter('all')}>Todos</button>
            <button className={filter === 'without-web' ? 'active' : ''} onClick={() => setFilter('without-web')}>Sin web</button>
            <button className={filter === 'with-web' ? 'active' : ''} onClick={() => setFilter('with-web')}>Con web</button>
            <button className={filter === 'with-email' ? 'active' : ''} onClick={() => setFilter('with-email')}><AtSign size={14} /> Con correo</button>
          </div>

          <div className="result-list">
            {!filteredPlaces.length && (
              <div className="empty-results"><MapPinned size={31} /><strong>{places.length ? 'No hay negocios en este filtro' : isFavorites ? 'Aún no hay favoritos' : 'La zona está preparada'}</strong><p>{places.length ? 'Cambia el filtro para ver otros resultados.' : isFavorites ? 'Marca negocios con el corazón desde cualquier búsqueda.' : 'Inicia una búsqueda; se guardará como pestaña.'}</p></div>
            )}
            {filteredPlaces.map((place) => {
              const key = placeKey(place)
              const images = livePhotos(key, place)
              const emails = (place.emails || []).map((item) => String(item || '').trim()).filter(Boolean)
              return (
                <div
                  key={key}
                  ref={(node) => { cardRefs.current[key] = node }}
                  className={`business-card ${selectedKey === key ? 'selected' : ''}`}
                  role="button"
                  tabIndex={0}
                  onClick={() => { setSelectedKey(key); setCenter({ lat: place.latitude, lon: place.longitude }) }}
                  onKeyDown={(event) => {
                    if (event.key === 'Enter' || event.key === ' ') {
                      event.preventDefault()
                      setSelectedKey(key)
                      setCenter({ lat: place.latitude, lon: place.longitude })
                    }
                  }}
                >
                  <div className="business-card-top">
                    <span className="business-avatar">{images[0] ? <img src={images[0]} alt="" onError={() => markPhotoDead(key, images[0])} /> : <MapPin size={20} />}</span>
                    <span className="business-title"><strong>{place.title}</strong><small>{place.category || 'Negocio local'}</small></span>
                    <span className="rating"><Star size={13} /> {place.review_rating || '—'}</span>
                  </div>
                  <span className="business-address"><MapPin size={14} /> {place.address || 'Dirección no disponible'}</span>
                  <div className="business-tags">
                    <span className={place.website ? 'has-web' : 'no-web'}><Globe2 size={13} /> {place.website ? 'Con web' : 'Sin web'}</span>
                    {emails.length > 0 && <span className="has-email"><AtSign size={13} /> {emails.length} correo{emails.length > 1 ? 's' : ''}</span>}
                    {place.phone && <span><Phone size={13} /> {place.phone}</span>}
                  </div>
                  <div className="business-emails">
                    {emails.length ? emails.map((email) => (
                      <button
                        key={email}
                        type="button"
                        className="email-chip"
                        title={email}
                        onClick={(event) => {
                          event.stopPropagation()
                          window.open(`mailto:${email}`, '_blank')
                        }}
                      >
                        <AtSign size={12} /> {email}
                      </button>
                    )) : <span className="email-chip muted">Sin correo</span>}
                  </div>
                  {images.length > 0 && (
                    <div className="business-images">
                      {images.slice(0, 3).map((image, index) => <img key={image} src={image} alt={`${place.title} ${index + 1}`} onError={() => markPhotoDead(key, image)} onClick={(event) => { event.stopPropagation(); setPhotoTarget({ place, index }) }} />)}
                    </div>
                  )}
                  <div className="business-actions">
                    <span onClick={(event) => { event.stopPropagation(); void toggleFavorite(place) }} className={favoriteKeys.has(key) ? 'saved' : ''}><Heart size={15} fill={favoriteKeys.has(key) ? 'currentColor' : 'none'} /> {favoriteKeys.has(key) ? 'Guardado' : 'Favorito'}</span>
                    <span onClick={(event) => { event.stopPropagation(); setNoteTarget(place) }}><NotebookPen size={15} /> {notes[key] ? 'Editar nota' : 'Añadir nota'}</span>
                    {place.link && <span onClick={(event) => { event.stopPropagation(); window.open(place.link, '_blank') }}><ExternalLink size={15} /> Maps</span>}
                  </div>
                </div>
              )
            })}
          </div>
        </aside>
      </div>

      {confirmRemove && (
        <div className="native-modal-backdrop">
          <div className="confirm-dialog"><span className="danger-heart"><Heart size={22} /></span><h3>¿Quitar de favoritos?</h3><p>Dejará de aparecer en la pestaña Favoritos, pero seguirá en su búsqueda original si la conservas.</p><div><button onClick={() => setConfirmRemove('')}>Cancelar</button><button className="danger" onClick={() => void removeFavorite(confirmRemove)}>Sí, quitar favorito</button></div></div>
        </div>
      )}

      {noteTarget && (
        <div className="native-modal-backdrop" onMouseDown={(event) => event.target === event.currentTarget && setNoteTarget(null)}>
          <div className="note-dialog"><header><div><span>Nota privada</span><h3>{noteTarget.title}</h3></div><button onClick={() => setNoteTarget(null)}><X size={18} /></button></header><textarea autoFocus rows={7} value={notes[placeKey(noteTarget)] || ''} onChange={(event) => setNotes((current) => ({ ...current, [placeKey(noteTarget)]: event.target.value }))} placeholder="Escribe aquí cualquier detalle comercial, seguimiento o recordatorio…" /><div><small>Se guarda automáticamente en este equipo.</small><button onClick={() => setNoteTarget(null)}>Guardar nota</button></div></div>
        </div>
      )}

      {photoTarget && (() => {
        const placeKey2 = placeKey(photoTarget.place)
        const images = (photoTarget.place.images?.length ? photoTarget.place.images : [photoTarget.place.thumbnail]).filter(Boolean).filter((url) => !deadPhotos.has(`${placeKey2}|${url}`))
        const index = Math.min(photoTarget.index, images.length - 1)
        return (
          <div className="photo-viewer" onMouseDown={(event) => event.target === event.currentTarget && setPhotoTarget(null)}>
            <header><div><ImageIcon size={18} /><span><strong>{photoTarget.place.title}</strong><small>{index + 1} de {images.length}</small></span></div><button onClick={() => setPhotoTarget(null)}><X size={20} /></button></header>
            <img src={images[index]} alt={photoTarget.place.title} onError={() => { if (images.length === 1) setPhotoTarget(null); else markPhotoDead(placeKey2, images[index]) }} />
            {images.length > 1 && <><button className="photo-prev" onClick={() => setPhotoTarget({ ...photoTarget, index: (index - 1 + images.length) % images.length })}><ChevronLeft size={26} /></button><button className="photo-next" onClick={() => setPhotoTarget({ ...photoTarget, index: (index + 1) % images.length })}><ChevronRight size={26} /></button></>}
          </div>
        )
      })()}
    </div>
  )
}
