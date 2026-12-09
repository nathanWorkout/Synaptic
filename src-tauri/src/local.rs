// Commandes reconnues directement sur le PC, sans appeler l'IA (0 token, réponse instantanée) :
// volume, lecture / pause / suivant, heure, date, micro, routines.
// Seules les phrases COURTES et sans ambiguïté sont prises ici ; tout le reste part à l'IA.

/// Phrase simplifiée : minuscules, sans accents, ponctuation -> espaces, mots séparés par un espace.
fn simplify(text: &str) -> String {
    let lowered: String = text
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    lowered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Retire « Synaptic », « ok », « s'il te plaît »… autour de la demande.
fn strip_fillers(s: &str) -> String {
    const DROP: &[&str] = &["synaptic", "synaptique", "sinaptique", "sinaptic", "synaptik", "ok", "okay", "hey",
                            "dis", "stp", "svp", "please", "merci", "bon", "alors", "euh", "vas", "y"];
    let mut words: Vec<&str> = s.split(' ').filter(|w| !w.is_empty()).collect();
    while words.first().is_some_and(|w| DROP.contains(w)) {
        words.remove(0);
    }
    let mut joined = words.join(" ");
    for tail in [" s il te plait", " s il vous plait", " stp", " svp", " merci", " synaptic"] {
        if let Some(rest) = joined.strip_suffix(tail) {
            joined = rest.to_string();
        }
    }
    joined.trim().to_string()
}

fn has_any(s: &str, words: &[&str]) -> bool {
    let padded = format!(" {s} ");
    words.iter().any(|w| padded.contains(&format!(" {w} ")))
}

fn number(s: &str) -> Option<i64> {
    s.split(' ').find_map(|w| w.parse::<i64>().ok())
}

/// Ce que la commande locale doit faire.
enum Intent {
    Volume(&'static str, Option<i64>),
    Media(&'static str),
    Time,
    Date,
    MuteMic,
    Game((String, String, bool)),
    Timer(u64),
    CloseAll,
    Screenshot(&'static str),
    Playlist(crate::shortcuts::Shortcut, bool),
    Dictation,
}

/// « 10 minutes », « 1 heure 30 », « une demi heure », « 45 secondes » -> secondes.
fn duration(s: &str) -> Option<u64> {
    if s.contains("demi heure") { return Some(1800); }
    if s.contains("quart d heure") { return Some(900); }
    let words: Vec<&str> = s.split(' ').collect();
    let num = |w: &str| -> Option<u64> {
        w.parse().ok().or(match w {
            "un" | "une" => Some(1), "deux" => Some(2), "trois" => Some(3), "quatre" => Some(4), "cinq" => Some(5),
            "six" => Some(6), "sept" => Some(7), "huit" => Some(8), "neuf" => Some(9), "dix" => Some(10),
            "quinze" => Some(15), "vingt" => Some(20), "trente" => Some(30), _ => None,
        })
    };
    let mut total = 0;
    for (i, w) in words.iter().enumerate() {
        let Some(n) = num(w) else { continue };
        let unit = words.get(i + 1).copied().unwrap_or("");
        total += match unit {
            "seconde" | "secondes" | "s" | "sec" => n,
            "minute" | "minutes" | "min" | "mn" => n * 60,
            "heure" | "heures" | "h" => n * 3600,
            _ => 0,
        };
    }
    (total > 0).then_some(total)
}

fn detect(raw: &str) -> Option<Intent> {
    let s = strip_fillers(&simplify(raw));
    // ---- playlist du carnet : « ouvre la playlist jeux vidéo sur deezer et lance-la en aléatoire »
    if s.contains("playlist") && !has_any(&s, &["retiens", "ajoute", "enregistre", "supprime", "c est"]) {
        let after = s.split("playlist").nth(1).unwrap_or("");
        const DROP: &[&str] = &["sur", "dans", "deezer", "en", "mode", "aleatoire", "et", "lance", "la", "le", "mets",
            "joue", "ouvre", "moi", "au", "hasard", "melange", "melangee", "shuffle", "de", "ma", "mon", "s", "il", "te", "plait"];
        let name: Vec<&str> = after.split(' ').filter(|w| !w.is_empty() && !DROP.contains(w)).collect();
        if !name.is_empty() {
            if let Some(p) = crate::shortcuts::find(&name.join(" "), Some("playlist")) {
                let shuffle = has_any(&s, &["aleatoire", "hasard", "melange", "shuffle"]);
                return Some(Intent::Playlist(p, shuffle));
            }
        }
    }
    if s.is_empty() || s.split(' ').count() > 9 {
        return None; // phrase longue : sans doute une vraie demande pour l'IA
    }


    // ---- minuteur : « mets un minuteur de 10 minutes », « minuteur 5 minutes »
    if s.starts_with("minuteur") || s.starts_with("timer") || has_any(&s, &["un minuteur", "le minuteur"]) && !has_any(&s, &["annule", "arrete", "supprime", "combien", "reste"]) {
        if let Some(secs) = duration(&s) {
            return Some(Intent::Timer(secs));
        }
    }
    // ---- dictée
    if ["dictee", "mode dictee", "lance la dictee", "commence la dictee", "ecris ce que je dis", "ecris ce que je vais dire",
        "prends en dictee", "tape ce que je dis", "tape ce que je vais dire"].contains(&s.as_str()) {
        return Some(Intent::Dictation);
    }

    // ---- jeu Steam installé : « lance celeste », « joue à celeste »
    for verb in ["lance moi ", "lance ", "lancer ", "demarre ", "joue a ", "jouer a ", "on joue a ", "ouvre le jeu ", "lance le jeu "] {
        if let Some(rest) = s.strip_prefix(verb) {
            if let Some(g) = crate::games::find(rest) {
                return Some(Intent::Game(g));
            }
        }
    }

    // ---- « prends une capture d'écran », « fais un screen » (pas « regarde mon écran »)
    if (s.contains("capture") || has_any(&s, &["screen", "screenshot", "screene", "skrine", "screenshoot"]))
        && !has_any(&s, &["regarde", "lis", "decris", "quoi", "qu", "explique", "analyse", "dis"])
    {
        // Par défaut la fenêtre active ; l'écran entier seulement si on le demande.
        // « tout l'écran » : l'écran où tu es ; « les deux écrans » : tout le bureau.
        let zone = if has_any(&s, &["ecrans", "bureau"]) || s.contains("deux ecran") { "tous" }
            else if s.contains("ecran entier") || s.contains("tout l ecran") || s.contains("plein ecran") { "ecran" }
            else { "fenetre" };
        return Some(Intent::Screenshot(zone));
    }
    // ---- « ferme tout », « ferme toutes les applis / fenêtres »
    if has_any(&s, &["ferme", "fermer", "quitte"]) && !has_any(&s, &["onglet", "onglets"])
        && (s.ends_with(" tout") || s.contains(" tout sauf") || has_any(&s, &["toutes", "tous"])
            && has_any(&s, &["applis", "applications", "fenetres", "programmes", "logiciels", "apps"]))
    {
        return Some(Intent::CloseAll);
    }
    let about_sound = has_any(&s, &["son", "volume", "audio"]);
    // ---- volume
    if about_sound || has_any(&s, &["fort"]) {
        if has_any(&s, &["coupe", "mute", "eteins", "enleve"]) && about_sound {
            return Some(Intent::Volume("couper", None));
        }
        if has_any(&s, &["remets", "reactive", "rallume", "unmute", "retablis"]) && about_sound {
            return Some(Intent::Volume("remettre", None));
        }
        if has_any(&s, &["monte", "augmente", "plus"]) {
            return Some(Intent::Volume("monter", number(&s).filter(|n| *n <= 50)));
        }
        if has_any(&s, &["baisse", "diminue", "descends", "moins"]) {
            return Some(Intent::Volume("baisser", number(&s).filter(|n| *n <= 50)));
        }
        if about_sound && has_any(&s, &["mets", "met", "regle", "a"]) {
            if let Some(n) = number(&s) {
                return Some(Intent::Volume("regler", Some(n)));
            }
        }
        if about_sound && has_any(&s, &["combien", "quel", "niveau"]) {
            return Some(Intent::Volume("etat", None));
        }
    }

    // ---- micro (on ne peut pas le rallumer à la voix une fois coupé : bouton M ou barre système)
    if has_any(&s, &["coupe", "eteins", "desactive"]) && has_any(&s, &["micro"]) {
        return Some(Intent::MuteMic);
    }

    // ---- lecture
    let about_media = has_any(&s, &["musique", "chanson", "video", "morceau", "titre", "son", "piste", "lecture"]);
    if s == "pause" || has_any(&s, &["pause"]) || (has_any(&s, &["arrete", "stoppe", "stop"]) && about_media) {
        return Some(Intent::Media("pause"));
    }
    if s == "play" || s == "lecture" || (has_any(&s, &["reprends", "relance", "remets", "joue", "continue"]) && about_media)
        || s == "reprends" {
        return Some(Intent::Media("lecture"));
    }
    if s == "suivant" || s == "suivante" || s == "passe" || s == "skip"
        || (has_any(&s, &["suivant", "suivante", "passe", "zappe"]) && about_media) {
        return Some(Intent::Media("suivant"));
    }
    if s == "precedent" || s == "precedente"
        || (has_any(&s, &["precedent", "precedente", "reviens"]) && about_media) {
        return Some(Intent::Media("precedent"));
    }
    if has_any(&s, &["quoi", "quelle", "quel", "titre", "nom"]) && has_any(&s, &["musique", "chanson", "morceau"])
        && !has_any(&s, &["mets", "lance", "joue", "cherche"]) {
        return Some(Intent::Media("quoi"));
    }

    // ---- heure / date
    if has_any(&s, &["heure"]) && has_any(&s, &["quelle", "quel", "il est", "est"]) {
        return Some(Intent::Time);
    }
    if (has_any(&s, &["jour", "date"]) && has_any(&s, &["quel", "quelle", "sommes", "on est", "est"]))
        || s.contains("on est le combien") {
        return Some(Intent::Date);
    }
    None
}

fn now(fmt: &str) -> String {
    std::process::Command::new("date")
        .arg(fmt)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Si la phrase est une commande locale, l'exécute et renvoie la réponse à dire.
pub fn handle(text: &str) -> Option<String> {
    let intent = detect(text)?;
    let reply = match intent {
        Intent::Volume(action, value) => {
            let args = serde_json::json!({ "action": action, "valeur": value });
            spoken(crate::tools::execute("volume", &args), match action {
                "couper" => "Son coupé.",
                "remettre" => "Le son est revenu.",
                _ => "",
            })
        }
        Intent::Media(action) => {
            let out = crate::tools::execute("media", &serde_json::json!({ "action": action }));
            spoken(out, match action {
                "pause" => "C'est en pause.",
                "lecture" => "C'est reparti.",
                _ => "",
            })
        }
        Intent::Time => {
            let t = now("+%H:%M");
            let (h, m) = t.split_once(':').unwrap_or(("0", "0"));
            let h: u32 = h.parse().unwrap_or(0);
            let m: u32 = m.parse().unwrap_or(0);
            if m == 0 { format!("Il est {h} heures.") } else { format!("Il est {h} heures {m}.") }
        }
        Intent::Date => {
            let d = std::process::Command::new("date")
                .env("LC_TIME", "fr_FR.UTF-8")
                .arg("+%A %-d %B %Y")
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            format!("On est le {d}.")
        }
        Intent::Game(g) => match crate::games::launch(&g) {
            Ok(_) => format!("Je lance {}.", g.0),
            Err(e) => format!("Je n'arrive pas à lancer {} : {e}.", g.0),
        },
        Intent::Playlist(p, shuffle) => match crate::deezer::open(&p.valeur, true, shuffle) {
            Ok(r) if r.starts_with("lancé") => format!("Playlist {}{} lancée.", p.nom, if shuffle { " en aléatoire" } else { "" }),
            Ok(r) => spoken(r, ""),
            Err(e) => format!("Je n'arrive pas à ouvrir la playlist {} : {e}.", p.nom),
        },
        Intent::Screenshot(_) if !crate::settings::get().permissions.ecran =>
            "Les captures d'écran sont désactivées dans les Réglages, section Autorisations.".into(),
        Intent::Screenshot(zone) => match crate::screen::snapshot(zone) {
            Ok(_) => "Capture copiée dans le presse-papiers.".into(),
            Err(e) => format!("La capture n'a pas marché : {e}."),
        },
        Intent::CloseAll => match crate::windows::close_all() {
            Ok(r) if r.starts_with("aucune") => "Il n'y a rien à fermer.".into(),
            Ok(_) => "J'ai tout fermé.".into(),
            Err(e) => format!("Je n'arrive pas à fermer les fenêtres : {e}."),
        },
        Intent::Timer(secs) => match crate::reminders::add("", Some(secs), None) {
            Ok(_) => format!("Minuteur de {} lancé.", crate::reminders::delay_text(secs)),
            Err(e) => format!("Je n'ai pas pu lancer le minuteur : {e}."),
        },
        Intent::Dictation => {
            crate::audio::start_dictation();
            "Je t'écoute. Dis « fin de dictée » pour arrêter.".to_string()
        }
        Intent::MuteMic => {
            crate::audio::set_muted(true);
            crate::status::emit("muted", true);
            "Micro coupé. Appuie sur M ou passe par la barre système pour le rallumer.".to_string()
        }
    };
    Some(reply)
}

/// Phrase à dire à partir du résultat d'un outil (ou de son erreur).
fn spoken(out: String, fixed: &str) -> String {
    let sentence = |t: &str| {
        let t = t.trim().trim_end_matches('.');
        let mut chars = t.chars();
        match chars.next() {
            Some(c) => format!("{}{}.", c.to_uppercase(), chars.as_str()),
            None => "C'est fait.".into(),
        }
    };
    if let Some(err) = out.strip_prefix("ERREUR:") {
        return sentence(err);
    }
    if !fixed.is_empty() {
        return fixed.to_string();
    }
    sentence(&out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(t: &str) -> &'static str {
        match detect(t) {
            Some(Intent::Volume(a, _)) => a,
            Some(Intent::Media(a)) => a,
            Some(Intent::Time) => "heure",
            Some(Intent::Date) => "date",
            Some(Intent::MuteMic) => "micro",
            Some(Intent::Game(_)) => "jeu",
            Some(Intent::Timer(_)) => "minuteur",
            Some(Intent::CloseAll) => "fermer tout",
            Some(Intent::Screenshot("tous")) => "capture tous",
            Some(Intent::Screenshot("ecran")) => "capture ecran",
            Some(Intent::Screenshot(_)) => "capture fenetre",
            Some(Intent::Playlist(..)) => "playlist",
            Some(Intent::Dictation) => "dictee",
            None => "ia",
        }
    }

    #[test]
    fn commandes_locales() {
        let cases = [
            ("Synaptic, monte le son.", "monter"),
            ("monte le volume de 20", "monter"),
            ("Baisse le son s'il te plaît", "baisser"),
            ("Mets le volume à 30.", "regler"),
            ("Coupe le son", "couper"),
            ("remets le son", "remettre"),
            ("Pause.", "pause"),
            ("mets la musique en pause", "pause"),
            ("reprends la musique", "lecture"),
            ("Chanson suivante", "suivant"),
            ("passe à la musique suivante", "suivant"),
            ("musique précédente", "precedent"),
            ("c'est quoi cette musique ?", "quoi"),
            ("Quelle heure il est ?", "heure"),
            ("On est quel jour ?", "date"),
            ("coupe le micro", "micro"),
            ("Mets un minuteur de 10 minutes.", "minuteur"),
            ("minuteur 5 minutes", "minuteur"),
            ("lance un minuteur d'une demi-heure", "minuteur"),
            ("Écris ce que je dis.", "dictee"),
            ("mode dictée", "dictee"),
            ("Prends une capture d'écran.", "capture fenetre"),
            ("fais un screen", "capture fenetre"),
            ("fais une capture de la fenêtre", "capture fenetre"),
            ("screenshot de l'écran entier", "capture ecran"),
            ("capture de tout l'écran", "capture ecran"),
            ("fais une capture des deux écrans", "capture tous"),
            ("capture de tous les écrans", "capture tous"),
            ("regarde mon écran et dis-moi ce que tu vois", "ia"),
            ("Ferme tout.", "fermer tout"),
            ("ferme toutes les applis", "fermer tout"),
            ("Ferme toutes les fenêtres sauf Synaptic", "fermer tout"),
            ("ferme tout sauf toi", "fermer tout"),
            ("ferme Firefox", "ia"),
            ("ferme tous les onglets", "ia"),
            ("annule le minuteur", "ia"),
            ("rappelle-moi dans 20 minutes de sortir le linge", "ia"),
        ];
        for (t, k) in cases.iter() {
            assert_eq!(kind(t), *k, "{t}");
        }
        assert_eq!(duration(&simplify("mets un minuteur de 20 secondes")), Some(20));
        assert_eq!(duration(&simplify("minuteur 1 heure 30 minutes")), Some(5400));
        assert_eq!(duration(&simplify("un minuteur d une demi heure")), Some(1800));
        let cases = [
            // Doivent partir à l'IA :
            ("ouvre mon dossier Dev", "ia"),
            ("mets de la musique lofi sur YouTube", "ia"),
            ("explique moi pourquoi le son de ma vidéo est décalé par rapport à l'image", "ia"),
            ("oui", "ia"),
            ("quel temps fait-il demain", "ia"),
        ];
        for (t, want) in cases {
            assert_eq!(kind(t), want, "phrase : {t}");
        }
    }
}
