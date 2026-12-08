// Pilotage de Firefox via WebDriver BiDi (le protocole des tests automatisés, intégré à Firefox).
//
// Firefox doit être lancé avec `--remote-debugging-port=9222` (le raccourci est modifié par
// `install_firefox_launcher`). Synaptic se connecte en local uniquement (127.0.0.1).
//
// Principe : `lire_page` numérote les éléments cliquables / champs de l'onglet actif et les
// garde dans `window.__synaptic`. L'IA clique ou remplit ensuite par numéro.
use serde_json::{json, Value};
use std::net::TcpStream;
use std::time::Duration;
use tungstenite::{stream::MaybeTlsStream, Message, WebSocket};

pub const PORT: u16 = 9222;

/// Dernier onglet utilisé par Synaptic : prioritaire tant qu'il est encore visible
/// (l'utilisateur n'a pas changé d'onglet entre-temps).
static LAST_TAB: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

struct Bidi {
    ws: WebSocket<MaybeTlsStream<TcpStream>>,
    next_id: u64,
}

impl Bidi {
    fn connect() -> Result<Self, String> {
        let not_ready = "Firefox n'est pas en mode pilotable. Ferme complètement Firefox puis relance-le \
                         (depuis le menu ou en me demandant de lancer Firefox).";
        // Test rapide du port avant la poignée de main WebSocket.
        TcpStream::connect_timeout(&([127, 0, 0, 1], PORT).into(), Duration::from_millis(500))
            .map_err(|_| not_ready.to_string())?;
        let (ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{PORT}/session"))
            .map_err(|e| format!("{not_ready} ({e})"))?;
        if let MaybeTlsStream::Plain(s) = ws.get_ref() {
            s.set_read_timeout(Some(Duration::from_secs(20))).ok();
        }
        let mut b = Bidi { ws, next_id: 1 };
        b.call("session.new", json!({ "capabilities": {} }))?;
        Ok(b)
    }

    /// Envoie une commande et attend SA réponse (les événements reçus entre-temps sont ignorés).
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({ "id": id, "method": method, "params": params }).to_string();
        self.ws.send(Message::text(msg)).map_err(|e| e.to_string())?;
        loop {
            let m = self.ws.read().map_err(|e| format!("Firefox ne répond pas: {e}"))?;
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
            if v["id"].as_u64() != Some(id) {
                continue;
            }
            if v["type"] == "error" {
                return Err(format!("{}: {}", v["error"].as_str().unwrap_or("erreur"), v["message"].as_str().unwrap_or("")));
            }
            return Ok(v["result"].clone());
        }
    }

    /// Évalue du JavaScript dans un onglet et renvoie le résultat sérialisé BiDi.
    fn eval(&mut self, context: &str, expr: &str) -> Result<Value, String> {
        let r = self.call("script.evaluate", json!({
            "expression": expr,
            "target": { "context": context },
            "awaitPromise": true,
            "resultOwnership": "none"
        }))?;
        if r["type"] == "exception" {
            return Err(format!("erreur JavaScript: {}", r["exceptionDetails"]["text"].as_str().unwrap_or("?")));
        }
        Ok(r["result"].clone())
    }

    fn eval_string(&mut self, context: &str, expr: &str) -> Result<String, String> {
        let v = self.eval(context, expr)?;
        Ok(v["value"].as_str().unwrap_or("").to_string())
    }

    /// L'onglet que l'utilisateur regarde : visible, et de préférence dans la fenêtre qui a le focus.
    fn active_tab(&mut self) -> Result<String, String> {
        let tree = self.call("browsingContext.getTree", json!({ "maxDepth": 0 }))?;
        let contexts: Vec<String> = tree["contexts"].as_array().into_iter().flatten()
            .filter_map(|c| c["context"].as_str().map(String::from))
            .collect();
        let last = LAST_TAB.lock().unwrap().clone();
        if let Some(last) = last.filter(|l| contexts.contains(l)) {
            if self.eval_string(&last, "document.visibilityState").unwrap_or_default() == "visible" {
                return Ok(last);
            }
        }
        let mut visible: Option<String> = None;
        for c in &contexts {
            let state = self.eval_string(c, "document.visibilityState + (document.hasFocus() ? '+focus' : '')")
                .unwrap_or_default();
            if state == "visible+focus" {
                return Ok(c.clone());
            }
            if state.starts_with("visible") && visible.is_none() {
                visible = Some(c.clone());
            }
        }
        visible.or_else(|| contexts.first().cloned()).ok_or_else(|| "aucun onglet ouvert".into())
    }

    fn end(mut self) {
        self.call("session.end", json!({})).ok();
        self.ws.close(None).ok();
    }
}

/// Ouvre une session, trouve l'onglet actif, exécute `f`, ferme la session.
fn with_tab<T>(f: impl FnOnce(&mut Bidi, &str) -> Result<T, String>) -> Result<T, String> {
    let mut b = Bidi::connect()?;
    let result = b.active_tab().and_then(|tab| {
        *LAST_TAB.lock().unwrap() = Some(tab.clone());
        f(&mut b, &tab)
    });
    b.end();
    result
}

/// Script injecté : numérote les éléments interactifs visibles et extrait le texte de la page.
const READ_PAGE_JS: &str = r#"(() => {
  const sel = 'a[href], button, input:not([type=hidden]), textarea, select, [role=button], [role=link], [role=tab], [role=menuitem], [role=checkbox], [role=option], [contenteditable=true], summary';
  const vh = window.innerHeight;
  const label = (el) => {
    const t = el.getAttribute('aria-label') || el.getAttribute('title') || el.innerText || el.getAttribute('placeholder')
      || el.getAttribute('alt') || el.value || el.getAttribute('name') || el.querySelector?.('img')?.getAttribute('alt') || '';
    return t.replace(/\s+/g, ' ').trim().slice(0, 90);
  };
  const kind = (el) => {
    const tag = el.tagName.toLowerCase();
    if (tag === 'a' || el.getAttribute('role') === 'link') return 'lien';
    if (tag === 'input') return (['submit','button','checkbox','radio'].includes(el.type) ? el.type : 'champ');
    if (tag === 'textarea' || el.isContentEditable) return 'champ';
    if (tag === 'select') return 'liste';
    return 'bouton';
  };
  const items = [];
  for (const el of document.querySelectorAll(sel)) {
    const r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    const st = getComputedStyle(el);
    if (st.visibility === 'hidden' || st.display === 'none') continue;
    const l = label(el);
    if (!l && kind(el) !== 'champ') continue;
    const inView = r.bottom > 0 && r.top < vh;
    items.push({ el, l, k: kind(el), inView, top: r.top });
  }
  // D'abord ce qui est à l'écran, puis le reste de la page.
  items.sort((a, b) => (b.inView - a.inView) || (a.top - b.top));
  const kept = items.slice(0, 80);
  window.__synaptic = kept.map(i => i.el);
  const lines = kept.map((i, n) => `[${n + 1}] ${i.k}${i.inView ? '' : ' (plus bas)'}: ${i.l || '(sans nom)'}`);
  const text = (document.body?.innerText || '').replace(/\n{3,}/g, '\n\n').slice(0, 3500);
  return `Titre: ${document.title}\nAdresse: ${location.href}\n\nÉléments (numéro, type, texte):\n${lines.join('\n')}\n\nTexte de la page (début):\n${text}`;
})()"#;

pub fn read_page() -> Result<String, String> {
    let page = with_tab(|b, tab| b.eval_string(tab, READ_PAGE_JS))?;
    if is_bot_check(&page) {
        return Ok(format!(
            "STOP : la page affiche une vérification anti-robot (Cloudflare, captcha). \
             Tu ne dois pas essayer de la passer. Arrête-toi et dis à l'utilisateur de cocher \
             lui-même la case dans Firefox, puis de te redemander.\n\n{page}"
        ));
    }
    Ok(page)
}

/// Page de vérification « êtes-vous humain ? » (Cloudflare, captcha…).
fn is_bot_check(page: &str) -> bool {
    // On ne regarde que le début (titre + premiers éléments) : un article qui parle de captcha n'est pas un captcha.
    let p: String = page.chars().take(800).collect::<String>().to_lowercase();
    ["vérifiez que vous êtes humain", "verify you are human", "vérification de sécurité en cours",
     "checking your browser", "titre: just a moment", "titre: un instant…"]
        .iter()
        .any(|m| p.contains(m))
}

/// Récupère l'élément n°`n` (numéroté par read_page) et le fait défiler à l'écran.
fn element(b: &mut Bidi, tab: &str, n: u64) -> Result<Value, String> {
    let v = b.eval(tab, &format!(
        "(() => {{ const el = (window.__synaptic || [])[{}]; if (el) el.scrollIntoView({{block: 'center'}}); return el || null; }})()",
        n.saturating_sub(1)
    ))?;
    if v["type"] != "node" {
        return Err("élément introuvable : relis la page avec page_lire (la page a peut-être changé)".into());
    }
    Ok(v)
}

/// Vrai clic souris (événements « de confiance ») au centre de l'élément.
fn real_click(b: &mut Bidi, tab: &str, node: &Value) -> Result<(), String> {
    let shared_id = node["sharedId"].as_str().ok_or("élément sans identifiant")?;
    b.call("input.performActions", json!({
        "context": tab,
        "actions": [{
            "type": "pointer", "id": "souris", "parameters": { "pointerType": "mouse" },
            "actions": [
                { "type": "pointerMove", "x": 0, "y": 0, "origin": { "type": "element", "element": { "sharedId": shared_id } } },
                { "type": "pointerDown", "button": 0 },
                { "type": "pointerUp", "button": 0 }
            ]
        }]
    }))?;
    b.call("input.releaseActions", json!({ "context": tab })).ok();
    Ok(())
}

const LABEL_JS: &str = "(() => { const el = (window.__synaptic || [])[N]; if (!el) return ''; \
    return (el.getAttribute('aria-label') || el.innerText || el.value || el.getAttribute('title') || '') \
    .replace(/\\s+/g, ' ').trim().slice(0, 90); })()";

fn label_of(b: &mut Bidi, tab: &str, n: u64) -> String {
    b.eval_string(tab, &LABEL_JS.replace('N', &n.saturating_sub(1).to_string())).unwrap_or_default()
}

/// Mode visible : clic avec la vraie souris, qui glisse jusqu'à l'élément.
fn screen_click(b: &mut Bidi, tab: &str, n: u64) -> Result<(), String> {
    let geo = b.eval_string(tab, &format!(
        "(() => {{ const el = window.__synaptic[{}]; const r = el.getBoundingClientRect(); \
           if (!window.__synMouseOn) {{ window.__synMouseOn = 1; addEventListener('mousemove', e => window.__synMouse = e.clientX + ',' + e.clientY, true); }} \
           return [r.left + Math.min(r.width / 2, 40), r.top + r.height / 2, innerWidth, innerHeight, outerWidth, outerHeight].join(','); }})()",
        n - 1
    ))?;
    let v: Vec<f64> = geo.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() != 6 {
        return Err("position de l'élément inconnue".into());
    }
    let mut read_mouse = || -> Option<(f64, f64)> {
        let s = b.eval_string(tab, "window.__synMouse || ''").ok()?;
        let (x, y) = s.split_once(',')?;
        Some((x.parse().ok()?, y.parse().ok()?))
    };
    crate::visible::click_in_page((v[0], v[1]), (v[2], v[3]), (v[4], v[5]), &mut read_mouse)
}

pub fn click(n: u64) -> Result<String, String> {
    with_tab(|b, tab| {
        crate::guard::check(&label_of(b, tab, n))?;
        let node = element(b, tab, n)?;
        std::thread::sleep(Duration::from_millis(250));
        if crate::visible::enabled() && crate::visible::ok("clic souris", screen_click(b, tab, n)) {
            std::thread::sleep(Duration::from_millis(900));
            let after = b.eval_string(tab, "document.title + ' — ' + location.href").unwrap_or_default();
            return Ok(format!("cliqué (souris) sur l'élément {n}. Page maintenant : {after}"));
        }
        if real_click(b, tab, &node).is_err() {
            // Repli : clic JavaScript.
            b.eval(tab, &format!("window.__synaptic[{}].click()", n - 1))?;
        }
        std::thread::sleep(Duration::from_millis(800));
        let after = b.eval_string(tab, "document.title + ' — ' + location.href").unwrap_or_default();
        Ok(format!("cliqué sur l'élément {n}. Page maintenant : {after}"))
    })
}

pub fn fill(n: u64, text: &str, submit: bool) -> Result<String, String> {
    with_tab(|b, tab| {
        // Valider un champ de message / commentaire = envoyer : confirmation obligatoire.
        if submit {
            let field = label_of(b, tab, n).to_lowercase();
            if ["message", "comment", "répon", "repon", "reply", "tweet", "post", "chat", "écri", "ecri", "mail"]
                .iter().any(|w| field.contains(w))
            {
                crate::guard::check(&format!("Envoyer « {text} » ({field})"))?;
            }
        }
        let node = element(b, tab, n)?;
        std::thread::sleep(Duration::from_millis(200));
        if crate::visible::enabled() && crate::visible::ok("clic souris", screen_click(b, tab, n)) {
            std::thread::sleep(Duration::from_millis(250));
            if crate::visible::ok("frappe clavier", crate::visible::type_in_firefox(text, submit)) {
                std::thread::sleep(Duration::from_millis(if submit { 1200 } else { 200 }));
                let after = b.eval_string(tab, "document.title + ' — ' + location.href").unwrap_or_default();
                return Ok(format!("champ {n} rempli au clavier{}. Page : {after}", if submit { " et validé" } else { "" }));
            }
        }
        real_click(b, tab, &node).ok();
        // Vide le champ (Ctrl+A puis Suppr), puis tape le texte caractère par caractère.
        let mut keys = vec![
            json!({ "type": "keyDown", "value": "\u{E009}" }), json!({ "type": "keyDown", "value": "a" }),
            json!({ "type": "keyUp", "value": "a" }), json!({ "type": "keyUp", "value": "\u{E009}" }),
            json!({ "type": "keyDown", "value": "\u{E017}" }), json!({ "type": "keyUp", "value": "\u{E017}" }),
        ];
        for c in text.chars() {
            keys.push(json!({ "type": "keyDown", "value": c.to_string() }));
            keys.push(json!({ "type": "keyUp", "value": c.to_string() }));
        }
        if submit {
            keys.push(json!({ "type": "keyDown", "value": "\u{E007}" }));
            keys.push(json!({ "type": "keyUp", "value": "\u{E007}" }));
        }
        b.call("input.performActions", json!({
            "context": tab,
            "actions": [{ "type": "key", "id": "clavier", "actions": keys }]
        }))?;
        b.call("input.releaseActions", json!({ "context": tab })).ok();
        std::thread::sleep(Duration::from_millis(if submit { 1200 } else { 200 }));
        let after = b.eval_string(tab, "document.title + ' — ' + location.href").unwrap_or_default();
        Ok(format!("champ {n} rempli{}. Page : {after}", if submit { " et validé" } else { "" }))
    })
}

pub fn navigate(url: &str) -> Result<String, String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("seules les adresses http(s) sont autorisées".into());
    }
    with_tab(|b, tab| {
        b.call("browsingContext.navigate", json!({ "context": tab, "url": url, "wait": "interactive" }))?;
        let title = b.eval_string(tab, "document.title").unwrap_or_default();
        Ok(format!("page ouverte : {title}"))
    })
}

/// action : bas, haut, retour (page précédente), suivant, recharger.
pub fn page_action(action: &str) -> Result<String, String> {
    let js = match action {
        "bas" => "window.scrollBy(0, innerHeight * 0.8)",
        "haut" => "window.scrollBy(0, -innerHeight * 0.8)",
        "retour" => "history.back()",
        "suivant" => "history.forward()",
        "recharger" => "location.reload()",
        other => return Err(format!("action inconnue: {other}")),
    };
    with_tab(|b, tab| {
        b.eval(tab, js)?;
        std::thread::sleep(Duration::from_millis(700));
        Ok(format!("{action} : fait"))
    })
}

/// Crée ~/.local/share/applications/org.mozilla.firefox.desktop (prioritaire sur celui du système)
/// avec `--remote-debugging-port`, pour que Firefox soit toujours pilotable.
pub fn install_firefox_launcher() -> Result<bool, String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let dest = std::path::PathBuf::from(&home).join(".local/share/applications/org.mozilla.firefox.desktop");
    if dest.exists() {
        return Ok(false);
    }
    let src = std::fs::read_to_string("/usr/share/applications/org.mozilla.firefox.desktop")
        .map_err(|e| format!("raccourci Firefox introuvable: {e}"))?;
    let flag = format!("--remote-debugging-port={PORT}");
    let patched: String = src
        .lines()
        .map(|l| match l.strip_prefix("Exec=firefox") {
            Some(rest) if !l.contains("--ProfileManager") => format!("Exec=firefox {flag}{rest}"),
            _ => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&dest, patched + "\n").map_err(|e| e.to_string())?;
    Ok(true)
}

/// Ouvre une adresse dans un NOUVEL onglet (mis au premier plan) et le mémorise comme onglet courant.
/// Renvoie Err si Firefox n'est pas pilotable (l'appelant se rabat alors sur xdg-open).
pub fn open_in_new_tab(url: &str) -> Result<String, String> {
    let mut b = Bidi::connect()?;
    let result = (|| {
        let created = b.call("browsingContext.create", json!({ "type": "tab" }))?;
        let tab = created["context"].as_str().ok_or("onglet non créé")?.to_string();
        *LAST_TAB.lock().unwrap() = Some(tab.clone());
        b.call("browsingContext.activate", json!({ "context": tab })).ok();
        b.call("browsingContext.navigate", json!({ "context": tab, "url": url, "wait": "interactive" }))?;
        let title = b.eval_string(&tab, "document.title").unwrap_or_default();
        Ok(format!("ouvert dans un nouvel onglet : {title}"))
    })();
    b.end();
    result
}

/// Retire le raccourci Firefox « pilotable » (si c'est bien celui de Synaptic).
pub fn remove_firefox_launcher() -> Result<(), String> {
    let home = std::env::var("HOME").map_err(|e| e.to_string())?;
    let dest = std::path::PathBuf::from(&home).join(".local/share/applications/org.mozilla.firefox.desktop");
    if let Ok(content) = std::fs::read_to_string(&dest) {
        if content.contains(&format!("--remote-debugging-port={PORT}")) {
            std::fs::remove_file(&dest).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
