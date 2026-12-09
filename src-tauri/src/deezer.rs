// Ouvre une playlist / un album Deezer dans l'appli Deezer, et peut la lancer.
// L'appli ignore « autoplay » : on clique donc sur son gros bouton violet ▶ (repéré sur une capture),
// puis on vérifie par MPRIS que la musique joue vraiment.
use std::process::{Command, Stdio};
use std::time::Duration;

const MPRIS: &str = "org.mpris.MediaPlayer2.deezer";

/// https://www.deezer.com/fr/playlist/123?x=y, deezer.com/album/45, deezer://…, lien court link.deezer.com
fn to_app_link(lien: &str) -> Result<String, String> {
    let mut url = lien.trim().to_string();
    if url.contains("link.deezer.com") || url.contains("deezer.page.link") {
        // Lien de partage court : on suit la redirection pour trouver la vraie adresse.
        let client = reqwest::blocking::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(5))
            .timeout(Duration::from_secs(8))
            .build()
            .map_err(|e| e.to_string())?;
        url = client.get(&url).send().map_err(|e| format!("lien Deezer illisible : {e}"))?.url().to_string();
    }
    let path = url
        .split("deezer.com/")
        .nth(1)
        .ok_or("ce n'est pas un lien Deezer (deezer.com/…)")?;
    let path = path.split(['?', '#']).next().unwrap_or("");
    // On saute la langue éventuelle (« fr/ ») et on garde type/id.
    let parts: Vec<&str> = path.split('/').filter(|p| !p.is_empty()).collect();
    let i = parts
        .iter()
        .position(|p| matches!(*p, "playlist" | "album" | "artist" | "track" | "show" | "episode"))
        .ok_or("lien Deezer sans playlist, album, artiste ou titre")?;
    let (kind, id) = (parts[i], parts.get(i + 1).ok_or("identifiant manquant dans le lien Deezer")?);
    if !id.chars().all(|c| c.is_ascii_digit()) {
        return Err("identifiant Deezer invalide".into());
    }
    Ok(format!("deezer://www.deezer.com/{kind}/{id}"))
}

fn mpris(prop: &str) -> String {
    Command::new("gdbus")
        .args(["call", "--session", "--dest", MPRIS, "--object-path", "/org/mpris/MediaPlayer2", "--method",
               "org.freedesktop.DBus.Properties.Get", "org.mpris.MediaPlayer2.Player", prop])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default()
}

/// Mode aléatoire de Deezer (MPRIS « Shuffle »).
fn set_shuffle(on: bool) {
    Command::new("gdbus")
        .args(["call", "--session", "--dest", MPRIS, "--object-path", "/org/mpris/MediaPlayer2", "--method",
               "org.freedesktop.DBus.Properties.Set", "org.mpris.MediaPlayer2.Player", "Shuffle",
               if on { "<true>" } else { "<false>" }])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().ok();
}

fn next() {
    Command::new("gdbus")
        .args(["call", "--session", "--dest", MPRIS, "--object-path", "/org/mpris/MediaPlayer2", "--method",
               "org.mpris.MediaPlayer2.Player.Next"])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().ok();
}

fn playing() -> bool {
    mpris("PlaybackStatus").contains("Playing")
}

fn title() -> String {
    let m = mpris("Metadata");
    m.split("'xesam:title': <'").nth(1).and_then(|r| r.split("'>").next()).unwrap_or("").to_string()
}

const FIND_PLAY_PY: &str = r#"
import sys
from PIL import Image
src, x, y, w, h = sys.argv[1], *map(int, sys.argv[2:6])
im = Image.open(src).convert("RGB").crop((x, y, x + w, y + h))
im = im.resize((w // 2, h // 2))
W, H = im.size
px = im.load()
def purple(p):
    r, g, b = p
    return b > 200 and 120 < r < 200 and g < 110
seen = [[False] * W for _ in range(H)]
best = None
for j in range(H):
    for i in range(W):
        if seen[j][i] or not purple(px[i, j]):
            continue
        stack, pts = [(i, j)], []
        seen[j][i] = True
        while stack:
            a, b2 = stack.pop()
            pts.append((a, b2))
            for da, db in ((1, 0), (-1, 0), (0, 1), (0, -1)):
                c, d = a + da, b2 + db
                if 0 <= c < W and 0 <= d < H and not seen[d][c] and purple(px[c, d]):
                    seen[d][c] = True
                    stack.append((c, d))
        xs = [p[0] for p in pts]; ys = [p[1] for p in pts]
        bw, bh = max(xs) - min(xs) + 1, max(ys) - min(ys) + 1
        cy = (min(ys) + max(ys)) / 2
        # Le gros bouton ▶ de la page : rond, assez grand, pas dans la barre de lecture du bas.
        # Taille d'un bouton (≈ 48 px) : pas une pochette violette (« Coups de cœur »).
        if len(pts) >= 120 and 14 <= bw <= 45 and 0.7 < bw / bh < 1.4 and cy < H * 0.8:
            if best is None or len(pts) > best[0]:
                best = (len(pts), (min(xs) + max(xs)) / 2, cy)
if best:
    print(int(x + best[1] * 2), int(y + best[2] * 2))
"#;

fn mouse() -> Option<(i64, i64)> {
    let out = Command::new("kdotool").arg("getmouselocation").output().ok()?;
    let t = String::from_utf8_lossy(&out.stdout).to_string();
    let get = |k: &str| t.split_whitespace().find_map(|w| w.strip_prefix(k)?.parse::<i64>().ok());
    Some((get("x:")?, get("y:")?))
}

/// Déplace la souris exactement sur (x, y) (l'accélération fausse les grands déplacements) puis clique.
fn click_at(x: i64, y: i64) -> Result<(), String> {
    crate::input::ydotool(&["mousemove", "--absolute", "-x", &x.to_string(), "-y", &y.to_string()])?;
    for _ in 0..8 {
        std::thread::sleep(Duration::from_millis(60));
        let Some((cx, cy)) = mouse() else { break };
        let (dx, dy) = (x - cx, y - cy);
        if dx.abs() <= 3 && dy.abs() <= 3 {
            break;
        }
        let step = |d: i64| if d.abs() > 40 { d / 2 } else { d };
        crate::input::ydotool(&["mousemove", "-x", &step(dx).to_string(), "-y", &step(dy).to_string()])?;
    }
    crate::input::click("gauche", false).map(|_| ())
}

fn window_id() -> Option<String> {
    Command::new("kdotool").args(["search", "--class", "deezer"]).output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).lines().last().map(String::from))
        .filter(|s| !s.is_empty())
}

fn press_play() -> Result<(), String> {
    let id = window_id().ok_or("fenêtre Deezer introuvable")?;
    crate::windows::activate_id(&id)?;
    std::thread::sleep(Duration::from_millis(700));
    let geo = String::from_utf8_lossy(&Command::new("kdotool").args(["getwindowgeometry", &id]).output()
        .map_err(|e| e.to_string())?.stdout).to_string();
    let pair = |label: &str, sep: char| -> Option<(i64, i64)> {
        let line = geo.lines().find(|l| l.trim_start().starts_with(label))?;
        let (a, b) = line.split_once(':')?.1.trim().split_once(sep)?;
        // KWin donne parfois des positions à virgule (612.93,144.06).
        let num = |v: &str| v.trim().parse::<f64>().ok().map(|f| f.round() as i64);
        Some((num(a)?, num(b)?))
    };
    let (wx, wy) = pair("Position", ',').ok_or("position de Deezer inconnue")?;
    let (ww, wh) = pair("Geometry", 'x').ok_or("taille de Deezer inconnue")?;
    let shot = std::env::temp_dir().join(format!("synaptic_deezer_{}.png", std::process::id()));
    Command::new("spectacle").args(["-f", "-b", "-n", "-o"]).arg(&shot)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .status().map_err(|e| format!("capture impossible : {e}"))?;
    let out = Command::new("python3").arg("-I").arg("-c").arg(FIND_PLAY_PY).arg(&shot)
        .args([wx, wy, ww, wh].iter().map(|v| v.to_string()))
        .output();
    std::fs::remove_file(&shot).ok();
    let text = String::from_utf8_lossy(&out.map_err(|e| e.to_string())?.stdout).to_string();
    let mut it = text.split_whitespace().filter_map(|v| v.parse::<i64>().ok());
    let (x, y) = (it.next().ok_or("bouton ▶ introuvable")?, it.next().ok_or("bouton ▶ introuvable")?);
    click_at(x, y)
}

pub fn open(lien: &str, jouer: bool, aleatoire: bool) -> Result<String, String> {
    let link = to_app_link(lien)?;
    let before = title();
    let was_running = !mpris("PlaybackStatus").is_empty();
    let send = || Command::new("xdg-open").arg(&link)
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn().map(|_| ()).map_err(|e| format!("Deezer : {e}"));
    send()?;
    if !was_running {
        // Appli fermée : elle démarre (jusqu'à ~20 s) mais ignore le lien au démarrage
        // (elle s'ouvre sur l'accueil) : une fois prête, on lui renvoie le lien.
        for _ in 0..40 {
            if !mpris("PlaybackStatus").is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        std::thread::sleep(Duration::from_secs(4));
        send()?;
    }
    if !jouer {
        return Ok("ouvert dans Deezer".into());
    }
    // La fenêtre peut être cachée dans la barre système : le lien la fait réapparaître.
    for _ in 0..16 {
        if window_id().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(3)); // chargement de la page
    set_shuffle(aleatoire);
    let mode = if aleatoire { " en aléatoire" } else { "" };
    for attempt in 0..3 {
        match press_play() {
            Ok(()) => {
                std::thread::sleep(Duration::from_secs(2));
                if playing() && title() != before {
                    if aleatoire {
                        // Le bouton ▶ part du premier titre : on saute à un titre au hasard.
                        set_shuffle(true);
                        next();
                        std::thread::sleep(Duration::from_millis(1200));
                    }
                    return Ok(format!("lancé dans Deezer{mode} : « {} »", title()));
                }
            }
            Err(e) if attempt == 2 => return Ok(format!("ouvert dans Deezer, mais lecture non lancée ({e}) : appuie sur ▶")),
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    Ok(if playing() {
        format!("Deezer joue « {} » (je ne suis pas sûr que ce soit la playlist demandée)", title())
    } else {
        "ouvert dans Deezer, mais la lecture n'a pas démarré : appuie sur ▶".into()
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn liens() {
        assert_eq!(super::to_app_link("https://www.deezer.com/fr/playlist/1109890291?utm=x").unwrap(),
                   "deezer://www.deezer.com/playlist/1109890291");
        assert_eq!(super::to_app_link("deezer.com/album/302127").unwrap(), "deezer://www.deezer.com/album/302127");
        assert!(super::to_app_link("https://example.com/playlist/1").is_err());
    }
}
