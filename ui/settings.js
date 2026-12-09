// Page Réglages : tout s'enregistre dès qu'on change une valeur.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = id => document.getElementById(id);

const VOICES = ['marin', 'cedar', 'coral', 'nova', 'shimmer', 'sage', 'alloy', 'ash', 'ballad', 'echo', 'fable', 'onyx', 'verse'];
const KEYS = [
    { name: 'GROQ_API_KEY', label: 'Groq', role: 'comprendre ta voix (gratuit)', url: 'https://console.groq.com/keys' },
    { name: 'GEMINI_API_KEY', label: 'Gemini', role: 'cerveau gratuit', url: 'https://aistudio.google.com/apikey' },
    { name: 'OPENAI_API_KEY', label: 'OpenAI', role: 'mode ChatGPT et sa voix', url: 'https://platform.openai.com/api-keys' },
];
const PERMS = [
    ['fichiers', 'Fichiers et dossiers', 'Chercher et ouvrir dossiers, fichiers, terminal'],
    ['applications', 'Applications et sites', 'Lancer des applis, ouvrir des adresses web'],
    ['installation', 'Installer des logiciels', 'Tu confirmes toujours dans le terminal'],
    ['clavier_souris', 'Clavier et souris', 'Taper, raccourcis, clics, défilement'],
    ['fenetres', 'Fenêtres', 'Premier plan, réduire, plein écran, fermer'],
    ['recherche_web', 'Recherche sur internet', 'Mode ChatGPT, environ 1 centime par recherche'],
    ['firefox', 'Pilotage de Firefox', 'Lire les pages, cliquer, remplir des champs'],
    ['bureau', 'Applications du bureau', 'Boutons, menus et zones de texte des applis KDE/GTK'],
    ['ecran', "Voir l'écran", "Capture d'écran envoyée à l'IA, seulement quand tu le demandes"],
    ['terminal', 'Terminal Konsole', 'Lire les dernières lignes pour expliquer une erreur, gérer les onglets'],
];
const WHO = { user: 'Toi', assistant: 'Synaptic', action: 'Action', error: 'Erreur', info: 'Info' };

let S = null;

// ---------------------------------------------------------------- utilitaires
function flash(text) {
    const el = $('transcription');
    el.textContent = text;
    clearTimeout(el._timeout);
    el._timeout = setTimeout(() => el.textContent = '', 4000);
}
let noteTimer;
function note(text) {   // petit message dans la page Réglages (le texte central est caché derrière)
    const foot = $('version');
    foot.textContent = text;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => foot.textContent = `Synaptic ${S.version}`, 3000);
}
const money = v => v.toLocaleString('fr-FR', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) + ' $';

async function save(patch) {
    try {
        S.settings = await invoke('save_settings', { new: { ...S.settings, ...patch } });
        window.dispatchEvent(new CustomEvent('synaptic:settings', { detail: S.settings }));
        note('Enregistré');
    } catch (err) {
        note('⚠ ' + err);
        render();
    }
}

// ---------------------------------------------------------------- ouvrir / fermer
function open() { render(); $('settings').hidden = false; $('settings-close').focus(); }
function close() { $('settings').hidden = true; $('settings-open').focus(); }
$('settings-open').addEventListener('click', open);
$('settings-close').addEventListener('click', close);

// ---------------------------------------------------------------- affichage
function render() {
    if (!S) return;
    const s = S.settings;
    $('s-muted').checked = S.muted;
    $('s-local-wake').checked = s.local_wake_word;
    $('s-visible').checked = s.visible_mode;
    $('s-wake-sound').checked = s.wake_sound;
    $('s-echo').checked = s.echo_cancel;
    $('s-follow').value = s.follow_up_seconds;
    $('s-follow-out').textContent = s.follow_up_seconds ? `pendant ${s.follow_up_seconds} s après une réponse` : 'désactivé';
    $('s-openai-model').value = s.openai_model;
    $('s-reasoning').value = s.openai_reasoning;
    $('s-gemini-model').value = s.gemini_model;
    $('s-voice').value = s.openai_voice;
    $('version').textContent = `Synaptic ${S.version}`;
    renderWake();
    renderKeys();
    renderPerms();
    renderCost();
    renderHistory();
    renderRoutines();
    renderShortcuts();
    renderMemory();
    renderCorner();
}

function renderMemory() {
    const list = $('memory');
    list.replaceChildren();
    (S.memory || []).forEach((fact, i) => {
        const li = document.createElement('li');
        li.innerHTML = '<span></span><button class="btn" type="button">Oublier</button>';
        li.querySelector('span').textContent = fact;
        li.querySelector('button').addEventListener('click', async () => {
            try { S.memory = await invoke('forget_memory', { index: i }); renderMemory(); note('Oublié'); }
            catch (err) { note('⚠ ' + err); }
        });
        list.appendChild(li);
    });
    $('memory-empty').hidden = (S.memory || []).length > 0;
}

// ---------- raccourcis ----------
let shortcutTimer = null;
function saveShortcuts() {
    clearTimeout(shortcutTimer);
    shortcutTimer = setTimeout(async () => {
        try { await invoke('save_shortcuts', { list: S.shortcuts.filter(r => r.nom.trim()) }); note('Raccourcis enregistrés'); }
        catch (err) { note('⚠ ' + err); }
    }, 600);
}

const SHORTCUT_HINT = { dossier: '~/Dev/Nathan-OS', playlist: 'https://www.deezer.com/fr/playlist/…', lien: 'https://…' };

function renderShortcuts() {
    const box = $('shortcuts');
    box.replaceChildren();
    S.shortcuts = S.shortcuts || [];
    S.shortcuts.forEach((r, i) => {
        const row = document.createElement('div');
        row.className = 'routine';
        row.innerHTML = `
            <div class="routine-top">
                <input type="text" class="sc-name" spellcheck="false" placeholder="Nom (ex : jeux vidéo)">
                <select><option value="dossier">Dossier</option><option value="playlist">Playlist Deezer</option><option value="lien">Lien</option></select>
                <button class="btn del" type="button">Supprimer</button>
            </div>
            <input type="text" class="sc-value" spellcheck="false">`;
        const name = row.querySelector('.sc-name'), kind = row.querySelector('select'), value = row.querySelector('.sc-value');
        name.value = r.nom;
        kind.value = r.type;
        value.value = r.valeur;
        value.placeholder = SHORTCUT_HINT[r.type] || '';
        name.addEventListener('input', () => { r.nom = name.value; saveShortcuts(); });
        kind.addEventListener('change', () => { r.type = kind.value; value.placeholder = SHORTCUT_HINT[r.type]; saveShortcuts(); });
        value.addEventListener('input', () => { r.valeur = value.value; saveShortcuts(); });
        const del = row.querySelector('.del');
        del.addEventListener('click', () => {
            if (del.dataset.confirm !== '1') { del.dataset.confirm = '1'; del.textContent = 'Confirmer'; return; }
            S.shortcuts.splice(i, 1);
            renderShortcuts();
            saveShortcuts();
        });
        box.appendChild(row);
    });
    $('shortcuts-empty').textContent = S.shortcuts.length ? '' : 'Aucun raccourci pour l\'instant.';
}

$('shortcut-add').addEventListener('click', () => {
    S.shortcuts.push({ nom: '', type: 'playlist', valeur: '' });
    renderShortcuts();
    const inputs = $('shortcuts').querySelectorAll('.sc-name');
    inputs[inputs.length - 1]?.focus();
});

// Raccourci ajouté à la voix : on recharge la liste, sauf pendant qu'on tape dedans.
listen('shortcuts', e => { if (!S || $('shortcuts').contains(document.activeElement)) return; S.shortcuts = e.payload; renderShortcuts(); });

// ---------- routines ----------
let routineTimer = null;
function saveRoutines() {
    clearTimeout(routineTimer);
    routineTimer = setTimeout(async () => {
        // On garde nos objets (les champs affichés y sont liés) : seule une copie nettoyée part au disque.
        try { await invoke('save_routines', { list: S.routines.filter(r => r.nom.trim()) }); note('Routines enregistrées'); }
        catch (err) { note('⚠ ' + err); }
    }, 600);
}

function renderRoutines() {
    const box = $('routines');
    box.replaceChildren();
    S.routines = S.routines || [];
    S.routines.forEach((r, i) => {
        const row = document.createElement('div');
        row.className = 'routine';
        row.innerHTML = `
            <div class="routine-top">
                <input type="text" spellcheck="false" placeholder="Nom (ex : travail)">
                <button class="btn try" type="button">Lancer</button>
                <button class="btn del" type="button">Supprimer</button>
            </div>
            <textarea spellcheck="true" placeholder="Ex : ouvre https://github.com dans Firefox, lance la playlist https://www.deezer.com/fr/playlist/… dans Deezer, ouvre Konsole dans mon dossier Nathan-OS"></textarea>`;
        const name = row.querySelector('input'), steps = row.querySelector('textarea');
        name.value = r.nom;
        steps.value = r.etapes;
        name.addEventListener('input', () => { r.nom = name.value; saveRoutines(); });
        steps.addEventListener('input', () => { r.etapes = steps.value; saveRoutines(); });
        row.querySelector('.try').addEventListener('click', () => {
            if (!r.nom.trim()) return note('Donne-lui un nom d\'abord');
            invoke('submit_text', { text: `routine ${r.nom}` }).then(() => note(`Routine ${r.nom} lancée`)).catch(err => note('⚠ ' + err));
        });
        const del = row.querySelector('.del');
        del.addEventListener('click', () => {
            if (del.dataset.confirm !== '1') { del.dataset.confirm = '1'; del.textContent = 'Confirmer'; return; }
            S.routines.splice(i, 1);
            renderRoutines();
            saveRoutines();
        });
        box.appendChild(row);
    });
    $('routines-empty').textContent = S.routines.length ? '' : 'Aucune routine pour l\'instant.';
}

$('routine-add').addEventListener('click', () => {
    S.routines.push({ nom: '', etapes: '' });
    renderRoutines();
    const inputs = $('routines').querySelectorAll('.routine input');
    inputs[inputs.length - 1]?.focus();
});

function renderWake(p) {
    const el = $('wake-state'), bar = $('wake-bar');
    const state = p?.state || S.wake_model;
    bar.hidden = state !== 'downloading';
    if (state === 'downloading') {
        const pct = Math.round((p?.progress || 0) * 100);
        el.textContent = `Téléchargement du modèle (60 Mo)… ${pct} %`;
        bar.firstElementChild.style.width = pct + '%';
    } else if (state === 'error') {
        el.textContent = 'Modèle indisponible : vérifie ta connexion puis réactive l\'option.';
    } else {
        el.textContent = "Rien n'est envoyé sur internet avant que tu dises « Synaptic ».";
    }
}

function renderKeys() {
    const box = $('keys');
    box.replaceChildren();
    for (const k of KEYS) {
        const st = S.keys[k.name] || { set: false };
        const row = document.createElement('div');
        row.className = 'key-row';
        row.innerHTML = `
            <div class="key-top">
                <span><b></b> <small></small></span>
                <span class="key-state"></span>
            </div>
            <form class="key-form">
                <input type="password" autocomplete="off" spellcheck="false">
                <button class="btn" type="submit">Enregistrer</button>
            </form>
            <button class="link" type="button"></button>`;
        row.querySelector('b').textContent = k.label;
        row.querySelector('small').textContent = k.role;
        const state = row.querySelector('.key-state');
        state.textContent = st.set ? `enregistrée ••••${st.hint}` : 'manquante';
        state.classList.toggle('ok', st.set);
        const input = row.querySelector('input');
        input.placeholder = st.set ? 'Remplacer la clé…' : 'Colle ta clé ici';
        const link = row.querySelector('.link');
        link.textContent = st.set ? 'Supprimer la clé' : 'Obtenir une clé';
        link.addEventListener('click', async () => {
            if (st.set) {
                if (link.dataset.confirm !== '1') { link.dataset.confirm = '1'; link.textContent = 'Confirmer la suppression'; return; }
                await setKey(k.name, '');
            } else {
                invoke('open_external', { url: k.url }).catch(err => note('⚠ ' + err));
            }
        });
        row.querySelector('form').addEventListener('submit', async e => {
            e.preventDefault();
            const v = input.value.trim();
            if (v) await setKey(k.name, v);
        });
        box.appendChild(row);
    }
}

async function setKey(name, value) {
    try {
        const r = await invoke('set_key', { name, value });
        S.keys = r.keys;
        S.settings = r.settings;
        renderKeys();
        window.dispatchEvent(new CustomEvent('synaptic:settings', { detail: S.settings }));
        note(value ? 'Clé enregistrée' : 'Clé supprimée');
    } catch (err) {
        note('⚠ ' + err);
    }
}

function renderPerms() {
    const box = $('perms');
    if (!box.children.length) {
        for (const [id, label, desc] of PERMS) {
            const row = document.createElement('label');
            row.className = 'row';
            row.innerHTML = `<span><span></span><small></small></span><input type="checkbox" class="switch">`;
            row.querySelector('span span').textContent = label;
            row.querySelector('small').textContent = desc;
            const input = row.querySelector('input');
            input.dataset.perm = id;
            input.addEventListener('change', () => save({ permissions: { ...S.settings.permissions, [id]: input.checked } }));
            box.appendChild(row);
        }
    }
    box.querySelectorAll('input').forEach(i => i.checked = !!S.settings.permissions[i.dataset.perm]);
}

function renderCost() {
    $('cost-today').textContent = money(S.usage.today || 0);
    $('cost-month').textContent = money(S.usage.month || 0);
}

function renderHistory() {
    const list = $('history');
    list.replaceChildren();
    for (const e of S.history.slice(-60).reverse()) {
        const li = document.createElement('li');
        li.className = e.kind + (e.ok ? '' : ' fail');
        li.innerHTML = '<time></time><span class="who"></span><span class="txt"></span>';
        li.querySelector('time').textContent = e.time;
        li.querySelector('.who').textContent = WHO[e.kind] || e.kind;
        li.querySelector('.txt').textContent = e.text;
        list.appendChild(li);
    }
    $('history-empty').hidden = S.history.length > 0;
}

// Petit indicateur à côté de la roue crantée : micro coupé ou mise à jour.
function renderCorner() {
    const c = $('corner-status');
    c.classList.toggle('warn', S.muted);
    c.textContent = S.muted ? 'Micro coupé (M)' : S.update ? `Mise à jour ${S.update.version} disponible` : '';
}

// ---------------------------------------------------------------- contrôles
$('s-muted').addEventListener('change', e => setMuted(e.target.checked));
async function setMuted(m) {
    await invoke('set_muted', { muted: m }).catch(err => flash('⚠ ' + err));
    S.muted = m;
    $('s-muted').checked = m;
    renderCorner();
}

$('s-local-wake').addEventListener('change', e => save({ local_wake_word: e.target.checked }));
$('s-visible').addEventListener('change', e => save({ visible_mode: e.target.checked }));
$('s-wake-sound').addEventListener('change', e => save({ wake_sound: e.target.checked }));
$('s-echo').addEventListener('change', e => { save({ echo_cancel: e.target.checked }); note('Pris en compte au prochain démarrage'); });
$('s-follow').addEventListener('input', e => {
    const v = +e.target.value;
    $('s-follow-out').textContent = v ? `pendant ${v} s après une réponse` : 'désactivé';
});
$('s-follow').addEventListener('change', e => save({ follow_up_seconds: +e.target.value }));
$('s-openai-model').addEventListener('change', e => save({ openai_model: e.target.value }));
$('s-reasoning').addEventListener('change', e => save({ openai_reasoning: e.target.value }));
$('s-gemini-model').addEventListener('change', e => save({ gemini_model: e.target.value }));

for (const v of VOICES) {
    const o = document.createElement('option');
    o.value = v;
    o.textContent = v[0].toUpperCase() + v.slice(1);
    $('s-voice').appendChild(o);
}
$('s-voice').addEventListener('change', e => save({ openai_voice: e.target.value }));
$('voice-test').addEventListener('click', () =>
    invoke('preview_voice', { voice: $('s-voice').value }).catch(err => note('⚠ ' + err)));

$('copy-shortcut').addEventListener('click', async () => {
    try { await navigator.clipboard.writeText('Synaptic --ecouter'); note('Commande copiée : Synaptic --ecouter'); }
    catch { note('Commande : Synaptic --ecouter'); }
});

$('new-convo').addEventListener('click', async () => {
    await invoke('new_conversation');
    S.history = [];
    renderHistory();
    note('Nouvelle conversation');
});

// ---------------------------------------------------------------- mises à jour
function showUpdate(info) {
    S.update = info;
    $('update-text').textContent = `Synaptic ${info.version} est disponible`;
    $('update').hidden = false;
    renderCorner();
}
$('update-btn').addEventListener('click', async () => {
    const b = $('update-btn');
    b.disabled = true;
    b.textContent = 'Installation…';
    $('update-bar').hidden = false;
    try { await invoke('install_update'); }
    catch (err) { note('⚠ ' + err); b.disabled = false; b.textContent = 'Réessayer'; $('update-bar').hidden = true; }
});
$('check-update').addEventListener('click', async () => {
    const b = $('check-update');
    b.disabled = true;
    b.textContent = 'Recherche…';
    try {
        const info = await invoke('check_update');
        if (info) showUpdate(info); else note('Synaptic est à jour');
    } catch (err) { note('⚠ ' + err); }
    b.disabled = false;
    b.textContent = 'Rechercher une mise à jour';
});

// ---------------------------------------------------------------- clavier
// Espace : parler · Échap : couper la voix (ou fermer les réglages) · M : micro · Ctrl+, : réglages
document.addEventListener('keydown', e => {
    const typing = /^(INPUT|SELECT|TEXTAREA)$/.test(e.target.tagName) && e.target.type !== 'checkbox' && e.target.type !== 'range';
    if (e.ctrlKey && e.key === ',') { e.preventDefault(); $('settings').hidden ? open() : close(); return; }
    if (e.key === 'Escape') {
        if (!$('settings').hidden) close(); else invoke('stop_speaking');
        return;
    }
    if (typing || e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === 'm' || e.key === 'M') { e.preventDefault(); setMuted(!S.muted); }
    else if (e.code === 'Space' && $('settings').hidden) { e.preventDefault(); invoke('listen_now'); }
});

// ---------------------------------------------------------------- événements du backend
listen('entry', e => { if (!S) return; S.history.push(e.payload); if (!$('settings').hidden) renderHistory(); });
listen('memory', e => { if (!S) return; S.memory = e.payload; renderMemory(); });
listen('usage', e => { if (!S) return; S.usage = e.payload; renderCost(); });
listen('wake_model', e => { if (!S) return; S.wake_model = e.payload.state; renderWake(e.payload); });
listen('muted', e => { if (!S) return; S.muted = e.payload; $('s-muted').checked = e.payload; renderCorner(); });
listen('update', e => S && showUpdate(e.payload));
listen('update_progress', e => {
    const p = e.payload;
    if (p.percent != null) $('update-bar').firstElementChild.style.width = p.percent + '%';
    if (p.done) $('update-btn').textContent = 'Redémarrage…';
});
// Fenêtre cachée dans la barre système : les animations se mettent en pause (économie de CPU).
function setHidden(h) {
    window.synapticHidden = h;
    window.dispatchEvent(new CustomEvent('synaptic:visibility', { detail: !h }));
}
listen('window_visible', e => setHidden(!e.payload));
window.__TAURI__.window?.getCurrentWindow().isVisible().then(v => setHidden(!v)).catch(() => {});
window.addEventListener('synaptic:settings', e => { if (S) S.settings = e.detail; });

invoke('get_state').then(state => {
    S = state;
    render();
    // Clé manquante : on ouvre directement les réglages au bon endroit.
    if (!S.keys.GROQ_API_KEY?.set) { open(); flash('Ajoute ta clé Groq pour que Synaptic t\'entende.'); }
});
