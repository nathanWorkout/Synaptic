// Interface de Synaptic : état, journal, réglages.
{
  const { invoke } = window.__TAURI__.core;
  const { listen } = window.__TAURI__.event;
  const $ = id => document.getElementById(id);

  const VOICES = ['marin', 'cedar', 'coral', 'nova', 'shimmer', 'sage', 'alloy', 'ash', 'ballad', 'echo', 'fable', 'onyx', 'verse'];
  const KEYS = [
    { name: 'GROQ_API_KEY', label: 'Groq', role: 'Comprendre ta voix (gratuit)', url: 'https://console.groq.com/keys' },
    { name: 'GEMINI_API_KEY', label: 'Gemini', role: 'Cerveau du mode gratuit', url: 'https://aistudio.google.com/apikey' },
    { name: 'OPENAI_API_KEY', label: 'OpenAI', role: 'Mode ChatGPT, voix naturelle, recherche web', url: 'https://platform.openai.com/api-keys' },
  ];
  const PERMS = [
    ['fichiers', 'Fichiers et dossiers', 'Chercher, lister et ouvrir des dossiers, des fichiers et des terminaux.'],
    ['applications', 'Applications et sites', 'Lancer des applications et ouvrir des adresses web.'],
    ['installation', 'Installation de logiciels', 'Préparer une installation : tu confirmes toujours dans le terminal.'],
    ['clavier_souris', 'Clavier et souris', 'Taper du texte, des raccourcis, cliquer et faire défiler.'],
    ['fenetres', 'Fenêtres', 'Mettre au premier plan, réduire, plein écran, fermer.'],
    ['recherche_web', 'Recherche sur internet', 'Actualité, météo, prix (mode ChatGPT, environ 1 centime par recherche).'],
    ['firefox', 'Pilotage de Firefox', 'Lire les pages, cliquer et remplir des champs. Ouvre un port local (127.0.0.1:9222).'],
    ['bureau', 'Applications du bureau', 'Lire et utiliser les fenêtres KDE et GTK (boutons, menus, zones de texte).'],
  ];
  const STATES = {
    idle: ['Dis « Synaptic »', "Je t'écoute dès que tu m'appelles."],
    listening: ["Je t'écoute", 'Parle maintenant.'],
    hearing: ["Je t'entends…", ''],
    thinking: ['Je réfléchis…', ''],
    speaking: ['Je réponds', 'Dis « Synaptic » ou appuie sur Échap pour me couper.'],
    muted: ['Micro coupé', 'Appuie sur M ou sur le micro pour le rallumer.'],
    error: ['Un souci', ''],
  };

  let S = null;            // état complet renvoyé par get_state
  let current = 'idle';

  // ---------------------------------------------------------------- utilitaires
  let toastTimer;
  function toast(msg) {
    const t = $('toast');
    t.textContent = msg;
    t.hidden = false;
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => (t.hidden = true), 3200);
  }
  const money = v => (v < 0.01 && v > 0 ? '< 0,01 $' : v.toLocaleString('fr-FR', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) + ' $');
  async function call(cmd, args) {
    try { return await invoke(cmd, args); }
    catch (e) { toast(String(e)); throw e; }
  }

  // ---------------------------------------------------------------- état
  function setStatus({ state, detail }) {
    current = state || 'idle';
    const [title, fallback] = STATES[current] || STATES.idle;
    $('app').dataset.state = current;
    $('status-title').textContent = title;
    const generic = ["Dis « Synaptic »", "Je t'écoute", 'Micro coupé'];
    $('status-detail').textContent = detail && !generic.includes(detail) ? detail : fallback;
    $('talk-label').textContent = current === 'listening' || current === 'hearing' ? "J'écoute…" : current === 'speaking' ? 'Interrompre' : 'Parler';
    $('stop-btn').disabled = current !== 'speaking';
    window.Neuron?.setState(current);
  }

  function setMuted(m) {
    $('mute-btn').setAttribute('aria-pressed', String(m));
    $('mute-btn').setAttribute('aria-label', m ? 'Rallumer le micro' : 'Couper le micro');
  }

  function renderMode() {
    const p = S.settings.provider;
    document.querySelectorAll('.segmented button').forEach(b => b.setAttribute('aria-checked', String(b.dataset.provider === p)));
    const chip = $('mode-chip');
    chip.dataset.provider = p;
    chip.textContent = p === 'openai' ? `ChatGPT, ${S.settings.openai_model}` : 'Gemini, gratuit';
  }

  function renderCost() {
    const u = S.usage || { today: 0, month: 0 };
    const line = u.month > 0
      ? `Estimation OpenAI : ${money(u.today)} aujourd'hui, ${money(u.month)} ce mois-ci.`
      : S.settings.provider === 'openai' ? 'Aucune dépense OpenAI ce mois-ci.' : 'Mode gratuit : aucune dépense.';
    $('cost').textContent = line;
    $('cost-detail').textContent = `${line} C'est une estimation calculée par Synaptic d'après les tarifs publics ; le montant exact est sur ton compte OpenAI.`;
  }

  function renderOnboarding() {
    const groq = S.keys.GROQ_API_KEY?.set;
    const brain = S.keys.GEMINI_API_KEY?.set || S.keys.OPENAI_API_KEY?.set;
    const ob = $('onboard');
    if (!groq || !brain) {
      $('onboard-text').textContent = !groq
        ? "Pour comprendre ta voix, j'ai besoin d'une clé Groq. Elle est gratuite et prend une minute à créer."
        : "Il me manque un cerveau : ajoute une clé Gemini (gratuite) ou OpenAI.";
      ob.hidden = false;
    } else {
      ob.hidden = true;
    }
  }

  function renderWake(info) {
    const st = info?.state || S.wake_model;
    const on = S.settings.local_wake_word;
    const chip = $('wake-chip');
    const bar = $('wake-progress');
    chip.hidden = !on;
    if (st === 'downloading') {
      const pct = Math.round((info?.progress || 0) * 100);
      chip.textContent = `Écoute privée : préparation ${pct} %`;
      bar.hidden = false;
      bar.firstElementChild.style.width = pct + '%';
    } else {
      bar.hidden = true;
      chip.textContent = st === 'ready' ? 'Écoute privée' : st === 'error' ? 'Écoute privée indisponible' : 'Écoute privée : en attente';
    }
    chip.title = st === 'ready'
      ? 'Le mot « Synaptic » est détecté sur ton PC : rien ne part sur internet avant.'
      : (info?.detail || '');
  }

  // ---------------------------------------------------------------- journal
  function entryNode(e) {
    const li = document.createElement('li');
    li.className = `entry entry-${e.kind}` + (e.kind === 'action' && !e.ok ? ' failed' : '');
    const time = document.createElement('time');
    time.textContent = e.time || '';
    const p = document.createElement('p');
    p.textContent = e.text;
    li.append(time, p);
    return li;
  }

  function renderCaption() {
    const h = S.history;
    const lastUser = [...h].reverse().find(e => e.kind === 'user');
    const lastReply = [...h].reverse().find(e => e.kind === 'assistant' || e.kind === 'error');
    $('heard').hidden = !lastUser;
    if (lastUser) $('heard').textContent = lastUser.text;
    $('reply').hidden = !lastReply;
    if (lastReply) $('reply').textContent = lastReply.text;
  }

  function renderJournal() {
    const list = $('journal');
    list.replaceChildren(...S.history.map(entryNode));
    $('journal-empty').hidden = S.history.length > 0;
    list.parentElement.scrollTop = list.parentElement.scrollHeight;
    renderCaption();
  }

  function addEntry(e) {
    S.history.push(e);
    $('journal').append(entryNode(e));
    $('journal-empty').hidden = true;
    const v = $('view-journal');
    v.scrollTop = v.scrollHeight;
    renderCaption();
  }

  // ---------------------------------------------------------------- réglages
  async function saveSettings(patch, quiet) {
    const next = { ...S.settings, ...patch, permissions: { ...S.settings.permissions, ...(patch.permissions || {}) } };
    try {
      S.settings = await invoke('save_settings', { new: next });
      renderMode(); renderCost(); renderWake();
      if (!quiet) toast('Enregistré');
    } catch (e) {
      toast(String(e));
      renderSettings();
      if (String(e).includes('OpenAI')) openSettings('OPENAI_API_KEY');
    }
  }

  function renderVoices() {
    const box = $('voices');
    box.replaceChildren(...VOICES.map(v => {
      const el = document.createElement('div');
      el.className = 'voice';
      el.setAttribute('aria-pressed', String(S.settings.openai_voice === v));
      el.innerHTML = `<button type="button" class="voice-pick"></button><button type="button" class="voice-play" aria-label="Écouter la voix ${v}"><svg viewBox="0 0 12 12"><path d="M3 1.5v9l7.5-4.5z"/></svg></button>`;
      const pick = el.querySelector('.voice-pick');
      pick.textContent = v;
      pick.style.cssText = 'border:0;background:none;font-weight:600;padding:0;flex:1;text-align:left';
      pick.onclick = () => { saveSettings({ openai_voice: v }); box.querySelectorAll('.voice').forEach(x => x.setAttribute('aria-pressed', String(x === el))); };
      el.querySelector('.voice-play').onclick = () => call('preview_voice', { voice: v }).then(() => toast(`Écoute de ${v}…`)).catch(() => {});
      return el;
    }));
  }

  function renderKeys() {
    $('keys').replaceChildren(...KEYS.map(k => {
      const st = S.keys[k.name] || {};
      const row = document.createElement('div');
      row.className = 'key-row';
      row.innerHTML = `
        <div class="key-top"><strong></strong><span class="key-state"></span></div>
        <p class="hint" style="margin:0"></p>
        <div class="key-line">
          <input type="password" spellcheck="false" autocomplete="off">
          <button class="btn" type="button" data-act="save">Enregistrer</button>
        </div>
        <div class="copyline">
          <button class="btn btn-small" type="button" data-act="get">Créer une clé</button>
          ${st.set ? '<button class="btn btn-small" type="button" data-act="remove">Retirer</button>' : ''}
        </div>`;
      row.querySelector('strong').textContent = k.label;
      row.querySelector('.hint').textContent = k.role;
      const state = row.querySelector('.key-state');
      state.textContent = st.set ? `Configurée, se termine par ${st.hint}` : 'Manquante';
      state.classList.toggle('ok', !!st.set);
      const input = row.querySelector('input');
      input.id = 'key-' + k.name;
      input.placeholder = st.set ? 'Coller une nouvelle clé pour la remplacer' : 'Coller la clé ici';
      input.setAttribute('aria-label', `Clé ${k.label}`);
      const save = async value => {
        try {
          const r = await invoke('set_key', { name: k.name, value });
          S.keys = r.keys; S.settings = r.settings;
          renderKeys(); renderOnboarding(); renderMode();
          toast(value ? `Clé ${k.label} enregistrée` : `Clé ${k.label} retirée`);
        } catch (e) { toast(String(e)); }
      };
      row.querySelector('[data-act=save]').onclick = () => input.value.trim() && save(input.value.trim());
      input.onkeydown = e => { if (e.key === 'Enter') { e.preventDefault(); input.value.trim() && save(input.value.trim()); } };
      row.querySelector('[data-act=get]').onclick = () => call('open_external', { url: k.url }).catch(() => {});
      const rm = row.querySelector('[data-act=remove]');
      if (rm) rm.onclick = () => save('');
      return row;
    }));
  }

  function renderPerms() {
    $('perms').replaceChildren(...PERMS.map(([key, title, desc]) => {
      const l = document.createElement('label');
      l.className = 'toggle';
      l.innerHTML = `<input type="checkbox"><span class="toggle-ui" aria-hidden="true"></span><span class="toggle-text"><strong></strong><small></small></span>`;
      l.querySelector('strong').textContent = title;
      l.querySelector('small').textContent = desc;
      const cb = l.querySelector('input');
      cb.checked = !!S.settings.permissions[key];
      cb.onchange = () => saveSettings({ permissions: { [key]: cb.checked } });
      return l;
    }));
  }

  function renderFollow() {
    const v = S.settings.follow_up_seconds;
    $('s-follow').value = v;
    $('s-follow-out').textContent = v ? `${v} s` : 'désactivé';
  }

  function renderSettings() {
    $('s-openai-model').value = S.settings.openai_model;
    $('s-reasoning').value = S.settings.openai_reasoning;
    $('s-gemini-model').value = S.settings.gemini_model;
    $('s-local-wake').checked = S.settings.local_wake_word;
    $('s-autostart').checked = S.autostart;
    renderFollow(); renderVoices(); renderKeys(); renderPerms(); renderWake();
    $('version').textContent = `Synaptic ${S.version}`;
  }

  // ---------------------------------------------------------------- onglets
  function showTab(which) {
    const settings = which === 'settings';
    $('tab-journal').setAttribute('aria-selected', String(!settings));
    $('tab-settings').setAttribute('aria-selected', String(settings));
    $('view-journal').hidden = settings;
    $('view-settings').hidden = !settings;
  }
  function openSettings(focusKey) {
    showTab('settings');
    if (focusKey) {
      const el = $('key-' + focusKey);
      el?.scrollIntoView({ block: 'center' });
      el?.focus();
    }
  }

  // ---------------------------------------------------------------- événements de l'interface
  $('tab-journal').onclick = () => showTab('journal');
  $('tab-settings').onclick = () => showTab('settings');
  $('onboard-btn').onclick = () => openSettings(S.keys.GROQ_API_KEY?.set ? 'GEMINI_API_KEY' : 'GROQ_API_KEY');

  document.querySelectorAll('.segmented button').forEach(b => (b.onclick = () => saveSettings({ provider: b.dataset.provider }, true)));
  $('new-convo').onclick = async () => {
    await call('new_conversation');
    S.history = [];
    renderJournal();
    toast('Nouvelle conversation');
  };

  $('talk-btn').onclick = () => call('listen_now').catch(() => {});
  $('stop-btn').onclick = () => call('stop_speaking').catch(() => {});
  $('mute-btn').onclick = () => {
    const m = $('mute-btn').getAttribute('aria-pressed') !== 'true';
    setMuted(m);
    call('set_muted', { muted: m }).catch(() => {});
  };
  $('ask-form').onsubmit = async e => {
    e.preventDefault();
    const input = $('ask-input');
    const text = input.value.trim();
    if (!text) return;
    try { await invoke('submit_text', { text }); input.value = ''; }
    catch (err) { toast(String(err)); }
  };

  $('s-openai-model').onchange = e => saveSettings({ openai_model: e.target.value });
  $('s-reasoning').onchange = e => saveSettings({ openai_reasoning: e.target.value });
  $('s-gemini-model').onchange = e => saveSettings({ gemini_model: e.target.value });
  $('s-local-wake').onchange = e => saveSettings({ local_wake_word: e.target.checked });
  $('s-follow').oninput = e => { S.settings.follow_up_seconds = +e.target.value; renderFollow(); };
  $('s-follow').onchange = e => saveSettings({ follow_up_seconds: +e.target.value });
  $('s-autostart').onchange = async e => {
    try { S.autostart = await invoke('set_autostart', { enabled: e.target.checked }); toast(S.autostart ? 'Lancement au démarrage activé' : 'Lancement au démarrage désactivé'); }
    catch (err) { e.target.checked = !e.target.checked; toast(String(err)); }
  };
  $('copy-shortcut').onclick = async () => {
    try { await navigator.clipboard.writeText($('shortcut-cmd').textContent); toast('Commande copiée'); }
    catch { toast('Copie impossible : sélectionne la commande à la main'); }
  };
  document.querySelectorAll('[data-open]').forEach(b => (b.onclick = () => call('open_external', { url: b.dataset.open }).catch(() => {})));

  // Raccourcis clavier : Espace parler, Échap arrêter, M micro, / écrire, Ctrl+, réglages.
  document.addEventListener('keydown', e => {
    const typing = e.target.closest('input, select, textarea');
    if (e.key === 'Escape') { call('stop_speaking').catch(() => {}); if (typing) e.target.blur(); return; }
    if (e.ctrlKey && e.key === ',') { e.preventDefault(); showTab($('view-settings').hidden ? 'settings' : 'journal'); return; }
    if (typing || e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.code === 'Space') { e.preventDefault(); $('talk-btn').click(); }
    else if (e.key === 'm' || e.key === 'M') $('mute-btn').click();
    else if (e.key === '/') { e.preventDefault(); $('ask-input').focus(); }
  });

  // ---------------------------------------------------------------- événements du backend
  listen('status', e => setStatus(e.payload));
  listen('level', e => window.Neuron?.setLevel(e.payload));
  listen('entry', e => addEntry(e.payload));
  listen('usage', e => { S.usage = e.payload; renderCost(); });
  listen('wake_model', e => { S.wake_model = e.payload.state; renderWake(e.payload); });
  listen('muted', e => setMuted(e.payload));

  // ---------------------------------------------------------------- démarrage
  invoke('get_state').then(state => {
    S = state;
    setStatus(S.status.state ? S.status : { state: S.muted ? 'muted' : 'idle' });
    setMuted(S.muted);
    renderMode(); renderCost(); renderOnboarding(); renderJournal(); renderSettings();
  });
}
