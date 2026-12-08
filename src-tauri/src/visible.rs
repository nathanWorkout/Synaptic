// « Mode visible » : Synaptic agit comme un humain, à l'écran.
// - Applis : ouvertes via KRunner (le lanceur KDE), en tapant leur nom.
// - Web : nouvel onglet Firefox, adresse ou recherche tapée dans la barre, vraie souris sur les liens.
// - Dossiers : Dolphin, chemin tapé dans la barre d'adresse.
// - Terminal : Konsole, commandes tapées dedans.
// La souris glisse en douceur jusqu'à sa cible et le texte s'écrit lettre par lettre.
//
// Sécurité : avant chaque frappe, on vérifie que la bonne fenêtre est au premier plan.
// Si ce n'est pas le cas, on s'arrête (et l'appelant repasse en mode rapide) : on ne tape
// jamais dans une autre fenêtre que celle prévue.
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Journalise le résultat d'une action visible ; vrai si elle a réussi (sinon l'appelant passe en mode rapide).
pub fn ok(what: &str, r: Result<(), String>) -> bool {
    match r {
        Ok(()) => { println!("[Visible] {what}"); true }
        Err(e) => { println!("[Visible] {what} impossible : {e} -> mode rapide"); false }
    }
}

pub fn enabled() -> bool {
    crate::settings::get().visible_mode
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

fn kdotool(args: &[&str]) -> Option<String> {
    let out = Command::new("kdotool").args(args).stdin(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

// ---------------------------------------------------------------- fenêtres

fn active_class() -> String {
    kdotool(&["getactivewindow", "getwindowclassname"]).unwrap_or_default().to_lowercase()
}

fn active_pid() -> Option<u32> {
    kdotool(&["getactivewindow", "getwindowpid"])?.parse().ok()
}

/// Attend que la fenêtre active vérifie `ok` (au plus `ms` millisecondes).
fn wait_active(ms: u64, ok: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        if ok() {
            return true;
        }
        sleep(100);
    }
    ok()
}

fn class_is(part: &'static str) -> impl Fn() -> bool {
    move || active_class().contains(part)
}

/// Met au premier plan une fenêtre de cette classe (la plus récente). Faux s'il n'y en a pas.
fn activate_class(class: &str) -> bool {
    let Some(ids) = kdotool(&["search", "--class", class]) else { return false };
    let Some(id) = ids.lines().last().filter(|l| !l.is_empty()) else { return false };
    kdotool(&["windowactivate", id]);
    true
}

// ---------------------------------------------------------------- clavier

fn key(combo: &str) -> Result<(), String> {
    crate::input::press_combo(combo).map(|_| ())
}

/// Dictée : tape le texte lettre par lettre dans la fenêtre active (vraies frappes /dev/uinput).
/// S'arrête si l'utilisateur change de fenêtre pendant la frappe.
/// Les retours à la ligne sont collés (une vraie touche Entrée enverrait le message dans un chat).
pub fn type_here(text: &str, terminal: bool) -> Result<(), String> {
    let id = kdotool(&["getactivewindow"]).ok_or("fenêtre active inconnue")?;
    let same = move || kdotool(&["getactivewindow"]).as_deref() == Some(id.as_str());
    type_slowly(text, terminal, &same)
}

/// Écrit le texte lettre par lettre, avec de vraies frappes clavier (ydotool -> /dev/uinput).
/// La disposition Linux est en QWERTY (US) : les lettres sans accent sont tapées directement ;
/// les caractères absents de cette disposition (é, à, ç…) sont collés un par un.
/// `still_ok` est vérifié entre chaque morceau : si la fenêtre a changé, on arrête de taper.
fn type_slowly(text: &str, terminal: bool, still_ok: &dyn Fn() -> bool) -> Result<(), String> {
    let mut previous: Option<Option<Vec<u8>>> = None; // presse-papiers sauvegardé si on a dû coller
    let paste = if terminal { "ctrl+shift+v" } else { "ctrl+v" };
    let delay = if text.chars().count() > 60 { "12" } else { "35" };
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    let mut result = Ok(());
    while i < chars.len() {
        if !still_ok() {
            result = Err("la fenêtre a changé pendant que je tapais : je m'arrête".to_string());
            break;
        }
        let ascii = |c: char| (' '..='~').contains(&c);
        if ascii(chars[i]) {
            // Un petit morceau de texte simple, tapé touche par touche.
            let mut j = i;
            while j < chars.len() && ascii(chars[j]) && j - i < 8 {
                j += 1;
            }
            let part: String = chars[i..j].iter().collect();
            type_keys(&part, delay)?;
            i = j;
        } else {
            if previous.is_none() {
                previous = Some(Command::new("wl-paste").arg("--no-newline").output().ok()
                    .filter(|o| o.status.success())
                    .map(|o| o.stdout));
            }
            set_clipboard(chars[i].to_string().as_bytes());
            sleep(12);
            key(paste)?;
            sleep(30);
            i += 1;
        }
    }
    if let Some(Some(prev)) = previous {
        sleep(150);
        set_clipboard(&prev);
    }
    result
}

/// Frappes réelles via ydotool (texte lu sur l'entrée standard : aucun caractère n'est interprété).
fn type_keys(text: &str, delay_ms: &str) -> Result<(), String> {
    use std::io::Write;
    crate::input::ensure_daemon()?;
    let mut child = Command::new("ydotool")
        .args(["type", "--key-delay", delay_ms, "--key-hold", "8", "--file", "-"])
        .env("YDOTOOL_SOCKET", crate::input::socket_path())
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("ydotool : {e}"))?;
    child.stdin.take().ok_or("ydotool : entrée indisponible")?.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    child.wait().map_err(|e| e.to_string())?;
    Ok(())
}

fn set_clipboard(bytes: &[u8]) {
    use std::io::Write;
    if let Ok(mut c) = Command::new("wl-copy")
        .stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = c.stdin.take() {
            stdin.write_all(bytes).ok();
        }
        c.wait().ok();
    }
}

// ---------------------------------------------------------------- souris

pub fn mouse() -> Option<(i64, i64)> {
    let t = kdotool(&["getmouselocation"])?;
    let get = |k: &str| t.split_whitespace().find_map(|w| w.strip_prefix(k)?.parse::<f64>().ok().map(|f| f.round() as i64));
    Some((get("x:")?, get("y:")?))
}

/// Glisse la souris jusqu'à (x, y) : mouvement fluide (accélère puis ralentit), puis ajustement fin
/// (l'accélération du pointeur fausse les déplacements, on vérifie et on corrige).
pub fn glide_to(x: i64, y: i64) -> Result<(), String> {
    let (sx, sy) = mouse().ok_or("position de la souris inconnue")?;
    let steps = 26;
    let (mut px, mut py) = (sx as f64, sy as f64);
    for i in 1..=steps {
        let t = i as f64 / steps as f64;
        let e = if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powi(3) / 2.0 };
        // Petite courbe : la main ne va jamais parfaitement droit.
        let bend = (std::f64::consts::PI * t).sin() * ((y - sy) as f64 * 0.08);
        let (nx, ny) = (sx as f64 + (x - sx) as f64 * e + bend, sy as f64 + (y - sy) as f64 * e);
        let (dx, dy) = ((nx - px).round() as i64, (ny - py).round() as i64);
        if dx != 0 || dy != 0 {
            crate::input::ydotool(&["mousemove", "-x", &dx.to_string(), "-y", &dy.to_string()])?;
            px += dx as f64;
            py += dy as f64;
        }
        sleep(16);
    }
    for _ in 0..10 {
        sleep(40);
        let Some((cx, cy)) = mouse() else { break };
        let (dx, dy) = (x - cx, y - cy);
        if dx.abs() <= 2 && dy.abs() <= 2 {
            return Ok(());
        }
        let step = |d: i64| if d.abs() > 30 { d / 2 } else { d };
        crate::input::ydotool(&["mousemove", "-x", &step(dx).to_string(), "-y", &step(dy).to_string()])?;
    }
    Ok(())
}

pub fn glide_and_click(x: i64, y: i64) -> Result<(), String> {
    glide_to(x, y)?;
    sleep(120);
    crate::input::click("gauche", false).map(|_| ())
}

// ---------------------------------------------------------------- applis (KRunner)

pub fn launch_app(name: &str) -> Result<(), String> {
    Command::new("dbus-send")
        .args(["--session", "--type=method_call", "--dest=org.kde.krunner", "/App", "org.kde.krunner.App.display"])
        .status()
        .map_err(|e| format!("KRunner : {e}"))?;
    if !wait_active(2500, class_is("krunner")) {
        return Err("KRunner ne s'est pas ouvert".into());
    }
    sleep(250);
    type_slowly(name, false, &class_is("krunner"))?;
    sleep(900); // le temps que KRunner trouve l'appli
    if !class_is("krunner")() {
        return Err("KRunner s'est fermé".into());
    }
    key("enter")
}

// ---------------------------------------------------------------- web (Firefox)

/// Firefox au premier plan (lancé s'il le faut).
fn firefox_front() -> Result<(), String> {
    if !activate_class("firefox") {
        // Lancé en mode pilotable, comme d'habitude, pour pouvoir lire la page ensuite.
        Command::new("firefox").arg(format!("--remote-debugging-port={}", crate::browser::PORT)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().map_err(|e| format!("Firefox : {e}"))?;
        if !wait_active(15000, class_is("firefox")) {
            return Err("Firefox ne s'est pas ouvert".into());
        }
        sleep(1500);
    }
    if !wait_active(2000, class_is("firefox")) {
        return Err("Firefox n'est pas au premier plan".into());
    }
    Ok(())
}

/// Nouvel onglet, puis l'adresse (ou la recherche) tapée dans la barre, puis Entrée.
pub fn open_in_firefox(text: &str) -> Result<(), String> {
    firefox_front()?;
    sleep(200);
    key("ctrl+t")?;
    sleep(450);
    type_slowly(text, false, &class_is("firefox"))?;
    sleep(250);
    if !class_is("firefox")() {
        return Err("Firefox n'est plus au premier plan".into());
    }
    key("enter")
}

/// Adresse de recherche (Google, DuckDuckGo, Bing, Qwant…) -> les mots cherchés, pour les taper.
pub fn search_words(url: &str) -> Option<String> {
    let engines = ["google.", "duckduckgo.", "bing.", "qwant.", "ecosia.", "startpage.", "search.brave."];
    if !engines.iter().any(|e| url.contains(e)) {
        return None;
    }
    let query = url.split_once('?')?.1;
    let q = query.split('&').find_map(|kv| kv.strip_prefix("q="))?;
    let mut out = Vec::new();
    let bytes = q.replace('+', " ").into_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(b) = u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).ok().filter(|s| !s.trim().is_empty())
}

/// Clic avec la vraie souris sur un point de la page (coordonnées dans la page).
/// La position exacte du contenu de Firefox à l'écran n'est pas connue sous Wayland : on vise,
/// puis on lit où la page voit la souris, et on corrige l'écart avant de cliquer.
pub fn click_in_page(client: (f64, f64), inner: (f64, f64), outer: (f64, f64),
                     read_mouse: &mut dyn FnMut() -> Option<(f64, f64)>) -> Result<(), String> {
    firefox_front()?;
    let id = kdotool(&["getactivewindow"]).ok_or("fenêtre Firefox inconnue")?;
    let geo = kdotool(&["getwindowgeometry", &id]).unwrap_or_default();
    let pair = |label: &str, sep: char| -> Option<(f64, f64)> {
        let line = geo.lines().find(|l| l.trim_start().starts_with(label))?;
        let (a, b) = line.split_once(':')?.1.trim().split_once(sep)?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    };
    let (wx, wy) = pair("Position", ',').ok_or("position de Firefox inconnue")?;
    // Contenu de la page = fenêtre moins les barres du haut (onglets, adresse) et les bords.
    let border = ((outer.0 - inner.0) / 2.0).max(0.0);
    let top = (outer.1 - inner.1 - border).max(0.0);
    let (tx, ty) = ((wx + border + client.0).round() as i64, (wy + top + client.1).round() as i64);
    glide_to(tx, ty)?;
    sleep(80);
    // Ajustement : où la page voit-elle la souris ?
    for _ in 0..3 {
        let Some((mx, my)) = read_mouse() else { break };
        let (dx, dy) = ((client.0 - mx).round() as i64, (client.1 - my).round() as i64);
        if dx.abs() <= 2 && dy.abs() <= 2 {
            break;
        }
        let (cx, cy) = mouse().unwrap_or((tx, ty));
        glide_to(cx + dx, cy + dy)?;
        sleep(80);
    }
    if !class_is("firefox")() {
        return Err("Firefox n'est plus au premier plan".into());
    }
    crate::input::click("gauche", false).map(|_| ())
}

/// Tape du texte dans le champ qui a le focus dans Firefox (après un clic dessus).
pub fn type_in_firefox(text: &str, submit: bool) -> Result<(), String> {
    if !class_is("firefox")() {
        return Err("Firefox n'est pas au premier plan".into());
    }
    key("ctrl+a")?;
    sleep(80);
    type_slowly(text, false, &class_is("firefox"))?;
    if submit {
        sleep(200);
        key("enter")?;
    }
    Ok(())
}

// ---------------------------------------------------------------- dossiers (Dolphin)

pub fn open_folder(path: &std::path::Path) -> Result<(), String> {
    if !activate_class("dolphin") {
        Command::new("dolphin").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().map_err(|e| format!("Dolphin : {e}"))?;
    }
    if !wait_active(8000, class_is("dolphin")) {
        return Err("Dolphin ne s'est pas ouvert".into());
    }
    sleep(600);
    key("ctrl+l")?;
    sleep(250);
    key("ctrl+a")?;
    sleep(80);
    let text = path.display().to_string();
    let text = text.replacen(&crate::tools::home().display().to_string(), "~", 1);
    type_slowly(&text, false, &class_is("dolphin"))?;
    sleep(200);
    if !class_is("dolphin")() {
        return Err("Dolphin n'est plus au premier plan".into());
    }
    key("enter")
}

// ---------------------------------------------------------------- terminal (Konsole)

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Ouvre une NOUVELLE Konsole et y tape les commandes (jamais dans une Konsole déjà ouverte).
pub fn terminal(dir: &std::path::Path, then: Option<&str>) -> Result<(), String> {
    let child = Command::new("konsole")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map_err(|e| format!("Konsole : {e}"))?;
    let pid = child.id();
    let ours = move || active_pid() == Some(pid);
    if !wait_active(8000, ours) {
        return Err("la nouvelle Konsole n'est pas au premier plan".into());
    }
    sleep(700); // le temps que le shell soit prêt
    let home = crate::tools::home();
    let cd = if dir == home { "cd ~".to_string() } else { format!("cd {}", shell_quote(&dir.display().to_string())) };
    type_slowly(&cd, true, &ours)?;
    if !ours() {
        return Err("la Konsole a changé".into());
    }
    key("enter")?;
    if let Some(cmd) = then {
        sleep(300);
        type_slowly(cmd, true, &ours)?;
        if !ours() {
            return Err("la Konsole a changé".into());
        }
        key("enter")?;
    }
    Ok(())
}

pub fn nvim_command(file: Option<&std::path::Path>) -> String {
    match file {
        Some(f) => format!("nvim {}", shell_quote(&f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default())),
        None => "nvim .".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn mots_de_recherche() {
        assert_eq!(super::search_words("https://www.google.com/search?q=os+dev+wiki+pci").as_deref(), Some("os dev wiki pci"));
        assert_eq!(super::search_words("https://duckduckgo.com/?q=caf%C3%A9&ia=web").as_deref(), Some("café"));
        assert_eq!(super::search_words("https://wiki.osdev.org/PCI"), None);
    }
}
