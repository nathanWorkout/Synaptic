import { listen } from '@tauri-apps/api/event';

listen('transcription', (event) => {
    const el = document.getElementById('transcription');
    el.textContent = event.payload;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 5000);
});

listen('assistant_reply', (event) => {
    console.log('Réponse reçue:', event.payload);

    const el = document.getElementById('transcription');
    el.textContent = event.payload;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 8000);
    // La lecture à voix haute est faite côté Rust (src-tauri/src/tts.rs).
});