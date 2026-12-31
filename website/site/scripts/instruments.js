/*
 * Blood-Anything site script.
 *
 * Two systems share this file and nothing else is loaded except Three.js:
 *
 *   1. The ink field (raw WebGL, no library). A fixed, half-resolution canvas
 *      paints a slow domain-warped crimson current behind the whole page. The
 *      pointer bends it locally, a press sends an expanding ripple, and scroll
 *      moves the sampled current. It also feeds the hero's --px / --py custom
 *      properties, which nudge the stamp and the drop. Under reduced motion it
 *      paints one still frame and stops.
 *
 *   2. The 3D instruments (Three.js r169, vendored in vendor/three.module.min.js,
 *      MIT, imported on demand from data-three-src). One renderer and one studio
 *      environment drive the hero's gimbal drop (the full stop of "Prove it")
 *      and the three objects on the instrument shelf. Every colour comes from
 *      the CSS custom properties in styles.css.
 *
 * Micro-interactions:
 *   - hero drop: the pointer over the hero tilts the rig; clicking the drop,
 *     pressing spin, or pressing anywhere else in the hero sets the rings going.
 *   - shelf instruments: pointer x maps to yaw plus a gentle hover drift, the
 *     door hinge swings open, the recorder hub winds; turn buttons step a
 *     quarter turn for touch and keyboard.
 *
 * Loading rules: Three.js is fetched only once a 3D canvas comes near the
 * viewport. Offscreen canvases stop drawing, document.hidden pauses both loops,
 * the shared drawing buffer never reallocates per canvas, and reduced motion
 * holds composed still poses while explicit turns apply instantly. If WebGL is
 * missing the document gets .no-three and CSS emblems hold the layout.
 */
const root = document.documentElement;
const motionQuery = window.matchMedia("(prefers-reduced-motion: reduce)");
const canvases = Array.from(document.querySelectorAll("canvas[data-object]"));
const threeSrc = document.querySelector("[data-three-src]")?.dataset.threeSrc;

/* The ink field is raw WebGL and runs without Three.js, so the atmosphere is
   alive before the library arrives. Three.js owns only the instruments. */
const ink = startInkField();
let dropKicker = null;
let stampTimer = 0;

// A press on the page (not on a control) sends an ink ripple, and inside the
// hero it also slams the stamp and sets the drop turning.
window.addEventListener(
  "pointerdown",
  (event) => {
    if (event.button !== 0) return;
    const target = event.target;
    if (
      target &&
      target.closest &&
      target.closest("a, button, input, select, textarea, summary, [role='tab'], .gate, .hero__drop")
    ) {
      return;
    }
    ink.addWave(event.clientX / Math.max(1, window.innerWidth), 1 - event.clientY / Math.max(1, window.innerHeight));
    const hero = document.querySelector(".hero");
    if (hero && target && hero.contains(target)) {
      hero.classList.remove("is-hit");
      void hero.offsetWidth;
      hero.classList.add("is-hit");
      window.clearTimeout(stampTimer);
      stampTimer = window.setTimeout(() => hero.classList.remove("is-hit"), 560);
      if (typeof dropKicker === "function") dropKicker();
    }
  },
  { passive: true }
);

if (canvases.length > 0 && threeSrc) {
  let started = false;
  const start = () => {
    if (started) return;
    started = true;
    boot(threeSrc).catch((error) => {
      root.classList.add("no-three");
      console.warn("3D exhibits are unavailable:", error);
    });
  };

  // Fetch Three.js when the first exhibit comes near the viewport.
  if (!("IntersectionObserver" in window)) {
    start();
  } else {
    const watcher = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) {
          watcher.disconnect();
          start();
        }
      },
      { rootMargin: "480px 0px" }
    );
    canvases.forEach((canvas) => watcher.observe(canvas));
  }
}

/* --------------------------------------------------------------- ink field */

function startInkField() {
  const canvas = document.getElementById("ink-field");
  const idle = { addWave() {} };
  if (!canvas) return idle;

  let gl = null;
  try {
    gl = canvas.getContext("webgl", { alpha: true, antialias: false, depth: false, stencil: false, premultipliedAlpha: true });
  } catch (error) {
    gl = null;
  }
  if (!gl) return idle;

  const vertexSource = "attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }";
  const fragmentSource = `
    precision highp float;

    uniform vec2 uRes;
    uniform float uTime;
    uniform vec2 uPtr;
    uniform float uPtrAmt;
    uniform float uScroll;
    uniform vec4 uWaves[4];
    uniform vec3 uDeep;
    uniform vec3 uMid;
    uniform vec3 uHot;

    float hash(vec2 p) {
      p = fract(p * vec2(123.34, 456.21));
      p += dot(p, p + 45.32);
      return fract(p.x * p.y);
    }

    float noise(vec2 p) {
      vec2 i = floor(p);
      vec2 f = fract(p);
      vec2 u = f * f * (3.0 - 2.0 * f);
      return mix(
        mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x),
        mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x),
        u.y
      );
    }

    float fbm(vec2 p) {
      float value = 0.0;
      float amp = 0.5;
      mat2 turn = mat2(0.8, 0.6, -0.6, 0.8);
      for (int i = 0; i < 4; i++) {
        value += amp * noise(p);
        p = turn * p * 2.03 + 11.3;
        amp *= 0.5;
      }
      return value;
    }

    void main() {
      float aspect = uRes.x / uRes.y;
      vec2 uv = gl_FragCoord.xy / uRes;
      vec2 p = vec2(uv.x * aspect, uv.y);
      vec2 ptr = vec2(uPtr.x * aspect, uPtr.y);
      float t = uTime;
      float drift = t * 0.045;

      // Pointer: a soft vortex nudges the current aside and curls it slightly.
      vec2 dp = p - ptr;
      float pd = length(dp);
      float pull = exp(-pd * pd * 24.0) * uPtrAmt;
      float ang = pull * 1.5;
      mat2 swirl = mat2(cos(ang), -sin(ang), sin(ang), cos(ang));
      vec2 q = swirl * dp * (1.0 - pull * 0.16) + ptr;
      q *= 1.55;

      // Presses: expanding rings displace and light the ink, then fade.
      float wave = 0.0;
      vec2 push = vec2(0.0);
      for (int i = 0; i < 4; i++) {
        vec4 w = uWaves[i];
        float age = w.z;
        if (age > 0.0 && age < 2.6) {
          vec2 c = vec2(w.x * aspect, w.y);
          vec2 d = p - c;
          float dist = length(d);
          float band = exp(-pow((dist - age * 0.42) * 15.0, 2.0));
          float fade = (1.0 - age / 2.6) * w.w;
          wave += band * fade;
          push += normalize(d + 1e-5) * band * fade * 0.12;
        }
      }
      q += push * 1.4 + wave * 0.12;

      // Two-scale domain warp for slow, oily blood-in-water folds. Scroll
      // moves the sampled current so the field never feels frozen to the screen.
      float sc = uScroll * 0.3;
      vec2 flow = vec2(0.0, drift + sc * 0.55);
      vec2 w1 = vec2(fbm(q + flow), fbm(q + vec2(4.7, 1.3) - drift * 0.7 + sc * 0.3));
      vec2 w2 = q + (w1 - 0.5) * 1.9;
      float n = fbm(w2 * 1.15 + vec2(drift * 0.55, -drift * 0.3) + sc * 0.4);
      float fine = fbm(w2 * 2.6 - vec2(drift * 0.4, drift * 0.2));
      float ridge = smoothstep(0.44, 0.86, n * 0.8 + fine * 0.28);
      ridge = pow(ridge, 1.35);

      // The mass gathers top right (hero bloom) with a quieter sweep on the left.
      float bloom = exp(-pow((uv.x - 0.76) * 1.15, 2.0) - pow((uv.y - 0.80) * 1.3, 2.0));
      float left = exp(-pow((uv.x - 0.10) * 2.2, 2.0) - pow((uv.y - 0.56) * 1.8, 2.0));
      float focus = 0.25 + 1.12 * bloom + 0.55 * left;
      float alpha = ridge * focus * 0.62 + wave * (0.10 + 0.38 * bloom);

      float edge =
        smoothstep(0.0, 0.14, uv.x) *
        smoothstep(0.0, 0.14, 1.0 - uv.x) *
        smoothstep(0.0, 0.1, uv.y) *
        smoothstep(0.0, 0.1, 1.0 - uv.y);
      alpha = clamp(alpha * edge, 0.0, 0.66);

      vec3 col = mix(uDeep, uMid, smoothstep(0.15, 0.8, ridge + wave * 0.35));
      col = mix(col, uHot, smoothstep(0.72, 1.05, ridge + wave * 0.55) * 0.55);
      gl_FragColor = vec4(col, alpha);
    }
  `;

  const compile = (type, source) => {
    const shader = gl.createShader(type);
    gl.shaderSource(shader, source);
    gl.compileShader(shader);
    return gl.getShaderParameter(shader, gl.COMPILE_STATUS) ? shader : null;
  };
  const vs = compile(gl.VERTEX_SHADER, vertexSource);
  const fs = compile(gl.FRAGMENT_SHADER, fragmentSource);
  if (!vs || !fs) return idle;
  const program = gl.createProgram();
  gl.attachShader(program, vs);
  gl.attachShader(program, fs);
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return idle;
  gl.useProgram(program);

  const buffer = gl.createBuffer();
  gl.bindBuffer(gl.ARRAY_BUFFER, buffer);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
  const loc = gl.getAttribLocation(program, "a");
  gl.enableVertexAttribArray(loc);
  gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

  const u = {};
  for (const name of ["uRes", "uTime", "uPtr", "uPtrAmt", "uScroll", "uWaves", "uDeep", "uMid", "uHot"]) {
    u[name] = gl.getUniformLocation(program, name);
  }
  const tokens = getComputedStyle(root);
  const channels = (name) => {
    const hex = tokens.getPropertyValue(name).trim().replace("#", "");
    const n = parseInt(hex, 16);
    return [((n >> 16) & 255) / 255, ((n >> 8) & 255) / 255, (n & 255) / 255];
  };
  gl.uniform3fv(u.uDeep, channels("--red-deep"));
  gl.uniform3fv(u.uMid, channels("--red"));
  gl.uniform3fv(u.uHot, channels("--red-bright"));
  gl.enable(gl.BLEND);
  gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
  gl.clearColor(0, 0, 0, 0);

  const waves = [0, 1, 2, 3].map(() => ({ x: 0, y: 0, age: 99, power: 0 }));
  const waveData = new Float32Array(16);
  for (let i = 0; i < 4; i++) waveData[i * 4 + 2] = 99;
  let waveIndex = 0;

  const pointer = { x: 0.5, y: 0.56, tx: 0.5, ty: 0.56, amt: 0, amtT: 0 };
  const tilt = { x: 0, y: 0, tx: 0, ty: 0, hero: document.querySelector(".hero") };
  const STILL_TIME = 24;

  window.addEventListener(
    "pointermove",
    (event) => {
      if (event.pointerType === "touch") return;
      pointer.tx = event.clientX / Math.max(1, window.innerWidth);
      pointer.ty = 1 - event.clientY / Math.max(1, window.innerHeight);
      pointer.amtT = 1;
    },
    { passive: true }
  );
  root.addEventListener("pointerleave", () => {
    pointer.amtT = 0;
  });
  window.addEventListener("blur", () => {
    pointer.amtT = 0;
  });
  if (tilt.hero) {
    tilt.hero.addEventListener(
      "pointermove",
      (event) => {
        if (event.pointerType === "touch") return;
        const rect = tilt.hero.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        tilt.tx = Math.max(-1, Math.min(1, ((event.clientX - rect.left) / rect.width) * 2 - 1));
        tilt.ty = Math.max(-1, Math.min(1, ((event.clientY - rect.top) / rect.height) * 2 - 1));
      },
      { passive: true }
    );
    tilt.hero.addEventListener("pointerleave", () => {
      tilt.tx = 0;
      tilt.ty = 0;
    });
  }

  const size = () => {
    const w = Math.max(320, Math.round(window.innerWidth * 0.5));
    const h = Math.max(220, Math.round(window.innerHeight * 0.5));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    gl.viewport(0, 0, w, h);
  };

  let lastPx = 9;
  let lastPy = 9;
  const draw = (time) => {
    gl.uniform2f(u.uRes, canvas.width, canvas.height);
    gl.uniform1f(u.uTime, time);
    gl.uniform2f(u.uPtr, pointer.x, pointer.y);
    gl.uniform1f(u.uPtrAmt, pointer.amt);
    gl.uniform1f(u.uScroll, window.scrollY / Math.max(1, window.innerHeight));
    gl.uniform4fv(u.uWaves, waveData);
    gl.clear(gl.COLOR_BUFFER_BIT);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
    if (tilt.hero) {
      const px = Math.round(tilt.x * 1000) / 1000;
      const py = Math.round(tilt.y * 1000) / 1000;
      if (px !== lastPx || py !== lastPy) {
        lastPx = px;
        lastPy = py;
        tilt.hero.style.setProperty("--px", String(px));
        tilt.hero.style.setProperty("--py", String(py));
      }
    }
  };

  size();
  draw(STILL_TIME);
  canvas.classList.add("is-live");
  window.addEventListener("resize", () => {
    size();
    if (motionQuery.matches) draw(STILL_TIME);
  });

  if (motionQuery.matches) {
    return idle;
  }

  let raf = 0;
  let prev = 0;
  let lastPaint = 0;
  const frame = (now) => {
    raf = 0;
    if (document.hidden) return;
    const dt = Math.min(0.06, prev ? (now - prev) / 1000 : 0.016);
    prev = now;
    const k = 1 - Math.exp(-dt * 5.5);
    pointer.x += (pointer.tx - pointer.x) * k;
    pointer.y += (pointer.ty - pointer.y) * k;
    pointer.amt += (pointer.amtT - pointer.amt) * (1 - Math.exp(-dt * 3.2));
    tilt.x += (tilt.tx - tilt.x) * k;
    tilt.y += (tilt.ty - tilt.y) * k;
    for (let i = 0; i < 4; i++) {
      const w = waves[i];
      if (w.age < 3) w.age = Math.min(3, w.age + dt);
      waveData[i * 4] = w.x;
      waveData[i * 4 + 1] = w.y;
      waveData[i * 4 + 2] = w.age;
      waveData[i * 4 + 3] = w.power;
    }
    if (now - lastPaint >= 32) {
      draw(now / 1000);
      lastPaint = now;
    }
    raf = requestAnimationFrame(frame);
  };
  raf = requestAnimationFrame(frame);

  document.addEventListener("visibilitychange", () => {
    if (!document.hidden && !raf) {
      prev = 0;
      lastPaint = 0;
      raf = requestAnimationFrame(frame);
    }
  });
  motionQuery.addEventListener?.("change", () => {
    if (motionQuery.matches) {
      cancelAnimationFrame(raf);
      raf = 0;
      draw(STILL_TIME);
    } else if (!raf) {
      prev = 0;
      raf = requestAnimationFrame(frame);
    }
  });

  return {
    addWave(x, y) {
      if (motionQuery.matches) return;
      const w = waves[waveIndex++ % 4];
      w.x = x;
      w.y = y;
      w.age = 0.0001;
      w.power = 1;
    },
  };
}

async function boot(threeSrc) {
  const THREE = await import(threeSrc);
  const clamp = THREE.MathUtils.clamp;

  const tokens = getComputedStyle(root);
  const css = (name) => tokens.getPropertyValue(name).trim();
  const tone = (name) => new THREE.Color(css(name));
  const hdr = (r, g, b) => new THREE.Color().setRGB(r, g, b, THREE.LinearSRGBColorSpace);

  const renderer = new THREE.WebGLRenderer({
    alpha: true,
    antialias: true,
    powerPreference: "high-performance",
  });
  renderer.setPixelRatio(1);
  renderer.setClearColor(0x000000, 0);
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.06;

  /* ------------------------------------------------------------------ studio */

  // A dark room with bright cards, prefiltered for rough metal. Radiances are
  // linear and above 1 so steel and lacquer reflect a window, not a grey sky.
  const env = (() => {
    const pmrem = new THREE.PMREMGenerator(renderer);
    const room = new THREE.Scene();
    room.background = hdr(0.022, 0.023, 0.028);
    const basic = (r, g, b) =>
      new THREE.MeshBasicMaterial({ color: hdr(r, g, b), toneMapped: false, side: THREE.DoubleSide });
    const card = (w, h, x, y, z, r, g, b) => {
      const mesh = new THREE.Mesh(new THREE.PlaneGeometry(w, h), basic(r, g, b));
      mesh.position.set(x, y, z);
      mesh.lookAt(0, 0, 0);
      room.add(mesh);
    };

    // Window: 4 x 3 panes on a tall four-pane pitch.
    const windowGroup = new THREE.Group();
    windowGroup.position.set(-5, 4.2, 4.8);
    windowGroup.lookAt(0, 0, 0);
    const paneGeo = new THREE.PlaneGeometry(1.08, 1.2);
    const paneMat = basic(3.8, 3.55, 3.05);
    for (let row = 0; row < 3; row++) {
      for (let col = 0; col < 4; col++) {
        const pane = new THREE.Mesh(paneGeo, paneMat);
        pane.position.set((col - 1.5) * 1.3, (row - 1) * 1.47, 0);
        windowGroup.add(pane);
      }
    }
    room.add(windowGroup);

    card(3.0, 5.4, 6, 1.6, 2, 0.52, 0.68, 0.9); // cool side card
    card(2.0, 4.6, 2.5, 2.2, -5.5, 1.5, 1.22, 0.88); // warm back card
    card(7.5, 2.2, 0, 6, 0, 0.52, 0.55, 0.6); // top light
    card(9, 9, 0, -4, 0, 0.18, 0.12, 0.07); // floor bounce
    card(1.1, 3.6, -2.6, 0.4, -4.2, 1.25, 0.08, 0.16); // crimson strip behind
    card(0.9, 2.4, 4.5, 2.6, -3.4, 1.5, 1.25, 1.05); // warm rim strip

    const target = pmrem.fromScene(room, 0.016);
    room.traverse((node) => {
      if (node.isMesh) {
        node.geometry.dispose();
        node.material.dispose();
      }
    });
    pmrem.dispose();
    return target.texture;
  })();

  // Layered roughness maps: low-frequency smudges plus fine finishing streaks,
  // so a polished face never sits at one constant roughness.
  const finishMap = (seed, streaks) => {
    const size = 256;
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = size;
    const g = canvas.getContext("2d");
    let s = seed >>> 0;
    const rnd = () => ((s = (s * 1664525 + 1013904223) >>> 0) / 4294967296);
    g.fillStyle = "#8c8c8c";
    g.fillRect(0, 0, size, size);
    for (let i = 0; i < 26; i++) {
      const x = rnd() * size;
      const y = rnd() * size;
      const r = 30 + rnd() * 70;
      const v = Math.round(110 + rnd() * 90);
      const grad = g.createRadialGradient(x, y, 0, x, y, r);
      grad.addColorStop(0, "rgba(" + v + "," + v + "," + v + ",0.16)");
      grad.addColorStop(1, "rgba(" + v + "," + v + "," + v + ",0)");
      g.fillStyle = grad;
      g.fillRect(0, 0, size, size);
    }
    for (let i = 0; i < streaks; i++) {
      const x = rnd() * size;
      const y = rnd() * size;
      const w = 20 + rnd() * 120;
      const v = rnd() > 0.5 ? 255 : 0;
      g.strokeStyle = "rgba(" + v + "," + v + "," + v + "," + (0.04 + rnd() * 0.06).toFixed(3) + ")";
      g.lineWidth = 0.5 + rnd() * 1.1;
      g.beginPath();
      g.moveTo(x, y);
      g.lineTo(x + w, y + (rnd() - 0.5) * 1.5);
      g.stroke();
    }
    const texture = new THREE.CanvasTexture(canvas);
    texture.wrapS = texture.wrapT = THREE.RepeatWrapping;
    texture.colorSpace = THREE.NoColorSpace;
    texture.anisotropy = 4;
    return texture;
  };
  const grain = finishMap(1337, 380);
  const brushed = finishMap(4242, 900);

  const physical = (options) => new THREE.MeshPhysicalMaterial({ envMap: env, ...options });
  const materials = {
    steel: physical({ color: tone("--steel"), metalness: 1, roughness: 0.44, roughnessMap: brushed, envMapIntensity: 1.16 }),
    gunmetal: physical({ color: tone("--steel-dark"), metalness: 1, roughness: 0.66, roughnessMap: brushed, envMapIntensity: 1.22 }),
    brass: physical({ color: tone("--brass"), metalness: 1, roughness: 0.42, roughnessMap: grain, envMapIntensity: 1.16 }),
    crimson: physical({
      color: tone("--red"),
      metalness: 0.35,
      roughness: 0.2,
      roughnessMap: grain,
      clearcoat: 1,
      clearcoatRoughness: 0.06,
      envMapIntensity: 1.0,
    }),
    oxblood: physical({
      color: tone("--red-deep"),
      metalness: 0.3,
      roughness: 0.32,
      roughnessMap: grain,
      clearcoat: 0.75,
      clearcoatRoughness: 0.12,
      envMapIntensity: 0.9,
    }),
    bone: physical({
      color: tone("--ink"),
      metalness: 0.25,
      roughness: 0.36,
      roughnessMap: grain,
      clearcoat: 0.5,
      clearcoatRoughness: 0.16,
      envMapIntensity: 0.92,
    }),
    void: new THREE.MeshStandardMaterial({ color: tone("--panel"), roughness: 0.9, metalness: 0.05 }),
    glow: new THREE.MeshStandardMaterial({
      color: tone("--red-bright"),
      emissive: tone("--red"),
      emissiveIntensity: 1.9,
      roughness: 0.4,
    }),
  };

  const lightScene = (scene) => {
    scene.add(new THREE.HemisphereLight(tone("--ink"), tone("--red-ghost"), 0.42));
    const key = new THREE.DirectionalLight(tone("--ink"), 2.2);
    key.position.set(-3.4, 4.4, 4.8);
    scene.add(key);
    const rim = new THREE.DirectionalLight(tone("--red-bright"), 1.5);
    rim.position.set(3.8, 1.4, -3.2);
    scene.add(rim);
    const fill = new THREE.DirectionalLight(hdr(0.55, 0.7, 0.95), 0.7);
    fill.position.set(3.6, -2.4, 3.4);
    scene.add(fill);
    return scene;
  };

  /* ---------------------------------------------------------------- geometry */

  const add = (parent, geometry, material, x = 0, y = 0, z = 0) => {
    const mesh = new THREE.Mesh(geometry, material);
    mesh.position.set(x, y, z);
    if (parent) parent.add(mesh);
    return mesh;
  };

  const extrude = (shape, depth, bevel, segments = 3, curve = 10) => {
    const geometry = new THREE.ExtrudeGeometry(shape, {
      depth,
      bevelEnabled: true,
      bevelThickness: bevel,
      bevelSize: bevel,
      bevelSegments: segments,
      curveSegments: curve,
      steps: 1,
    });
    geometry.translate(0, 0, -depth / 2);
    return geometry;
  };

  // A knurled rim: alternating radii around one extruded outline, so the whole
  // toothed edge is a single draw call with a chamfer that catches light.
  const cog = (teeth, outer, inner, depth, bevel = 0.014) => {
    const shape = new THREE.Shape();
    const step = Math.PI / teeth;
    for (let i = 0; i < teeth * 2; i++) {
      const a = i * step;
      const r = i % 2 === 0 ? outer : inner;
      const x = Math.cos(a) * r;
      const y = Math.sin(a) * r;
      if (i === 0) shape.moveTo(x, y);
      else shape.lineTo(x, y);
    }
    shape.closePath();
    return extrude(shape, depth, bevel, 2, 1);
  };

  // Chamfered box: outer size w x h x d with a bevel on every edge.
  const slab = (w, h, d, r = 0.06, bevel = 0.03) => {
    const cw = w - bevel * 2;
    const ch = h - bevel * 2;
    const cr = Math.min(r, cw / 2 - 0.001, ch / 2 - 0.001);
    const x = -cw / 2;
    const y = -ch / 2;
    const shape = new THREE.Shape();
    shape.moveTo(x + cr, y);
    shape.lineTo(x + cw - cr, y);
    shape.quadraticCurveTo(x + cw, y, x + cw, y + cr);
    shape.lineTo(x + cw, y + ch - cr);
    shape.quadraticCurveTo(x + cw, y + ch, x + cw - cr, y + ch);
    shape.lineTo(x + cr, y + ch);
    shape.quadraticCurveTo(x, y + ch, x, y + ch - cr);
    shape.lineTo(x, y + cr);
    shape.quadraticCurveTo(x, y, x + cr, y);
    shape.closePath();
    return extrude(shape, d - bevel * 2, bevel, 3, 6);
  };

  const disc = (radius, height, material, x = 0, y = 0, z = 0, segments = 96) => {
    const mesh = add(null, new THREE.CylinderGeometry(radius, radius, height, segments), material, x, y, z);
    mesh.rotation.x = Math.PI / 2;
    return mesh;
  };

  const hoop = (radius, tube, material, segments = 150) =>
    new THREE.Mesh(new THREE.TorusGeometry(radius, tube, 18, segments), material);

  /* ----------------------------------------------------------------- models */

  // Recorder: a sealed reel. Steel flanges with knurled rims, crimson ribbon
  // wound between them, brass end caps and a bone index notch.
  const buildSpool = () => {
    const g = new THREE.Group();
    add(g, cog(64, 1.13, 1.104, 0.13, 0.012), materials.gunmetal, 0, 0, -0.52);
    add(g, cog(64, 1.13, 1.104, 0.13, 0.012), materials.steel, 0, 0, 0.52);
    // Crimson enamel face plate inside the steel flange, with a steel trim
    // ring, brass dial ring, bone index notch and the brass end cap.
    g.add(disc(0.82, 0.035, materials.crimson, 0, 0, 0.594));
    add(g, new THREE.TorusGeometry(0.82, 0.022, 12, 110), materials.steel, 0, 0, 0.606);
    add(g, new THREE.TorusGeometry(0.6, 0.015, 10, 100), materials.brass, 0, 0, 0.616);
    add(g, new THREE.TorusGeometry(0.955, 0.02, 12, 96), materials.steel, 0, 0, 0.588);
    add(g, slab(0.1, 0.17, 0.05, 0.03, 0.012), materials.bone, 0.995, 0, 0.595);
    g.add(disc(0.74, 0.03, materials.gunmetal, 0, 0, -0.592));

    const hub = new THREE.Group();
    const wound = add(hub, new THREE.CylinderGeometry(0.9, 0.9, 0.92, 72, 1, false), materials.oxblood);
    wound.rotation.x = Math.PI / 2;
    for (let i = -4; i <= 4; i++) {
      add(hub, new THREE.TorusGeometry(0.902, 0.014, 10, 96), i % 2 === 0 ? materials.crimson : materials.oxblood, 0, 0, i * 0.092);
    }
    const axle = add(hub, new THREE.CylinderGeometry(0.2, 0.2, 1.46, 48), materials.steel);
    axle.rotation.x = Math.PI / 2;
    hub.add(disc(0.34, 0.07, materials.brass, 0, 0, 0.66));
    hub.add(disc(0.32, 0.07, materials.brass, 0, 0, -0.65));
    add(hub, slab(0.17, 0.07, 0.035, 0.03, 0.01), materials.gunmetal, 0.13, 0, 0.7);
    add(hub, new THREE.SphereGeometry(0.052, 20, 14), materials.steel, 0, 0, 0.706);
    g.add(hub);
    return { model: g, hub };
  };

  // Proof die: a knurled stamp with a crimson enamel face, engraved ticks and
  // the raised brand arrow, plus a turned steel grip on the back.
  const buildDie = () => {
    const g = new THREE.Group();
    add(g, cog(72, 1.08, 1.046, 0.34, 0.014), materials.gunmetal);
    const boss = add(g, new THREE.CylinderGeometry(0.34, 0.42, 0.34, 64), materials.gunmetal, 0, 0, -0.32);
    boss.rotation.x = Math.PI / 2;
    g.add(disc(0.56, 0.05, materials.steel, 0, 0, -0.17));
    g.add(disc(0.99, 0.06, materials.steel, 0, 0, 0.2));
    g.add(disc(0.86, 0.05, materials.crimson, 0, 0, 0.235));
    add(g, new THREE.TorusGeometry(0.86, 0.03, 14, 128), materials.steel, 0, 0, 0.262);
    add(g, new THREE.TorusGeometry(0.6, 0.01, 10, 128), materials.bone, 0, 0, 0.2667);

    for (let i = 0; i < 24; i++) {
      const a = (i / 24) * Math.PI * 2;
      const major = i % 2 === 0;
      const radius = major ? 0.705 : 0.725;
      const tick = add(
        g,
        new THREE.BoxGeometry(major ? 0.034 : 0.02, major ? 0.115 : 0.065, 0.02),
        materials.bone,
        Math.sin(a) * radius,
        Math.cos(a) * radius,
        0.265
      );
      tick.rotation.z = -a;
    }

    const arrow = new THREE.Shape();
    arrow.moveTo(-0.44, -0.08);
    arrow.lineTo(0, -0.08);
    arrow.lineTo(0, -0.25);
    arrow.lineTo(0.44, 0);
    arrow.lineTo(0, 0.25);
    arrow.lineTo(0, 0.08);
    arrow.lineTo(-0.44, 0.08);
    arrow.closePath();
    add(g, extrude(arrow, 0.05, 0.013, 2, 1), materials.bone, 0, 0, 0.285);
    return { model: g };
  };

  // Front door: a chamfered steel frame and threshold around a crimson door
  // that swings open on its hinge when the card is hovered.
  const buildDoor = () => {
    const g = new THREE.Group();
    add(g, slab(2.0, 0.16, 0.86, 0.06, 0.03), materials.gunmetal, 0, -0.88, 0.12);
    add(g, slab(1.86, 0.05, 0.72, 0.04, 0.02), materials.steel, 0, -0.795, 0.12);
    add(g, slab(0.26, 1.72, 0.4, 0.05, 0.03), materials.gunmetal, -0.75, 0, 0);
    add(g, slab(0.26, 1.72, 0.4, 0.05, 0.03), materials.gunmetal, 0.75, 0, 0);
    add(g, slab(1.96, 0.3, 0.5, 0.05, 0.035), materials.gunmetal, 0, 0.98, 0.01);
    add(g, slab(1.74, 0.08, 0.58, 0.04, 0.025), materials.steel, 0, 1.16, 0.04);
    add(g, slab(1.26, 1.74, 0.08, 0.02, 0.02), materials.void, 0, 0.02, -0.18);
    add(g, new THREE.BoxGeometry(0.86, 0.035, 0.03), materials.glow, 0, -0.62, -0.125);

    const hinge = new THREE.Group();
    hinge.position.set(-0.62, 0, 0.1);
    add(hinge, slab(1.2, 1.6, 0.11, 0.05, 0.035), materials.crimson, 0.61, 0, 0);
    add(hinge, slab(0.86, 0.54, 0.035, 0.04, 0.016), materials.oxblood, 0.61, 0.4, 0.066);
    add(hinge, slab(0.86, 0.58, 0.035, 0.04, 0.016), materials.oxblood, 0.61, -0.34, 0.066);
    add(hinge, slab(0.42, 0.09, 0.03, 0.03, 0.012), materials.brass, 0.61, 0.44, 0.092);
    hinge.add(disc(0.1, 0.035, materials.brass, 1.01, -0.02, 0.078, 48));
    add(hinge, new THREE.SphereGeometry(0.085, 28, 20), materials.brass, 1.01, -0.02, 0.15);
    for (const y of [0.55, 0, -0.55]) {
      add(hinge, new THREE.CylinderGeometry(0.05, 0.05, 0.2, 20), materials.steel, 0, y, 0.055);
    }
    g.add(hinge);
    return { model: g, hinge };
  };

  // The drop: a lathed teardrop with a deep clearcoat, held inside two
  // precessing rings (steel outer hoop, crimson inner hoop).
  const buildDrop = () => {
    const g = new THREE.Group();
    const points = [];
    const steps = 46;
    for (let i = 0; i <= steps; i++) {
      const s = i / steps;
      const y = -1.02 + 2.22 * s;
      const r = 0.7 * Math.pow(Math.sin(Math.PI * s), 0.82) * (1 - 0.34 * s);
      points.push(new THREE.Vector2(Math.max(r, 0.0001), y));
    }
    const geometry = new THREE.LatheGeometry(points, 80);
    const lacquer = materials.crimson.clone();
    lacquer.color = tone("--red");
    lacquer.emissive = tone("--red-deep");
    lacquer.emissiveIntensity = 0.32;
    lacquer.roughness = 0.3;
    lacquer.clearcoat = 1;
    lacquer.clearcoatRoughness = 0.035;
    lacquer.envMap = env;
    lacquer.envMapIntensity = 1.18;
    const drop = add(g, geometry, lacquer, 0, -0.12, 0);

    const pivotA = new THREE.Group();
    const ringA = hoop(1.82, 0.07, materials.steel, 170);
    ringA.rotation.set(1.12, 0, 0.16);
    for (let i = 0; i < 8; i++) {
      const a = (i / 8) * Math.PI * 2;
      const stud = add(ringA, new THREE.SphereGeometry(0.108, 20, 14), materials.brass, Math.cos(a) * 1.82, Math.sin(a) * 1.82, 0);
      stud.scale.z = 0.72;
    }
    pivotA.add(ringA);

    const pivotB = new THREE.Group();
    const ringB = hoop(1.42, 0.052, materials.crimson, 160);
    ringB.rotation.set(-0.42, 0, 0.34);
    for (let i = 0; i < 4; i++) {
      const a = (i / 4) * Math.PI * 2 + 0.4;
      const stud = add(ringB, new THREE.SphereGeometry(0.078, 18, 12), materials.bone, Math.cos(a) * 1.42, Math.sin(a) * 1.42, 0);
      stud.scale.z = 0.72;
    }
    pivotB.add(ringB);

    const rig = new THREE.Group();
    rig.add(pivotA, pivotB, drop);
    g.add(rig);
    return { model: g, rig, pivotA, pivotB, drop };
  };

  /* -------------------------------------------------------------- rendering */

  const shelfStates = [];
  let drop = null;
  let bufferW = 0;
  let bufferH = 0;
  let pixelRatio = 0;

  const ensureBuffer = (wpx, hpx) => {
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    if (dpr !== pixelRatio) {
      pixelRatio = dpr;
      bufferW = 0;
      bufferH = 0;
    }
    if (wpx > bufferW || hpx > bufferH) {
      bufferW = Math.max(bufferW, wpx);
      bufferH = Math.max(bufferH, hpx);
      renderer.setSize(bufferW, bufferH, false);
    }
    return dpr;
  };

  const draw = (state) => {
    const w = state.canvas.clientWidth;
    const h = state.canvas.clientHeight;
    if (!w || !h) return;
    const dpr = ensureBuffer(Math.ceil(w), Math.ceil(h));
    const wpx = Math.round(w * dpr);
    const hpx = Math.round(h * dpr);
    ensureBuffer(wpx, hpx);
    if (state.canvas.width !== wpx || state.canvas.height !== hpx) {
      state.canvas.width = wpx;
      state.canvas.height = hpx;
    }
    const aspect = w / h;
    state.camera.aspect = aspect;
    state.camera.position.z = state.cameraZ / Math.min(1, aspect);
    state.camera.updateProjectionMatrix();
    renderer.setViewport(0, 0, wpx, hpx);
    renderer.render(state.scene, state.camera);
    state.ctx.clearRect(0, 0, wpx, hpx);
    state.ctx.drawImage(renderer.domElement, 0, bufferH - hpx, wpx, hpx, 0, 0, wpx, hpx);
  };

  const formatAngle = (radians) => {
    let degrees = Math.round((radians * 180) / Math.PI);
    degrees = (((degrees + 180) % 360) + 360) % 360 - 180;
    const sign = degrees > 0 ? "+" : degrees < 0 ? "\u2212" : "";
    return sign + Math.abs(degrees) + "\u00b0";
  };

  /* ---------------------------------------------------------- shelf exhibits */

  const shelfConfig = {
    spool: { build: buildSpool, cameraZ: 5.7, tilt: [0.24, -0.52, -0.06], cameraY: 0.02 },
    die: { build: buildDie, cameraZ: 5.4, tilt: [0.24, -0.36, -0.1], cameraY: 0.02 },
    door: { build: buildDoor, cameraZ: 6.1, tilt: [0.18, -0.46, 0], cameraY: 0.08 },
  };

  const addShelf = (canvas, name) => {
    const config = shelfConfig[name];
    const built = config.build();
    const article = canvas.closest("article");
    const pose = new THREE.Group();
    pose.rotation.set(config.tilt[0], config.tilt[1], config.tilt[2]);
    pose.add(built.model);
    const rootGroup = new THREE.Group();
    rootGroup.add(pose);
    const scene = lightScene(new THREE.Scene());
    scene.add(rootGroup);
    const camera = new THREE.PerspectiveCamera(30, 1, 0.1, 60);
    camera.position.set(0, config.cameraY, config.cameraZ);
    const state = {
      kind: "shelf",
      name,
      canvas,
      ctx: canvas.getContext("2d"),
      article,
      scene,
      camera,
      cameraZ: config.cameraZ,
      root: rootGroup,
      built,
      angleEl: article.querySelector(".instrument__angle"),
      button: article.querySelector("[data-turn]"),
      near: true,
      hover: false,
      dirty: true,
      x: 0,
      base: 0,
      spin: 0,
      angle: 0,
      open: 0,
      hub: 0,
      readout: "",
    };
    shelfStates.push(state);
    return state;
  };

  const releaseShelf = (state) => {
    if (!state.hover && state.spin === 0) return;
    state.hover = false;
    state.spin = 0;
    state.dirty = true;
    schedule();
  };

  const turnShelf = (state) => {
    state.base += Math.PI / 4;
    state.dirty = true;
    schedule();
  };

  // Closing drop state.
  const addDrop = (canvas) => {
    const built = buildDrop();
    const pose = new THREE.Group();
    pose.add(built.model);
    const scene = lightScene(new THREE.Scene());
    scene.add(pose);
    const camera = new THREE.PerspectiveCamera(32, 1, 0.1, 60);
    const cameraZ = 7.5;
    camera.position.set(0, 0.02, cameraZ);
    const wrapper = canvas.closest(".hero__drop") || canvas.parentElement;
    return {
      kind: "drop",
      canvas,
      ctx: canvas.getContext("2d"),
      stage: wrapper,
      wrapper,
      zone: canvas.closest(".hero") || wrapper,
      button: document.querySelector("[data-spin='drop']"),
      scene,
      camera,
      cameraZ,
      pose,
      built,
      near: true,
      dirty: true,
      tx: 0,
      ty: 0,
      sx: 0,
      sy: 0,
      spin: 0.85,
      spinVel: 0.28,
      idle: 0.28,
    };
  };

  /* -------------------------------------------------------------------- loop */

  let raf = 0;
  let previous = 0;

  function schedule() {
    if (!raf && !document.hidden) raf = requestAnimationFrame(tick);
  }

  function tick(now) {
    raf = 0;
    const reduced = motionQuery.matches;
    if (!previous) previous = now;
    const dt = Math.min(0.05, Math.max(0.001, (now - previous) / 1000));
    previous = now;
    let again = false;

    for (const state of shelfStates) {
      if (!state.near) continue;
      if (!reduced) {
        if (state.hover) state.spin += dt * 0.58;
        const target = state.base + (state.hover ? state.spin + state.x * 0.7 : 0);
        const delta = Math.atan2(Math.sin(target - state.angle), Math.cos(target - state.angle));
        let moving = state.hover || Math.abs(delta) > 0.001;

        if (state.name === "door") {
          const wantOpen = state.hover ? 1 : 0;
          if (Math.abs(wantOpen - state.open) > 0.001) moving = true;
          state.open += (wantOpen - state.open) * (1 - Math.exp(-9 * dt));
          state.built.hinge.rotation.y = -0.72 * state.open;
        }
        if (state.name === "spool" && state.hover) {
          state.hub += dt * 1.5;
          state.built.hub.rotation.z = state.hub;
          moving = true;
        }
        if (state.dirty || moving) {
          if (moving) state.angle += delta * (1 - Math.exp(-10 * dt));
          else state.angle += delta;
          state.root.rotation.y = state.angle;
          const label = formatAngle(state.angle);
          if (state.angleEl && label !== state.readout) {
            state.readout = label;
            state.angleEl.textContent = label;
          }
          draw(state);
          state.dirty = false;
        }
        if (moving) again = true;
      } else if (state.dirty) {
        // Reduced motion: hold the composed pose, jump on explicit turns.
        state.hover = false;
        state.spin = 0;
        state.open = 0;
        if (state.built.hinge) state.built.hinge.rotation.y = 0;
        const delta = Math.atan2(Math.sin(state.base - state.angle), Math.cos(state.base - state.angle));
        state.angle += delta;
        state.root.rotation.y = state.angle;
        const label = formatAngle(state.angle);
        if (state.angleEl && label !== state.readout) {
          state.readout = label;
          state.angleEl.textContent = label;
        }
        draw(state);
        state.dirty = false;
      }
    }

    if (drop) {
      if (!reduced) {
        if (drop.near) {
          drop.spinVel = drop.idle + (drop.spinVel - drop.idle) * Math.exp(-1.15 * dt);
          drop.spin += drop.spinVel * dt;
          const alpha = 1 - Math.pow(1 - 0.055, dt * 60);
          drop.sx += (drop.tx - drop.sx) * alpha;
          drop.sy += (drop.ty - drop.sy) * alpha;
          applyDropPose(drop, now / 1000, reduced);
          draw(drop);
          drop.dirty = false;
          again = true;
        }
      } else {
        const parkedX = 0.3;
        const parkedY = -0.12;
        let snap = drop.dirty || drop.sx !== parkedX || drop.sy !== parkedY;
        drop.sx = parkedX;
        drop.sy = parkedY;
        if (snap) {
          applyDropPose(drop, 0, true);
          draw(drop);
          drop.dirty = false;
        }
      }
    }

    if (again) {
      schedule();
    } else {
      previous = 0;
    }
  }

  function applyDropPose(state, t, reduced) {
    const b = state.built;
    const sx = reduced ? 0.3 : state.sx;
    const sy = reduced ? -0.12 : state.sy;
    const bob = reduced ? 0 : Math.sin(t * 0.75) * 0.035;
    b.pivotA.rotation.y = 0.55 + state.spin * 0.6 + sx * 0.28;
    b.pivotB.rotation.y = -0.35 - state.spin * 0.42 + sx * 0.16;
    state.pose.rotation.y = -0.28 + sx * 0.38 + (reduced ? 0 : Math.sin(t * 0.34) * 0.04);
    state.pose.rotation.x = 0.16 - sy * 0.2 + (reduced ? 0 : Math.cos(t * 0.28) * 0.02);
    state.pose.rotation.z = 0;
    state.pose.position.y = bob;
    b.drop.rotation.z = sx * -0.16;
    b.drop.rotation.x = sy * 0.1;
  }

  /* ----------------------------------------------------------------- wiring */

  for (const canvas of canvases) {
    const name = canvas.dataset.object;
    if (name === "drop") {
      drop = addDrop(canvas);
      continue;
    }
    if (!shelfConfig[name]) continue;
    const state = addShelf(canvas, name);

    state.article.addEventListener("pointermove", (event) => {
      if (event.pointerType === "touch" || motionQuery.matches || !state.near) return;
      const rect = state.canvas.getBoundingClientRect();
      if (!rect.width) return;
      state.hover = true;
      state.x = clamp(((event.clientX - rect.left) / rect.width) * 2 - 1, -1, 1);
      schedule();
    });
    for (const type of ["pointerleave", "pointercancel"]) {
      state.article.addEventListener(type, () => releaseShelf(state));
    }
    // A tap or click on the artwork itself is turns the instrument a quarter.
    state.canvas.addEventListener("click", () => turnShelf(state));
    state.button?.addEventListener("click", () => turnShelf(state));
  }

  if (drop) {
    // The whole hero is the tilt surface, so moving anywhere over the headline
    // leans the drop without having to find its small frame first.
    drop.zone.addEventListener(
      "pointermove",
      (event) => {
        if (event.pointerType === "touch") return;
        const rect = drop.zone.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        drop.tx = clamp(((event.clientX - rect.left) / rect.width) * 2 - 1, -1, 1);
        drop.ty = clamp(((event.clientY - rect.top) / rect.height) * 2 - 1, -1, 1);
      },
      { passive: true }
    );
    for (const type of ["pointerleave", "pointercancel"]) {
      drop.zone.addEventListener(type, () => {
        drop.tx = 0;
        drop.ty = 0;
      });
    }
    drop.wrapper.addEventListener("click", () => kickDrop(drop));
    drop.button?.addEventListener("click", () => kickDrop(drop));
    dropKicker = () => kickDrop(drop);
  }

  function kickDrop(state) {
    if (motionQuery.matches) {
      state.spin += Math.PI / 4;
      state.dirty = true;
      schedule();
      return;
    }
    state.spinVel = Math.min(state.spinVel + 2.6, 6.4);
    state.dirty = true;
    schedule();
  }

  // Offscreen exhibits stop drawing; when they come back they redraw once.
  const visible = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const state = shelfStates.find((s) => s.article === entry.target) || (drop && drop.stage === entry.target ? drop : null);
        if (!state) continue;
        state.near = entry.isIntersecting;
        state.dirty = true;
        if (!state.near) {
          if (state.kind === "shelf") releaseShelf(state);
          else {
            state.tx = 0;
            state.ty = 0;
          }
        }
      }
      schedule();
    },
    { rootMargin: "80px 0px" }
  );
  for (const state of shelfStates) visible.observe(state.article);
  if (drop?.stage) visible.observe(drop.stage);

  for (const state of [...shelfStates, ...(drop ? [drop] : [])]) {
    new ResizeObserver(() => {
      state.dirty = true;
      schedule();
    }).observe(state.canvas);
  }

  motionQuery.addEventListener?.("change", () => {
    for (const state of shelfStates) releaseShelf(state);
    if (drop) {
      drop.tx = 0;
      drop.ty = 0;
      drop.dirty = true;
    }
    for (const state of [...shelfStates, ...(drop ? [drop] : [])]) state.dirty = true;
    schedule();
  });

  document.addEventListener("visibilitychange", () => {
    if (document.hidden) return;
    previous = 0;
    for (const state of shelfStates) {
      state.dirty = true;
    }
    if (drop) drop.dirty = true;
    schedule();
  });

  window.addEventListener(
    "pagehide",
    () => {
      cancelAnimationFrame(raf);
      visible.disconnect();
      renderer.dispose();
      env.dispose();
    },
    { once: true }
  );

  // First paint, then reveal.
  for (const state of shelfStates) draw(state);
  if (drop) {
    applyDropPose(drop, 0, motionQuery.matches);
    draw(drop);
  }
  root.classList.add("three-ready");
  schedule();
}
