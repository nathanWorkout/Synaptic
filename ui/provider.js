// Sélecteur Gemini (gratuit) / ChatGPT (OpenAI) et case « Lancer au démarrage ».
// Le choix est enregistré côté Rust (~/.config/synaptic/settings.json).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const buttons = document.querySelectorAll('#provider-switch button');
const message = document.getElementById('transcription');

function showActive(provider) {
    buttons.forEach(b => b.classList.toggle('active', b.dataset.provider === provider));
}

function showError(err) {
    message.textContent = '⚠ ' + err;
    clearTimeout(message._timeout);
    message._timeout = setTimeout(() => message.textContent = '', 6000);
}

async function choose(provider) {
    try {
        const settings = await invoke('get_state').then(s => s.settings);
        const saved = await invoke('save_settings', { new: { ...settings, provider } });
        showActive(saved.provider);
        window.dispatchEvent(new CustomEvent('synaptic:settings', { detail: saved }));
    } catch (err) {
        showError(err);
        showActive((await invoke('get_state')).settings.provider);
    }
}

buttons.forEach(b => b.addEventListener('click', () => choose(b.dataset.provider)));
window.addEventListener('synaptic:settings', e => showActive(e.detail.provider));

const autostart = document.getElementById('autostart-toggle');
invoke('get_state').then(s => { showActive(s.settings.provider); autostart.checked = s.autostart; });
autostart.addEventListener('change', async () => {
    try {
        autostart.checked = await invoke('set_autostart', { enabled: autostart.checked });
    } catch (err) {
        autostart.checked = !autostart.checked;
        showError(err);
    }
});
