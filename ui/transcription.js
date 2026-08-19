import { listen } from '@tauri-apps/api/event';

let audioUnlocked = false;

function unlockAudio() {
    if (audioUnlocked) return;
    speechSynthesis.cancel();
    speechSynthesis.speak(new SpeechSynthesisUtterance(''));
    audioUnlocked = true;
}

document.addEventListener('click', unlockAudio);
document.addEventListener('keydown', unlockAudio);

listen('transcription', (event) => {
    const el = document.getElementById('transcription');
    el.textContent = event.payload;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 5000);
});

listen('gemini_reply', (event) => {
    console.log('Gemini reply reçu:', event.payload);

    const el = document.getElementById('transcription');
    el.textContent = event.payload;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 8000);

    unlockAudio();
    setTimeout(() => {
        const utterance = new SpeechSynthesisUtterance(event.payload);
        utterance.lang = 'fr-FR';
        speechSynthesis.speak(utterance);
    }, 100);
});