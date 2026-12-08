// Dictée : un petit clavier sous l'orbe, dont les touches s'allument pendant que le texte est tapé.
const { listen } = window.__TAURI__.event;
const box = document.getElementById('keyboard');
const keys = [];

for (const n of [10, 9, 7, 0]) {
    const row = document.createElement('div');
    row.className = 'kb-row';
    const count = n || 1;
    for (let i = 0; i < count; i++) {
        const k = document.createElement('div');
        k.className = n ? 'kb-key' : 'kb-key kb-space';
        row.appendChild(k);
        keys.push(k);
    }
    box.querySelector('.keys').appendChild(row);
}

let until = 0;
let timer = null;

function tick() {
    if (performance.now() > until) {
        clearInterval(timer);
        timer = null;
        box.classList.remove('typing');
        return;
    }
    // Une lettre, parfois un espace : ça ressemble à quelqu'un qui tape.
    const k = Math.random() < 0.18 ? keys[keys.length - 1] : keys[Math.floor(Math.random() * (keys.length - 1))];
    k.classList.add('on');
    setTimeout(() => k.classList.remove('on'), 90);
}

listen('dictation', (e) => {
    box.hidden = !e.payload;
});

listen('dictation-typing', (e) => {
    box.hidden = false;
    box.classList.add('typing');
    // Même rythme que la vraie frappe (35 ms par lettre, 12 ms pour les longues phrases).
    until = performance.now() + Math.min(8000, 200 + e.payload * (e.payload > 60 ? 22 : 45));
    if (!timer) timer = setInterval(tick, 70);
});
