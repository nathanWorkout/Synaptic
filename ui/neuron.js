// Le neurone de Synaptic : une cellule dessinée comme sous un microscope.
//   idle      respire doucement
//   listening anneau qui pulse autour du corps cellulaire
//   hearing   le corps gonfle avec ta voix, des influx remontent vers lui
//   thinking  des influx (magenta) convergent des dendrites vers le corps
//   speaking  des influx (vert) partent du corps vers les extrémités
//   muted     éteint
// API : Neuron.setState(state), Neuron.setLevel(0..1)
{
  const host = document.getElementById('neuron');
  const canvas = document.getElementById('neuron-canvas');
  const ctx = canvas.getContext('2d');
  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;

  let W = 0, H = 0, dpr = 1, cache = null, colors = null;
  let state = 'idle', level = 0, shownLevel = 0;
  let branches = [];      // polylignes en coordonnées relatives (unité = taille du neurone)
  let impulses = [];      // { b, t, dir, speed, size }
  let last = performance.now();

  // ---------- forme : générée une fois, toujours la même (aléa déterministe) ----------
  let seed = 20251207;
  const rnd = () => (seed = seed * 16807 % 2147483647) / 2147483647;

  function grow(x, y, angle, length, width, depth) {
    const pts = [[x, y]];
    const steps = 14;
    let a = angle;
    for (let i = 1; i <= steps; i++) {
      a += (rnd() - .5) * .45;
      x += Math.cos(a) * length / steps;
      y += Math.sin(a) * length / steps;
      pts.push([x, y]);
    }
    const b = { pts, width, depth, len: [] };
    let total = 0;
    b.len.push(0);
    for (let i = 1; i < pts.length; i++) {
      total += Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1]);
      b.len.push(total);
    }
    b.total = total;
    branches.push(b);
    if (depth < 2) {
      const kids = depth === 0 ? 2 + Math.floor(rnd() * 2) : 1 + Math.floor(rnd() * 2);
      for (let k = 0; k < kids; k++) {
        const at = 4 + Math.floor(rnd() * (steps - 6));
        const [px, py] = pts[at];
        const side = rnd() < .5 ? -1 : 1;
        grow(px, py, a + side * (.5 + rnd() * .6) - (a - angle) * .5, length * (.38 + rnd() * .22), width * .55, depth + 1);
      }
    }
  }

  function build() {
    branches = [];
    seed = 20251207;
    const n = 7;
    for (let i = 0; i < n; i++) {
      const a = (i / n) * Math.PI * 2 + (rnd() - .5) * .5;
      grow(Math.cos(a) * .1, Math.sin(a) * .1, a, .34 + rnd() * .16, .034, 0);
    }
    // l'axone : plus long, vers le bas à droite
    grow(.07, .08, .75, .62, .03, 1);
  }
  build();

  // ---------- couleurs lues dans le CSS (suivent le thème clair / sombre) ----------
  // Couleur CSS quelconque (light-dark, oklch…) -> [r, g, b], lue en peignant un pixel.
  const px = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  function toRGB(css) {
    px.clearRect(0, 0, 1, 1);
    px.fillStyle = '#000';
    px.fillStyle = css;
    px.fillRect(0, 0, 1, 1);
    const d = px.getImageData(0, 0, 1, 1).data;
    return [d[0], d[1], d[2]];
  }
  function readColors() {
    const probe = document.createElement('i');
    document.body.appendChild(probe);
    const resolve = name => { probe.style.color = `var(${name})`; return toRGB(getComputedStyle(probe).color); };
    colors = {
      cell: resolve('--cell'), stain: resolve('--stain'),
      dark: matchMedia('(prefers-color-scheme: dark)').matches,
    };
    probe.remove();
  }

  const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;

  function geometry() {
    // Le neurone (dendrites + axone) tient dans environ ±0,62 unité : on le garde entier dans le cadre.
    const size = Math.min(W / 1.25, H / 1.12);
    return { cx: W * .5 - size * .04, cy: H * .5 - size * .03, s: size };
  }

  function pointAt(b, t) {
    const d = t * b.total;
    let i = 1;
    while (i < b.len.length - 1 && b.len[i] < d) i++;
    const f = (d - b.len[i - 1]) / Math.max(1e-6, b.len[i] - b.len[i - 1]);
    const [x0, y0] = b.pts[i - 1], [x1, y1] = b.pts[i];
    return [x0 + (x1 - x0) * f, y0 + (y1 - y0) * f];
  }

  // ---------- partie fixe (dendrites + cellules floues au fond) en cache ----------
  function renderCache() {
    cache = document.createElement('canvas');
    cache.width = W * dpr; cache.height = H * dpr;
    const c = cache.getContext('2d');
    c.scale(dpr, dpr);
    const { cx, cy, s } = geometry();

    // cellules voisines, hors du plan de netteté
    let sd = 99;
    const r2 = () => (sd = sd * 16807 % 2147483647) / 2147483647;
    for (let i = 0; i < 14; i++) {
      const x = r2() * W, y = r2() * H, r = 6 + r2() * 26;
      const g = c.createRadialGradient(x, y, 0, x, y, r);
      g.addColorStop(0, rgba(i % 3 ? colors.cell : colors.stain, colors.dark ? .16 : .1));
      g.addColorStop(1, rgba(colors.cell, 0));
      c.fillStyle = g;
      c.beginPath(); c.arc(x, y, r, 0, 7); c.fill();
    }

    c.lineCap = 'round';
    c.lineJoin = 'round';
    if (colors.dark) { c.shadowColor = rgba(colors.cell, .55); c.shadowBlur = 10; }
    for (const b of branches) {
      for (let i = 1; i < b.pts.length; i++) {
        const taper = 1 - (i / b.pts.length) * .8;
        c.strokeStyle = rgba(colors.cell, (colors.dark ? .85 : .75) * (b.depth ? .8 : 1));
        c.lineWidth = Math.max(.8, b.width * s * taper);
        c.beginPath();
        c.moveTo(cx + b.pts[i - 1][0] * s, cy + b.pts[i - 1][1] * s);
        c.lineTo(cx + b.pts[i][0] * s, cy + b.pts[i][1] * s);
        c.stroke();
      }
      // épines dendritiques
      const [tx, ty] = b.pts[b.pts.length - 1];
      c.fillStyle = rgba(colors.cell, .9);
      c.beginPath(); c.arc(cx + tx * s, cy + ty * s, Math.max(1.2, b.width * s * .35), 0, 7); c.fill();
    }
  }

  function resize() {
    const r = host.getBoundingClientRect();
    W = Math.max(1, r.width); H = Math.max(1, r.height);
    dpr = Math.min(2, devicePixelRatio || 1);
    canvas.width = W * dpr; canvas.height = H * dpr;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    readColors();
    renderCache();
  }
  const ro = new ResizeObserver(resize);
  ro.observe(host);
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', resize);

  // ---------- influx nerveux ----------
  function spawn(dir) {
    const tips = branches.filter(b => b.depth > 0 || rnd() < .5);
    const b = tips[Math.floor(Math.random() * tips.length)];
    impulses.push({ b, t: dir < 0 ? 1 : 0, dir, speed: .55 + Math.random() * .5, size: 2 + Math.random() * 2.2 });
  }

  // ---------- image ----------
  function frame(now) {
    const dt = Math.min(.05, (now - last) / 1000);
    last = now;
    if (!W || !cache) { requestAnimationFrame(frame); return; }
    shownLevel += (level - shownLevel) * Math.min(1, dt * 12);
    const { cx, cy, s } = geometry();
    const time = now / 1000;
    const muted = state === 'muted';

    ctx.clearRect(0, 0, W, H);
    ctx.globalAlpha = muted ? .28 : state === 'idle' ? .78 + Math.sin(time * 1.3) * .08 : 1;
    ctx.drawImage(cache, 0, 0, W, H);
    ctx.globalAlpha = 1;

    // création des influx selon l'état
    if (!reduced && !muted) {
      if (state === 'thinking' && Math.random() < dt * 14) spawn(-1);
      if (state === 'speaking' && Math.random() < dt * 16) spawn(1);
      if (state === 'hearing' && Math.random() < dt * 30 * shownLevel) spawn(-1);
      if (state === 'idle' && Math.random() < dt * .5) spawn(Math.random() < .5 ? 1 : -1);
    }
    impulses = impulses.filter(p => (p.t += p.dir * p.speed * dt * (state === 'idle' ? .5 : 1)) >= 0 && p.t <= 1);
    for (const p of impulses) {
      const [x, y] = pointAt(p.b, p.t);
      const col = p.dir < 0 ? colors.stain : colors.cell;
      const g = ctx.createRadialGradient(cx + x * s, cy + y * s, 0, cx + x * s, cy + y * s, p.size * 3);
      g.addColorStop(0, rgba(col, 1));
      g.addColorStop(.35, rgba(col, .6));
      g.addColorStop(1, rgba(col, 0));
      ctx.fillStyle = g;
      ctx.beginPath(); ctx.arc(cx + x * s, cy + y * s, p.size * 3, 0, 7); ctx.fill();
    }

    // corps cellulaire
    const breathe = reduced ? 0 : Math.sin(time * 1.6) * .04;
    const speakPulse = state === 'speaking' && !reduced ? Math.abs(Math.sin(time * 7.5)) * .12 : 0;
    const R = s * .085 * (1 + breathe + shownLevel * .45 + speakPulse);
    const body = ctx.createRadialGradient(cx - R * .25, cy - R * .3, R * .1, cx, cy, R * 1.25);
    body.addColorStop(0, rgba(colors.cell, muted ? .35 : 1));
    body.addColorStop(.7, rgba(colors.cell, muted ? .25 : .85));
    body.addColorStop(1, rgba(colors.cell, 0));
    ctx.fillStyle = body;
    ctx.beginPath(); ctx.arc(cx, cy, R * 1.25, 0, 7); ctx.fill();

    // noyau
    ctx.fillStyle = rgba(state === 'error' ? colors.stain : colors.stain, muted ? .3 : .9);
    ctx.beginPath(); ctx.arc(cx + R * .1, cy - R * .05, R * .38, 0, 7); ctx.fill();

    // anneau d'écoute
    if ((state === 'listening' || state === 'hearing') && !reduced) {
      const k = (time * .9) % 1;
      ctx.strokeStyle = rgba(colors.stain, (1 - k) * .8);
      ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(cx, cy, R * (1.4 + k * 1.6), 0, 7); ctx.stroke();
    } else if (state === 'listening' || state === 'hearing') {
      ctx.strokeStyle = rgba(colors.stain, .7);
      ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(cx, cy, R * 1.8, 0, 7); ctx.stroke();
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);

  window.Neuron = {
    setState(s) { state = s; if (s === 'muted') impulses = []; },
    setLevel(v) { level = Math.max(0, Math.min(1, v || 0)); },
  };
}
