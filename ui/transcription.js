import { listen } from '@tauri-apps/api/event';

listen('transcription', (event) => {
    const el = document.getElementById('transcription');
    el.textContent = event.payload;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 5000);
});