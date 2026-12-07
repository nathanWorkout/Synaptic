var AVG_BREAK_POINT_HIT = false,
SHOW_STAR_FIELD = false,
SHOW_WAVEFORM = true,
SHOW_AVERAGE = true,
    fftSize = 1024,

    background_color = "rgba(2, 4, 8, 1)",
    background_gradient_color_1 = "#020408",
    background_gradient_color_2 = "#060b14",
    background_gradient_color_3 = "#0a1628",

    stars_color = "#1a2a4a",
    stars_color_2 = "#4488ff",
    stars_color_special = "#6c63ff",
    TOTAL_STARS = 1500,
    STARS_BREAK_POINT = 140,
    stars = [],

    waveform_color = "rgba(10, 20, 50, 0.05)",
    waveform_color_2 = "rgba(0,0,0,0)",
    waveform_line_color = "rgba(68, 136, 255, 0.15)",
    waveform_line_color_2 = "rgba(68, 136, 255, 0.9)",
    waveform_tick = 0.05,
    TOTAL_POINTS = fftSize / 2,
    points = [],
    avg_circle,

    bubble_avg_color = "rgba(10, 20, 50, 0.1)",
    bubble_avg_color_2 = "rgba(10, 20, 50, 0.05)",
    bubble_avg_line_color = "rgba(68, 136, 255, 0.4)",
    bubble_avg_line_color_2 = "rgba(108, 99, 255, 1)",
    bubble_avg_tick = 0.001,
    TOTAL_AVG_POINTS = 64,
    AVG_BREAK_POINT = 100,
    avg_points = [],

    AudioContext = (window.AudioContext || window.webkitAudioContext),
    floor = Math.floor,
    round = Math.round,
    random = Math.random,
    sin = Math.sin,
    cos = Math.cos,
    PI = Math.PI,
    PI_TWO = PI * 2,
    PI_HALF = PI / 180,

    w = 0, h = 0, cx = 0, cy = 0,
    playing = false,
    startedAt, pausedAt,
    rotation = 0,
    avg, ctx, actx, asource, gainNode, analyser, frequencyData, frequencyDataLength, timeData;

window.addEventListener('load', initialize, false);
window.addEventListener('resize', resizeHandler, false);
// Fenêtre cachée : on coupe la capture micro de la page (Rust garde son propre micro),
// et on la reprend quand la fenêtre réapparaît.
var micStream = null, micSource = null;
window.addEventListener('synaptic:visibility', e => {
    if (!actx || !gainNode) return;
    if (!e.detail) {
        if (micStream) micStream.getTracks().forEach(t => t.stop());
        if (micSource) micSource.disconnect();
        micStream = micSource = null;
        actx.suspend();
    } else if (!micStream) {
        actx.resume();
        navigator.mediaDevices.getUserMedia({ audio: true }).then(stream => {
            micStream = stream;
            micSource = actx.createMediaStreamSource(stream);
            micSource.connect(gainNode);
        }).catch(err => console.error('Micro non autorisé :', err));
    }
});
// WebKit peut démarrer l'AudioContext en pause : on le relance au premier clic (bouton Démarrer).
document.addEventListener('click', () => { if (actx && actx.state === 'suspended') actx.resume(); });

function initialize() {
    if (!AudioContext) return;

    //ctx = document.createElement('canvas').getContext('2d');
    actx = new AudioContext();
    //document.body.appendChild(ctx.canvas);
    ctx = document.getElementById('wave').getContext('2d');

    navigator.mediaDevices.getUserMedia({ audio: true }).then(stream => {
        analyser = actx.createAnalyser();
        gainNode = actx.createGain();
        gainNode.gain.value = 1;

        analyser.fftSize = fftSize;
        analyser.minDecibels = -100;
        analyser.maxDecibels = -30;
        analyser.smoothingTimeConstant = 0.8;

        micStream = stream;
        micSource = actx.createMediaStreamSource(stream);
        micSource.connect(gainNode);
        gainNode.connect(analyser);

        frequencyDataLength = analyser.frequencyBinCount;
        frequencyData = new Uint8Array(frequencyDataLength);
        timeData = new Uint8Array(frequencyDataLength);

        createStarField();
        createPoints();
        playing = true;
        animate();
    }).catch(err => {
        console.error('Micro non autorisé :', err);
    });

    resizeHandler();
}

function getAvg(values) {
    var value = 0;
    values.forEach(function(v) { value += v; });
    return value / values.length;
}

function animate() {
    if (!playing) return;
    window.requestAnimationFrame(animate);
    if (document.hidden || window.synapticHidden) return; // fenêtre cachée : on ne dessine rien
    analyser.getByteFrequencyData(frequencyData);
    analyser.getByteTimeDomainData(timeData);
    avg = getAvg([].slice.call(frequencyData)) * gainNode.gain.value;
    AVG_BREAK_POINT_HIT = (avg > AVG_BREAK_POINT);

    clearCanvas();
    if (SHOW_STAR_FIELD) drawStarField();
    if (SHOW_AVERAGE) drawAverageCircle();
    if (SHOW_WAVEFORM) drawWaveform();
}
/*
function clearCanvas() {
    var gradient = ctx.createLinearGradient(0, 0, 0, h);
    gradient.addColorStop(0, background_gradient_color_1);
    gradient.addColorStop(0.96, background_gradient_color_2);
    gradient.addColorStop(1, background_gradient_color_3);

    ctx.beginPath();
    ctx.globalCompositeOperation = "source-over";
    ctx.fillStyle = gradient;
    ctx.fillRect(0, 0, w, h);
    ctx.fill();
    ctx.closePath();
    gradient = null;
}
*/
function clearCanvas() {
    ctx.clearRect(0, 0, w, h);
}

function drawStarField() {
    var i, len, p, tick;
    for (i = 0, len = stars.length; i < len; i++) {
        p = stars[i];
        tick = (AVG_BREAK_POINT_HIT) ? (avg/20) : (avg/50);
        p.x += p.dx * tick;
        p.y += p.dy * tick;
        p.z += p.dz;
        p.dx += p.ddx;
        p.dy += p.ddy;
        p.radius = 0.2 + ((p.max_depth - p.z) * .1);

        if (p.x < -cx || p.x > cx || p.y < -cy || p.y > cy) {
            stars[i] = new Star();
            continue;
        }

        ctx.beginPath();
        ctx.globalCompositeOperation = "lighter";
        ctx.fillStyle = p.color;
        ctx.arc(p.x + cx, p.y + cy, p.radius, PI_TWO, false);
        ctx.fill();
        ctx.closePath();
    }
    i = len = p = tick = null;
}

function drawAverageCircle() {
    ctx.strokeStyle = AVG_BREAK_POINT_HIT ? bubble_avg_line_color_2 : bubble_avg_line_color;
    ctx.fillStyle = AVG_BREAK_POINT_HIT ? bubble_avg_color_2 : bubble_avg_color;
    ctx.beginPath();
    ctx.lineWidth = 1;
    ctx.arc(cx, cy, (avg + avg_circle.radius), 0, PI_TWO, false);
    ctx.stroke();
    ctx.fill();
    ctx.closePath();
}

function drawWaveform() {
    var i, len, p, value, xc, yc, drawHorizontal, percent, height, offset, barWidth;

    if (AVG_BREAK_POINT_HIT) {
        rotation += waveform_tick;
        ctx.strokeStyle = waveform_line_color_2;
        ctx.fillStyle = waveform_color_2;
        drawHorizontal = true;
    } else {
        rotation += -waveform_tick;
        ctx.strokeStyle = waveform_line_color;
        ctx.fillStyle = waveform_color;
    }

    ctx.beginPath();
    ctx.lineWidth = 1;
    ctx.lineCap = "round";
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(rotation);
    ctx.translate(-cx, -cy);
    ctx.moveTo(points[0].dx, points[0].dy);

    for (i = 0, len = TOTAL_POINTS; i < len - 1; i++) {
        p = points[i];
        value = timeData[i];
        p.dx = p.x + value * sin(PI_HALF * p.angle);
        p.dy = p.y + value * cos(PI_HALF * p.angle);
        xc = (p.dx + points[i+1].dx) / 2;
        yc = (p.dy + points[i+1].dy) / 2;
        ctx.quadraticCurveTo(p.dx, p.dy, xc, yc);
    }

    value = timeData[i];
    p = points[i];
    p.dx = p.x + value * sin(PI_HALF * p.angle);
    p.dy = p.y + value * cos(PI_HALF * p.angle);
    xc = (p.dx + points[0].dx) / 2;
    yc = (p.dy + points[0].dy) / 2;
    ctx.quadraticCurveTo(p.dx, p.dy, xc, yc);
    ctx.quadraticCurveTo(xc, yc, points[0].dx, points[0].dy);
    ctx.stroke();
    ctx.fill();
    ctx.restore();
    ctx.closePath();

    if (drawHorizontal) {
        ctx.beginPath();
        for (i = 0, len = TOTAL_POINTS; i < len; i++) {
            value = timeData[i];
            percent = (value / 256);
            height = (h * percent);
            offset = (h - height - 1);
            barWidth = (w / TOTAL_POINTS);
            ctx.fillStyle = waveform_line_color_2;
            ctx.fillRect(i * barWidth, offset, 1, 1);
        }
        ctx.stroke();
        ctx.fill();
        ctx.closePath();
    }

    i = len = p = value = xc = yc = drawHorizontal = percent = height = offset = barWidth = null;
}

function Star() {
    var xc, yc;
    this.x = Math.random() * w - cx;
    this.y = Math.random() * h - cy;
    this.z = this.max_depth = Math.max(w/h);
    this.radius = 0.2;

    xc = this.x > 0 ? 1 : -1;
    yc = this.y > 0 ? 1 : -1;

    if (Math.abs(this.x) > Math.abs(this.y)) {
        this.dx = 1.0;
        this.dy = Math.abs(this.y / this.x);
    } else {
        this.dx = Math.abs(this.x / this.y);
        this.dy = 1.0;
    }

    this.dx *= xc;
    this.dy *= yc;
    this.dz = -0.1;
    this.ddx = .001 * this.dx;
    this.ddy = .001 * this.dy;

    this.color = (avg > AVG_BREAK_POINT + 10) ? stars_color_2 :
                 (avg > STARS_BREAK_POINT) ? stars_color_special : stars_color;
    xc = yc = null;
}

function createStarField() {
    var i = -1;
    while(++i < TOTAL_STARS) stars.push(new Star());
    i = null;
}

function Point(config) {
    this.index = config.index;
    this.angle = (this.index * 360) / TOTAL_POINTS;

    this.updateDynamics = function() {
        this.radius = Math.abs(w, h) / 10;
        this.x = cx + this.radius * sin(PI_HALF * this.angle);
        this.y = cy + this.radius * cos(PI_HALF * this.angle);
    }

    this.updateDynamics();
    this.value = Math.random() * 256;
    this.dx = this.x + this.value * sin(PI_HALF * this.angle);
    this.dy = this.y + this.value * cos(PI_HALF * this.angle);
}

function AvgCircle() {
    this.update = function() {
        this.radius = (Math.abs(w, h) / 10);
    }
    this.update();
}

function createPoints() {
    var i = -1;
    while(++i < TOTAL_POINTS) points.push(new Point({index: i+1}));
    avg_circle = new AvgCircle();
    i = null;
}

function resizeHandler() {
    w = window.innerWidth;
    h = window.innerHeight;
    cx = w / 2;
    cy = h / 2;
    ctx.canvas.width = w;
    ctx.canvas.height = h;
    points.forEach(function(p) { p.updateDynamics(); });
    if (avg_circle) avg_circle.update();
}