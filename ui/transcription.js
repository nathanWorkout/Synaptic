// Texte au centre : ce que tu as dit, puis la réponse de Synaptic (et les erreurs).
const { listen } = window.__TAURI__.event;
const el = document.getElementById('transcription');

function show(text, ms) {
    el.textContent = text;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', ms);
}

listen('entry', (event) => {
    const e = event.payload;
    if (e.kind === 'user') show(e.text, 5000);
    else if (e.kind === 'assistant') show(e.text, 8000);
    else if (e.kind === 'error') show('⚠ ' + e.text, 8000);
    // La lecture à voix haute est faite côté Rust (src-tauri/src/tts.rs).
});

listen('status', (event) => {
    const { state, detail } = event.payload;
    if (state === 'error' && detail) show('⚠ ' + detail, 8000);
});
