/**
 * Renderizador WebGL de la Constelación 3D. Dibuja en un canvas transparente
 * sobre el fondo de nieblas CSS (luz aditiva premultiplicada) y proyecta las
 * estrellas a coordenadas de pantalla para que el componente pinte etiquetas
 * y retículas en un canvas 2D superpuesto. La cámara es orbital con inercia
 * suave: arrastrar orbita, la rueda acerca, el botón derecho desplaza y el
 * doble clic viaja hasta una estrella.
 */

import {
  fitDistance,
  lookAt,
  mat4Multiply,
  orbitEye,
  perspective,
  projectPoint,
  type Mat4,
  type Scene3D,
} from '../core/stellar3d'

const STAR_VS = `
attribute vec3 aPos;
attribute vec3 aColor;
attribute vec3 aMeta;   // tamaño base, fase, velocidad de titileo
attribute float aAlpha; // alfa dinámico (atenuación por búsqueda/foco)
uniform mat4 uVP;
uniform float uTime;
uniform float uDpr;
uniform float uSizeBoost;
uniform float uFogNear;
uniform float uFogFar;
varying vec3 vColor;
varying float vAlpha;
varying float vTwinkle;
void main() {
  vec4 clip = uVP * vec4(aPos, 1.0);
  gl_Position = clip;
  float depth = max(1.0, clip.w);
  vTwinkle = 0.8 + 0.2 * sin(uTime * aMeta.z + aMeta.y);
  // Atenuación perspectiva suavizada (exponente < 1): da profundidad sin
  // convertir en motas las estrellas lejanas del encuadre general.
  gl_PointSize = clamp(aMeta.x * uSizeBoost * uDpr * pow(900.0 / depth, 0.55), 1.25, 130.0);
  float fog = clamp((uFogFar - depth) / max(1.0, uFogFar - uFogNear), 0.0, 1.0);
  vColor = aColor;
  vAlpha = aAlpha * (0.25 + 0.75 * fog);
}
`

const STAR_FS = `
precision mediump float;
varying vec3 vColor;
varying float vAlpha;
varying float vTwinkle;
uniform float uFlare;
void main() {
  vec2 uv = gl_PointCoord * 2.0 - 1.0;
  float d = dot(uv, uv);
  if (d > 1.0) discard;
  float core = exp(-d * 9.0);
  float halo = exp(-d * 2.2) * 0.42;
  float cross = uFlare * (exp(-abs(uv.x) * 18.0) + exp(-abs(uv.y) * 18.0)) * 0.55;
  float a = (core + halo + cross) * vAlpha * vTwinkle;
  vec3 col = mix(vColor, vec3(1.0), min(1.0, core * 0.55 + uFlare * 0.3));
  gl_FragColor = vec4(col * a, a);
}
`

const EDGE_VS = `
attribute vec3 aPos;
attribute vec3 aColor;
attribute vec2 aTS;     // t a lo largo del hilo, semilla del pulso
attribute float aAlpha; // alfa dinámico por hilo
uniform mat4 uVP;
uniform float uTime;
uniform vec3 uFocusPos;
uniform float uFocusActive;
varying vec3 vColor;
varying float vAlpha;
void main() {
  gl_Position = uVP * vec4(aPos, 1.0);
  float nearFocus = uFocusActive * (1.0 - smoothstep(120.0, 520.0, distance(aPos, uFocusPos)));
  float speed = 0.09 + fract(aTS.y * 0.6180339887) * 0.14;
  float pulse = fract(uTime * speed + aTS.y);
  float pulseGlow = exp(-pow((aTS.x - pulse) * 5.5, 2.0)) * nearFocus;
  vColor = aColor;
  vAlpha = aAlpha * (0.55 + nearFocus * 1.1) + pulseGlow * 0.9;
}
`

const EDGE_FS = `
precision mediump float;
varying vec3 vColor;
varying float vAlpha;
void main() {
  gl_FragColor = vec4(vColor * vAlpha, vAlpha);
}
`

function compile(gl: WebGLRenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type)!
  gl.shaderSource(shader, source)
  gl.compileShader(shader)
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    throw new Error(`shader: ${gl.getShaderInfoLog(shader) || 'sin detalle'}`)
  }
  return shader
}

function program(gl: WebGLRenderingContext, vsSource: string, fsSource: string): WebGLProgram {
  const program = gl.createProgram()!
  gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vsSource))
  gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fsSource))
  gl.linkProgram(program)
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
    throw new Error(`programa: ${gl.getProgramInfoLog(program) || 'sin detalle'}`)
  }
  return program
}

function makeBuffer(gl: WebGLRenderingContext, data: ArrayBufferView, dynamic = false): WebGLBuffer {
  const buffer = gl.createBuffer()!
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
  gl.bufferData(gl.ARRAY_BUFFER, data, dynamic ? gl.DYNAMIC_DRAW : gl.STATIC_DRAW)
  return buffer
}

type StarUniforms = {
  vp: WebGLUniformLocation | null
  time: WebGLUniformLocation | null
  dpr: WebGLUniformLocation | null
  sizeBoost: WebGLUniformLocation | null
  fogNear: WebGLUniformLocation | null
  fogFar: WebGLUniformLocation | null
  flare: WebGLUniformLocation | null
}

export type RenderOptions = {
  /** Alfa 0..1 de cada estrella este fotograma (búsqueda, foco, vecinos). */
  dim: (index: number) => number
  /** Índice de la estrella enfocada (hover o selección), o -1. */
  focusIndex: number
}

export class NebulaRenderer {
  readonly cssWidth = { value: 1 }
  readonly cssHeight = { value: 1 }
  /** Proyección en píxeles CSS por estrella: x, y, profundidad (≤0 = detrás). */
  screen: Float32Array = new Float32Array(0)

  private autoRotate = true

  private gl: WebGLRenderingContext
  private starProg: WebGLProgram
  private edgeProg: WebGLProgram
  private starU: StarUniforms
  private edgeU: {
    vp: WebGLUniformLocation | null
    time: WebGLUniformLocation | null
    focusPos: WebGLUniformLocation | null
    focusActive: WebGLUniformLocation | null
  }
  private buffers: WebGLBuffer[] = []
  private sceneBuffers: WebGLBuffer[] = []
  private starCount = 0
  private edgeVertexCount = 0
  private starAlpha: Float32Array = new Float32Array(0)
  private edgeAlpha: Float32Array = new Float32Array(0)
  private dustCount = 0
  private scene: Scene3D | null = null
  private fov = (50 * Math.PI) / 180
  private vp: Mat4 = new Float32Array(16)
  private dpr = 1
  // Cámara: estado actual y objetivo (la actual persigue al objetivo).
  private cur = { yaw: 0.55, pitch: 0.62, dist: 1400, target: [0, 0, 0] as [number, number, number] }
  private goal = { yaw: 0.55, pitch: 0.62, dist: 1400, target: [0, 0, 0] as [number, number, number] }
  private spinHoldUntil = 0

  constructor(private glCanvas: HTMLCanvasElement, private overlay: HTMLCanvasElement) {
    const gl = (glCanvas.getContext('webgl', { alpha: true, antialias: false, premultipliedAlpha: true, powerPreference: 'high-performance' })
      || glCanvas.getContext('experimental-webgl')) as WebGLRenderingContext | null
    if (!gl) throw new Error('WebGL no disponible')
    this.gl = gl
    this.starProg = program(gl, STAR_VS, STAR_FS)
    this.edgeProg = program(gl, EDGE_VS, EDGE_FS)
    const uniform = (p: WebGLProgram, name: string) => gl.getUniformLocation(p, name)
    this.starU = {
      vp: uniform(this.starProg, 'uVP'),
      time: uniform(this.starProg, 'uTime'),
      dpr: uniform(this.starProg, 'uDpr'),
      sizeBoost: uniform(this.starProg, 'uSizeBoost'),
      fogNear: uniform(this.starProg, 'uFogNear'),
      fogFar: uniform(this.starProg, 'uFogFar'),
      flare: uniform(this.starProg, 'uFlare'),
    }
    this.edgeU = {
      vp: uniform(this.edgeProg, 'uVP'),
      time: uniform(this.edgeProg, 'uTime'),
      focusPos: uniform(this.edgeProg, 'uFocusPos'),
      focusActive: uniform(this.edgeProg, 'uFocusActive'),
    }
    gl.enable(gl.BLEND)
    gl.blendFunc(gl.ONE, gl.ONE_MINUS_SRC_ALPHA)
    gl.disable(gl.DEPTH_TEST)
    this.buildDust()
  }

  /** Polvo lejano sobre una esfera enorme: paralaje puro al orbitar. */
  private buildDust() {
    const gl = this.gl
    const count = 420
    this.dustCount = count
    const positions = new Float32Array(count * 3)
    const colors = new Float32Array(count * 3)
    const meta = new Float32Array(count * 3)
    const alpha = new Float32Array(count)
    let seed = 424241
    const rnd = () => {
      seed = (seed * 16807) % 2147483647
      return seed / 2147483647
    }
    for (let i = 0; i < count; i++) {
      const y = 1 - rnd() * 2
      const flat = Math.sqrt(Math.max(0, 1 - y * y))
      const theta = rnd() * Math.PI * 2
      const r = 5200 + rnd() * 900
      positions[i * 3] = Math.cos(theta) * flat * r
      positions[i * 3 + 1] = y * r
      positions[i * 3 + 2] = Math.sin(theta) * flat * r
      const blue = 0.72 + rnd() * 0.28
      colors[i * 3] = 0.82 * blue
      colors[i * 3 + 1] = 0.87 * blue
      colors[i * 3 + 2] = blue
      meta[i * 3] = 2.2 + rnd() * 2.8
      meta[i * 3 + 1] = rnd() * Math.PI * 2
      meta[i * 3 + 2] = 0.3 + rnd() * 1.3
      alpha[i] = 0.2 + rnd() * 0.32
    }
    this.buffers.push(
      makeBuffer(gl, positions), makeBuffer(gl, colors), makeBuffer(gl, meta), makeBuffer(gl, alpha),
    )
    this.dustBuffers = { pos: this.buffers[this.buffers.length - 4], color: this.buffers[this.buffers.length - 3], meta: this.buffers[this.buffers.length - 2], alpha: this.buffers[this.buffers.length - 1] }
  }

  private dustBuffers!: { pos: WebGLBuffer; color: WebGLBuffer; meta: WebGLBuffer; alpha: WebGLBuffer }

  setAutoRotate(value: boolean) {
    this.autoRotate = value
  }

  setScene(scene: Scene3D | null) {
    const gl = this.gl
    for (const buffer of this.sceneBuffers) gl.deleteBuffer(buffer)
    this.sceneBuffers = []
    this.scene = scene
    if (!scene) {
      this.starCount = 0
      this.edgeVertexCount = 0
      this.screen = new Float32Array(0)
      return
    }
    this.starCount = scene.stars.length
    this.edgeVertexCount = scene.edges.length * 2
    this.starAlpha = new Float32Array(this.starCount)
    this.edgeAlpha = new Float32Array(this.edgeVertexCount)
    this.screen = new Float32Array(this.starCount * 3)
    this.starBuffers = {
      pos: makeBuffer(gl, scene.positions),
      color: makeBuffer(gl, scene.colors),
      meta: makeBuffer(gl, scene.starMeta),
      alpha: makeBuffer(gl, this.starAlpha, true),
    }
    this.edgeBuffers = {
      pos: makeBuffer(gl, scene.edgeEndpoints),
      color: makeBuffer(gl, scene.edgeColors),
      ts: makeBuffer(gl, scene.edgeStatic),
      alpha: makeBuffer(gl, this.edgeAlpha, true),
    }
    this.buffers.push(
      this.starBuffers.pos, this.starBuffers.color, this.starBuffers.meta, this.starBuffers.alpha,
      this.edgeBuffers.pos, this.edgeBuffers.color, this.edgeBuffers.ts, this.edgeBuffers.alpha,
    )
    this.sceneBuffers.push(
      this.starBuffers.pos, this.starBuffers.color, this.starBuffers.meta, this.starBuffers.alpha,
      this.edgeBuffers.pos, this.edgeBuffers.color, this.edgeBuffers.ts, this.edgeBuffers.alpha,
    )
  }

  private starBuffers!: { pos: WebGLBuffer; color: WebGLBuffer; meta: WebGLBuffer; alpha: WebGLBuffer }
  private edgeBuffers!: { pos: WebGLBuffer; color: WebGLBuffer; ts: WebGLBuffer; alpha: WebGLBuffer }

  resize(cssWidth: number, cssHeight: number, dpr: number) {
    this.cssWidth.value = Math.max(1, cssWidth)
    this.cssHeight.value = Math.max(1, cssHeight)
    this.dpr = dpr
    for (const canvas of [this.glCanvas, this.overlay]) {
      canvas.width = Math.max(1, Math.round(this.cssWidth.value * dpr))
      canvas.height = Math.max(1, Math.round(this.cssHeight.value * dpr))
      canvas.style.width = `${this.cssWidth.value}px`
      canvas.style.height = `${this.cssHeight.value}px`
    }
    this.gl.viewport(0, 0, this.glCanvas.width, this.glCanvas.height)
  }

  /* ── cámara ─────────────────────────────────────────────────────────── */

  orbitBy(dx: number, dy: number) {
    // Semántica de «agarrar» el mapa: el cielo sigue al puntero. Arrastrar a
    // la izquierda gira la galaxia a la izquierda, y la rueda hacia arriba
    // acerca (el zoom se invierte en el manejador de wheel).
    this.goal.yaw -= dx * 0.0042
    this.goal.pitch = Math.max(-1.45, Math.min(1.45, this.goal.pitch + dy * 0.0042))
    this.spinHoldUntil = performance.now() / 1000 + 2.5
  }

  panBy(dx: number, dy: number) {
    const { yaw, pitch, dist } = this.cur
    const s = dist * 0.0012
    const cy = Math.cos(yaw)
    const sy = Math.sin(yaw)
    const cp = Math.cos(pitch)
    const sp = Math.sin(pitch)
    // Laterales de la cámara: right = (cy, 0, -sy), up = (-sp·sy, cp, -sp·cy).
    this.goal.target = [
      this.goal.target[0] + (-dx * s) * cy + (dy * s) * (-sp * sy),
      this.goal.target[1] + (dy * s) * cp,
      this.goal.target[2] + (-dx * s) * -sy + (dy * s) * (-sp * cy),
    ]
    this.spinHoldUntil = performance.now() / 1000 + 2.5
  }

  zoomBy(factor: number) {
    this.goal.dist = Math.max(150, Math.min(4600, this.goal.dist * factor))
  }

  focusOn(index: number) {
    const star = this.scene?.stars[index]
    if (!star) return
    this.goal.target = [star.x, star.y, star.z]
    this.goal.dist = Math.max(240, Math.min(this.cur.dist, 460))
    this.spinHoldUntil = performance.now() / 1000 + 3.5
  }

  resetView() {
    const scene = this.scene
    if (!scene || !scene.stars.length) return
    this.goal.target = [scene.centroid[0], scene.centroid[1], scene.centroid[2]]
    this.goal.dist = Math.max(420, Math.min(4400, fitDistance(scene.radius, this.fov)))
    this.goal.yaw = 0.55
    this.goal.pitch = 0.62
    this.spinHoldUntil = performance.now() / 1000 + 1.5
  }

  get distance() {
    return this.cur.dist
  }

  project(x: number, y: number, z: number) {
    return projectPoint(x, y, z, this.vp, this.cssWidth.value, this.cssHeight.value)
  }

  /** Estrella bajo el puntero (píxeles CSS), o -1. Usa la proyección del último fotograma. */
  pickAt(cssX: number, cssY: number): number {
    const scene = this.scene
    if (!scene) return -1
    let best = -1
    let bestDist = Infinity
    for (let i = 0; i < scene.stars.length; i++) {
      const depth = this.screen[i * 3 + 2]
      if (depth <= 0) continue
      const dx = this.screen[i * 3] - cssX
      const dy = this.screen[i * 3 + 1] - cssY
      const d = Math.hypot(dx, dy)
      const radius = Math.max(9, scene.stars[i].r * Math.pow(900 / depth, 0.55))
      if (d < radius && d < bestDist) {
        best = i
        bestDist = d
      }
    }
    return best
  }

  /* ── fotograma ──────────────────────────────────────────────────────── */

  render(time: number, dt: number, opts: RenderOptions) {
    const gl = this.gl
    const { value: w } = this.cssWidth
    const { value: h } = this.cssHeight
    if (w < 4 || h < 4) return

    // Auto-giro pausado mientras el usuario maneja la cámara o acaba de viajar.
    if (this.autoRotate && time > this.spinHoldUntil) {
      this.goal.yaw += dt * 0.032
    }
    const k = 1 - Math.exp(-dt * 8)
    this.cur.yaw += (this.goal.yaw - this.cur.yaw) * k
    this.cur.pitch += (this.goal.pitch - this.cur.pitch) * k
    this.cur.dist += (this.goal.dist - this.cur.dist) * k
    for (let i = 0; i < 3; i++) {
      this.cur.target[i] += (this.goal.target[i] - this.cur.target[i]) * k
    }

    const eye = orbitEye(this.cur.target, this.cur.yaw, this.cur.pitch, this.cur.dist)
    this.vp = mat4Multiply(
      perspective(this.fov, w / h, 8, 22000),
      lookAt(eye, this.cur.target, [0, 1, 0]),
    )

    gl.clearColor(0, 0, 0, 0)
    gl.clear(gl.COLOR_BUFFER_BIT)
    if (!this.scene || !this.starCount) {
      this.projectAll()
      return
    }

    // Polvo (parpadeo lejano, sin niebla).
    gl.useProgram(this.starProg)
    gl.uniformMatrix4fv(this.starU.vp, false, this.vp)
    gl.uniform1f(this.starU.time, time)
    gl.uniform1f(this.starU.dpr, this.dpr)
    gl.uniform1f(this.starU.fogNear, 1e8)
    gl.uniform1f(this.starU.fogFar, 2e8)
    gl.uniform1f(this.starU.flare, 0)
    gl.uniform1f(this.starU.sizeBoost, 1)
    this.bindStar(this.dustBuffers)
    gl.drawArrays(gl.POINTS, 0, this.dustCount)

    // Hilos: alfa por hilo según la atenuación de sus dos extremos, más un
    // apagado por longitud — los puentes largos entre constelaciones estorban
    // menos que los hilos cortos que tejen cada constelación.
    const focusIndex = opts.focusIndex
    const focusStar = focusIndex >= 0 ? this.scene.stars[focusIndex] : null
    for (let e = 0; e < this.scene.edges.length; e++) {
      const [ai, bi] = this.scene.edges[e]
      const length = Math.hypot(
        this.scene.positions[bi * 3] - this.scene.positions[ai * 3],
        this.scene.positions[bi * 3 + 1] - this.scene.positions[ai * 3 + 1],
        this.scene.positions[bi * 3 + 2] - this.scene.positions[ai * 3 + 2],
      )
      const lengthFade = Math.min(1, Math.max(0.22, 340 / Math.max(1, length)))
      const value = Math.min(opts.dim(ai), opts.dim(bi)) * 0.5 * lengthFade
      this.edgeAlpha[e * 2] = value
      this.edgeAlpha[e * 2 + 1] = value
    }
    gl.useProgram(this.edgeProg)
    gl.uniformMatrix4fv(this.edgeU.vp, false, this.vp)
    gl.uniform1f(this.edgeU.time, time)
    gl.uniform3f(this.edgeU.focusPos, focusStar?.x ?? 0, focusStar?.y ?? 0, focusStar?.z ?? 0)
    gl.uniform1f(this.edgeU.focusActive, focusStar ? 1 : 0)
    this.bindEdge()
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.edgeAlpha)
    gl.drawArrays(gl.LINES, 0, this.edgeVertexCount)

    // Estrellas.
    for (let i = 0; i < this.starCount; i++) {
      const star = this.scene.stars[i]
      const recencyAlpha = Math.min(1, 0.7 + 0.3 * star.recency)
      this.starAlpha[i] = recencyAlpha * opts.dim(i)
    }
    gl.useProgram(this.starProg)
    gl.uniformMatrix4fv(this.starU.vp, false, this.vp)
    gl.uniform1f(this.starU.fogNear, 900)
    gl.uniform1f(this.starU.fogFar, 5200)
    gl.uniform1f(this.starU.sizeBoost, 1)
    gl.uniform1f(this.starU.flare, 0)
    this.bindStar(this.starBuffers)
    gl.bufferSubData(gl.ARRAY_BUFFER, 0, this.starAlpha)
    gl.drawArrays(gl.POINTS, 0, this.starCount)

    // Estrella enfocada: destello de cuatro puntas.
    if (focusIndex >= 0) {
      gl.uniform1f(this.starU.sizeBoost, 2.1)
      gl.uniform1f(this.starU.flare, 1)
      gl.drawArrays(gl.POINTS, focusIndex, 1)
    }

    this.projectAll()
  }

  private bindStar(buffers: { pos: WebGLBuffer; color: WebGLBuffer; meta: WebGLBuffer; alpha: WebGLBuffer }) {
    const gl = this.gl
    const bind = (name: string, buffer: WebGLBuffer, size: number) => {
      const location = gl.getAttribLocation(this.starProg, name)
      if (location < 0) return
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, size, gl.FLOAT, false, 0, 0)
    }
    bind('aPos', buffers.pos, 3)
    bind('aColor', buffers.color, 3)
    bind('aMeta', buffers.meta, 3)
    bind('aAlpha', buffers.alpha, 1)
  }

  private bindEdge() {
    const gl = this.gl
    const bind = (name: string, buffer: WebGLBuffer, size: number) => {
      const location = gl.getAttribLocation(this.edgeProg, name)
      if (location < 0) return
      gl.bindBuffer(gl.ARRAY_BUFFER, buffer)
      gl.enableVertexAttribArray(location)
      gl.vertexAttribPointer(location, size, gl.FLOAT, false, 0, 0)
    }
    bind('aPos', this.edgeBuffers.pos, 3)
    bind('aColor', this.edgeBuffers.color, 3)
    bind('aTS', this.edgeBuffers.ts, 2)
    bind('aAlpha', this.edgeBuffers.alpha, 1)
  }

  private projectAll() {
    if (!this.scene) return
    for (let i = 0; i < this.starCount; i++) {
      const p = projectPoint(
        this.scene.positions[i * 3], this.scene.positions[i * 3 + 1], this.scene.positions[i * 3 + 2],
        this.vp, this.cssWidth.value, this.cssHeight.value,
      )
      this.screen[i * 3] = p.behind ? -9999 : p.x
      this.screen[i * 3 + 1] = p.behind ? -9999 : p.y
      this.screen[i * 3 + 2] = p.behind ? -1 : p.depth
    }
  }

  dispose() {
    const gl = this.gl
    for (const buffer of [...this.buffers, ...this.sceneBuffers]) gl.deleteBuffer(buffer)
    this.buffers = []
    this.sceneBuffers = []
    gl.deleteProgram(this.starProg)
    gl.deleteProgram(this.edgeProg)
    const lose = gl.getExtension('WEBGL_lose_context')
    lose?.loseContext()
  }
}
