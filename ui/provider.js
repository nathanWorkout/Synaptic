// Sélecteur Gemini (gratuit) / ChatGPT (OpenAI). Le choix est mémorisé entre deux lancements.
import { invoke } from '@tauri-apps/api/core';

const buttons = document.querySelectorAll('#provider-switch button');
const message = document.getElementById('transcription');

function showActive(provider) {
    buttons.forEach(b => b.classList.toggle('active', b.dataset.provider === provider));
}

async function choose(provider) {
    try {
        const active = await invoke('set_provider', { provider });
        localStorage.setItem('provider', active);
        showActive(active);
    } catch (err) {
        message.textContent = '⚠ ' + err;
        clearTimeout(message._timeout);
        message._timeout = setTimeout(() => message.textContent = '', 6000);
        showActive(await invoke('get_provider'));
    }
}

buttons.forEach(b => b.addEventListener('click', () => choose(b.dataset.provider)));

choose(localStorage.getItem('provider') || 'gemini');
