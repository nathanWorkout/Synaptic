// Les « outils » : les actions que l'IA a le droit de faire sur le PC.
//
// Règle de sécurité : uniquement ouvrir / lire / lancer. Aucun outil ne supprime,
// déplace ou exécute une commande libre écrite par l'IA.
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Dossier « courant » de l'assistant (pour « va dans Dev » puis « ouvre Nathan OS »).
static CURRENT_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn home() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("/"))
}

pub fn current_dir() -> PathBuf {
    CURRENT_DIR.lock().unwrap().clone().unwrap_or_else(home)
}

pub(crate) fn set_current_dir(p: &Path) {
    *CURRENT_DIR.lock().unwrap() = Some(p.to_path_buf());
}

/// Description des outils (format neutre : nom, description, schéma JSON des paramètres).
pub fn definitions() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "infos_systeme",
            "Infos sur le PC, lues à l'instant : date et heure, batterie, mémoire, disque, processeur, \
             réseau, volume, système, depuis quand il est allumé. Lecture seule.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "volume",
            "Règle le son de l'ordinateur. action = monter, baisser, regler (valeur = volume voulu de 0 à 100), \
             couper, remettre, etat. Pour monter/baisser, valeur = de combien (10 par défaut).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["monter", "baisser", "regler", "couper", "remettre", "etat"] },
                    "valeur": { "type": "integer" }
                },
                "required": ["action"]
            }),
        ),
        (
            "media",
            "Contrôle le lecteur de musique ou de vidéo en cours (Deezer, Spotify, YouTube dans Firefox, VLC…) : \
             pause, lecture, basculer, suivant, precedent, quoi (titre et artiste en cours).",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["pause", "lecture", "basculer", "suivant", "precedent", "quoi"] }
                },
                "required": ["action"]
            }),
        ),
        (
            "regarder_ecran",
            "Prend une capture d'écran et te décrit ce qu'on y voit (texte recopié mot pour mot). À utiliser \
             quand l'utilisateur parle de ce qu'il a sous les yeux : « regarde mon écran », « c'est quoi \
             ça », « cette erreur », « aide-moi avec ce que j'ai à l'écran ». zone : ecran (tout, par défaut) \
             ou fenetre (seulement la fenêtre active). question : ce qu'il faut regarder.",
            json!({
                "type": "object",
                "properties": {
                    "question": { "type": "string" },
                    "zone": { "type": "string", "enum": ["ecran", "fenetre"] }
                },
                "required": ["question"]
            }),
        ),
        (
            "lire_terminal",
            "Lit les dernières lignes affichées dans la Konsole (au premier plan, sinon la plus récente) : \
             pour expliquer une erreur de compilation ou de commande, « explique l'erreur », « pourquoi ça \
             plante ». onglet : nom d'un onglet précis (facultatif). lignes : combien (80 par défaut).",
            json!({
                "type": "object",
                "properties": {
                    "lignes": { "type": "integer" },
                    "onglet": { "type": "string" }
                }
            }),
        ),
        (
            "konsole_onglets",
            "Onglets de la Konsole : lister, nouveau (dans dossier), aller (nom = titre ou numéro), suivant, precedent.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["lister", "nouveau", "aller", "suivant", "precedent"] },
                    "dossier": { "type": "string" },
                    "nom": { "type": "string" }
                },
                "required": ["action"]
            }),
        ),
        (
            "rappel",
            "Rappels et minuteurs. creer : texte (ce qu'il faut rappeler, vide pour un simple minuteur) + \
             dans_minutes (ex: 20, 0.5, 90) OU heure (\"18:30\", aujourd'hui ou demain si passée). \
             lister : rappels en attente. annuler : quoi = numéro, mots du rappel, ou \"tout\".",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["creer", "lister", "annuler"] },
                    "texte": { "type": "string" },
                    "dans_minutes": { "type": "number" },
                    "heure": { "type": "string" },
                    "quoi": { "type": "string" }
                },
                "required": ["action"]
            }),
        ),
        (
            "dictee",
            "Lance la dictée : les phrases suivantes de l'utilisateur sont tapées dans la fenêtre active \
             jusqu'à « fin de dictée ». Pour « écris ce que je dis », « prends en dictée », « dicte ».",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "capture_ecran",
            "Prend une capture de la fenêtre active (zone=fenetre, par défaut), de l'écran actif (zone=ecran : \
             « tout l'écran », « l'écran entier ») ou de tous les écrans (zone=tous : « les deux écrans »), la copie \
             dans le presse-papiers et l'enregistre dans ~/Images/Captures d'écran. Pas pour décrire l'écran \
             (ça, c'est regarder_ecran).",
            json!({
                "type": "object",
                "properties": { "zone": { "type": "string", "enum": ["fenetre", "ecran", "tous"] } }
            }),
        ),
        (
            "raccourci",
            "Carnet de raccourcis de l'utilisateur (dossiers, playlists Deezer, liens). ajouter : nom + type \
             (dossier, playlist, lien) + valeur (chemin ou lien), quand il dit « retiens que ma playlist X c'est \
             <lien> » ou « mon projet X est dans <dossier> ». supprimer : nom.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["ajouter", "supprimer"] },
                    "nom": { "type": "string" },
                    "type": { "type": "string", "enum": ["dossier", "playlist", "lien"] },
                    "valeur": { "type": "string" }
                },
                "required": ["action", "nom"]
            }),
        ),
        (
            "memoriser",
            "Retient durablement un fait court sur l'utilisateur ou ses préférences (ex: « Nathan-OS est dans \
             ~/Dev/Nathan-OS », « préfère des réponses très courtes »). À utiliser quand l'utilisateur dit de \
             retenir quelque chose, ou quand tu découvres une info utile et durable (chemin de projet trouvé, \
             préférence exprimée). UN SEUL fait par appel : s'il y en a plusieurs, appelle memoriser plusieurs \
             fois (pour pouvoir en oublier un sans perdre les autres). Jamais de mot de passe, clé ou info sensible.",
            json!({
                "type": "object",
                "properties": { "fait": { "type": "string" } },
                "required": ["fait"]
            }),
        ),
        (
            "oublier",
            "Oublie ce que tu avais retenu sur un sujet : sujet = quelques mots tirés du souvenir à effacer \
             (tous les souvenirs qui les contiennent sont effacés, donc sois précis).",
            json!({
                "type": "object",
                "properties": { "sujet": { "type": "string" } },
                "required": ["sujet"]
            }),
        ),
        (
            "deezer_ouvrir",
            "Ouvre une playlist, un album, un artiste ou un titre dans l'appli Deezer à partir de son lien \
             (https://www.deezer.com/…/playlist/123 ou lien de partage link.deezer.com). jouer=true pour le lancer.",
            json!({
                "type": "object",
                "properties": {
                    "lien": { "type": "string" },
                    "jouer": { "type": "boolean" },
                    "aleatoire": { "type": "boolean" }
                },
                "required": ["lien", "jouer"]
            }),
        ),
        (
            "chercher_fichier",
            "Cherche des fichiers TOI-MÊME (ne demande jamais le nom exact à l'utilisateur). Par nom approché \
             (mots : donne plusieurs variantes, en français ET en anglais, et des abréviations, ex. lettre de \
             motivation -> 'lettre motivation letter motiv cover'), dans un dossier précis (dossier : nom approché \
             comme 'nathan os' ou chemin), par extension (extension : 'c', 'py', 'docx'…), ou par texte CONTENU \
             dans les fichiers (contenu : comme grep). Tous les champs sont facultatifs mais il en faut au moins un. \
             Sans mots, liste les fichiers du dossier (et de l'extension).",
            json!({
                "type": "object",
                "properties": {
                    "mots": { "type": "string", "description": "Mots du nom et variantes, séparés par des espaces" },
                    "type": { "type": "string", "enum": ["document", "image", "video", "audio", "tout"] },
                    "dossier": { "type": "string", "description": "Où chercher (vide = tout le dossier personnel)" },
                    "extension": { "type": "string", "description": "Extension sans le point, ex: c" },
                    "contenu": { "type": "string", "description": "Texte à trouver À L'INTÉRIEUR des fichiers" }
                },
                "required": ["type"]
            }),
        ),
        (
            "trouver_dossier",
            "Cherche un dossier par son nom (approximatif : espaces, tirets, majuscules et accents ignorés) \
             dans le dossier personnel de l'utilisateur. À utiliser AVANT d'ouvrir un dossier dont \
             tu ne connais pas le chemin exact (ex: 'nathan os' -> ~/Dev/Nathan-OS).",
            json!({
                "type": "object",
                "properties": { "nom": { "type": "string", "description": "Nom du dossier tel que dit par l'utilisateur" } },
                "required": ["nom"]
            }),
        ),
        (
            "lister_dossier",
            "Liste le contenu d'un dossier (sous-dossiers terminés par /). Chemin absolu, ~ ou relatif au dossier courant.",
            json!({
                "type": "object",
                "properties": { "chemin": { "type": "string" } },
                "required": ["chemin"]
            }),
        ),
        (
            "ouvrir_dossier",
            "Ouvre un dossier dans le gestionnaire de fichiers et en fait le dossier courant.",
            json!({
                "type": "object",
                "properties": { "chemin": { "type": "string" } },
                "required": ["chemin"]
            }),
        ),
        (
            "ouvrir_terminal",
            "Ouvre un terminal (Konsole) dans un dossier, éventuellement avec neovim. Pour ouvrir UN FICHIER \
             précis dans neovim, mets son chemin dans fichier (sinon neovim n'affiche que le dossier).",
            json!({
                "type": "object",
                "properties": {
                    "chemin": { "type": "string", "description": "Dossier" },
                    "neovim": { "type": "boolean", "description": "true pour lancer neovim" },
                    "fichier": { "type": "string", "description": "Fichier à ouvrir dans neovim (chemin complet)" }
                },
                "required": ["chemin", "neovim"]
            }),
        ),
        (
            "ouvrir_url",
            "Ouvre une adresse web (http/https) dans le navigateur. Pour une recherche YouTube : \
             https://www.youtube.com/results?search_query=... ; pour Google : https://www.google.com/search?q=...",
            json!({
                "type": "object",
                "properties": { "url": { "type": "string" } },
                "required": ["url"]
            }),
        ),
        (
            "page_lire",
            "Lit l'onglet actif de Firefox : titre, adresse, liste NUMÉROTÉE des liens/boutons/champs, et le texte. \
             À utiliser pour résumer une page, ou avant page_cliquer / page_remplir pour connaître les numéros.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "page_cliquer",
            "Clique sur l'élément numéro N de l'onglet actif (numéros donnés par page_lire).",
            json!({
                "type": "object",
                "properties": { "numero": { "type": "integer" } },
                "required": ["numero"]
            }),
        ),
        (
            "page_remplir",
            "Remplace le contenu du champ numéro N par un texte, et appuie sur Entrée si valider=true.",
            json!({
                "type": "object",
                "properties": {
                    "numero": { "type": "integer" },
                    "texte": { "type": "string" },
                    "valider": { "type": "boolean" }
                },
                "required": ["numero", "texte", "valider"]
            }),
        ),
        (
            "page_aller",
            "Ouvre une adresse dans l'onglet actif de Firefox (au lieu d'un nouvel onglet).",
            json!({
                "type": "object",
                "properties": { "url": { "type": "string" } },
                "required": ["url"]
            }),
        ),
        (
            "page_action",
            "Action sur l'onglet actif : défiler vers le bas/haut, page précédente (retour), suivante, recharger.",
            json!({
                "type": "object",
                "properties": { "action": { "type": "string", "enum": ["bas", "haut", "retour", "suivant", "recharger"] } },
                "required": ["action"]
            }),
        ),
        (
            "ouvrir_fichier",
            "Ouvre un fichier. Documents (docx, odt, pdf, xlsx, pptx…) : onlyoffice si l'utilisateur le demande \
             ou s'il parle de traitement de texte, sinon defaut (l'appli habituelle du fichier). Texte et code : \
             kwrite (ou kate), ou nvim si l'utilisateur dit Neovim / nvim / « en console » (ouvert dans un \
             terminal Konsole). Pour nvim/kwrite/kate, un fichier inexistant sera créé à l'enregistrement.",
            json!({
                "type": "object",
                "properties": {
                    "chemin": { "type": "string", "description": "Chemin du fichier (~/..., absolu, ou relatif au dossier courant)" },
                    "application": { "type": "string", "enum": ["nvim", "kwrite", "kate", "onlyoffice", "libreoffice", "defaut"] }
                },
                "required": ["chemin", "application"]
            }),
        ),
        (
            "app_lire",
            "Lit la fenêtre d'une application du bureau (KDE/GTK) : liste NUMÉROTÉE des boutons, menus, champs \
             et zones de texte (avec leur contenu). 'application' = nom de l'appli (ex: kwrite, dolphin) ou \
             'active'. Équivalent de page_lire pour les applications (pas pour Firefox : utilise page_lire).",
            json!({
                "type": "object",
                "properties": { "application": { "type": "string" } },
                "required": ["application"]
            }),
        ),
        (
            "app_cliquer",
            "Active l'élément numéro N de la dernière fenêtre lue avec app_lire (bouton, menu, case…).",
            json!({
                "type": "object",
                "properties": { "numero": { "type": "integer" } },
                "required": ["numero"]
            }),
        ),
        (
            "app_ecrire",
            "Place le curseur dans la zone de texte numéro N (lue avec app_lire) et y tape un texte \
             (ajouté à l'endroit du curseur). Utilise '\\n' pour les retours à la ligne.",
            json!({
                "type": "object",
                "properties": {
                    "numero": { "type": "integer" },
                    "texte": { "type": "string" },
                    "valider": { "type": "boolean", "description": "true pour appuyer sur Entrée après" }
                },
                "required": ["numero", "texte", "valider"]
            }),
        ),
        (
            "lister_fenetres",
            "Liste les fenêtres ouvertes (application — titre), en indiquant la fenêtre active.",
            json!({ "type": "object", "properties": {} }),
        ),
        (
            "fenetre",
            "Agit sur une fenêtre : la mettre au premier plan (activer), la fermer, la réduire, la basculer en \
             plein écran, maximiser, ou toujours au premier plan. 'nom' = morceau du nom de l'application ou \
             du titre (ex: 'firefox', 'discord', 'dolphin'), ou 'active' pour la fenêtre actuelle. \
             action=fermer avec nom='tout' ferme toutes les fenêtres sauf Synaptic (« ferme tout »). \
             Avant de taper du texte dans une application, active sa fenêtre.",
            json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["activer", "fermer", "reduire", "plein_ecran", "maximiser", "toujours_devant"] },
                    "nom": { "type": "string" }
                },
                "required": ["action", "nom"]
            }),
        ),
        (
            "taper_texte",
            "Tape un texte dans la fenêtre active (là où se trouve le curseur). Mettre terminal=true si la \
             fenêtre active est un terminal (Konsole). Ne tape jamais de commande dangereuse dans un terminal.",
            json!({
                "type": "object",
                "properties": {
                    "texte": { "type": "string" },
                    "terminal": { "type": "boolean" }
                },
                "required": ["texte", "terminal"]
            }),
        ),
        (
            "touches",
            "Appuie sur une touche ou une combinaison dans la fenêtre active. Exemples : 'enter', 'ctrl+t' \
             (nouvel onglet), 'ctrl+l' (barre d'adresse), 'ctrl+w', 'alt+tab', 'f11', 'esc', 'super', \
             'volumeup', 'volumedown', 'mute', 'playpause', 'next', 'previous'. \
             Astuce : sur YouTube, '/' place le curseur dans la barre de recherche.",
            json!({
                "type": "object",
                "properties": { "combinaison": { "type": "string" } },
                "required": ["combinaison"]
            }),
        ),
        (
            "clic_souris",
            "Clique avec la souris à l'endroit où se trouve le pointeur.",
            json!({
                "type": "object",
                "properties": {
                    "bouton": { "type": "string", "enum": ["gauche", "droit", "milieu"] },
                    "double": { "type": "boolean" }
                },
                "required": ["bouton", "double"]
            }),
        ),
        (
            "defiler",
            "Fait défiler la page avec la molette de la souris.",
            json!({
                "type": "object",
                "properties": {
                    "direction": { "type": "string", "enum": ["haut", "bas"] },
                    "crans": { "type": "integer", "description": "1 à 30, 5 par défaut" }
                },
                "required": ["direction", "crans"]
            }),
        ),
        (
            "attendre",
            "Attend quelques secondes (1 à 5), par exemple qu'une application ou une page ait fini de s'ouvrir \
             avant de taper du texte dedans.",
            json!({
                "type": "object",
                "properties": { "secondes": { "type": "number" } },
                "required": ["secondes"]
            }),
        ),
        (
            "recherche_web",
            "Cherche une information à jour sur internet (actualité, météo, prix, horaires, résultats sportifs, \
             sorties, tout ce qui peut avoir changé récemment) et renvoie un court résumé.",
            json!({
                "type": "object",
                "properties": { "question": { "type": "string", "description": "La question complète, avec le lieu/la date si utile" } },
                "required": ["question"]
            }),
        ),
        (
            "chercher_paquet",
            "Cherche un logiciel à installer sur Fedora, dans les dépôts dnf et sur Flathub. \
             Indique aussi s'il est déjà installé. À utiliser AVANT installer_paquet pour trouver le nom exact \
             (ex: vim -> vim-enhanced en dnf ; discord -> com.discordapp.Discord en flatpak).",
            json!({
                "type": "object",
                "properties": { "nom": { "type": "string" } },
                "required": ["nom"]
            }),
        ),
        (
            "installer_paquet",
            "Ouvre Konsole avec la commande d'installation (sudo dnf install ou flatpak install flathub). \
             L'utilisateur tape lui-même son mot de passe et confirme dans le terminal : dis-lui de le faire. \
             Préfère dnf si le paquet existe dans les dépôts, sinon flatpak.",
            json!({
                "type": "object",
                "properties": {
                    "source": { "type": "string", "enum": ["dnf", "flatpak"] },
                    "nom": { "type": "string", "description": "Nom exact du paquet dnf ou identifiant Flathub (ex: com.discordapp.Discord)" }
                },
                "required": ["source", "nom"]
            }),
        ),
        (
            "lancer_app",
            "Lance une application installée à partir de son nom (ex: firefox, discord, steam, obsidian).",
            json!({
                "type": "object",
                "properties": { "nom": { "type": "string" } },
                "required": ["nom"]
            }),
        ),
    ]
}

/// Catégorie de permission de chaque outil (réglable dans l'interface).
fn allowed(name: &str) -> bool {
    let p = crate::settings::get().permissions;
    match name {
        "infos_systeme" | "memoriser" | "oublier" | "rappel" | "raccourci" => true,
        "dictee" => p.clavier_souris, // rien de sensible (secrets refusés)
        "chercher_fichier" | "trouver_dossier" | "lister_dossier" | "ouvrir_dossier" | "ouvrir_terminal" | "ouvrir_fichier" => p.fichiers,
        "lancer_app" | "ouvrir_url" | "volume" | "media" | "deezer_ouvrir" => p.applications,
        "chercher_paquet" | "installer_paquet" => p.installation,
        "taper_texte" | "touches" | "clic_souris" | "defiler" | "attendre" => p.clavier_souris,
        "lister_fenetres" | "fenetre" => p.fenetres,
        "recherche_web" => p.recherche_web,
        "regarder_ecran" | "capture_ecran" => p.ecran,
        "lire_terminal" | "konsole_onglets" => p.terminal,
        n if n.starts_with("page_") => p.firefox,
        n if n.starts_with("app_") => p.bureau,
        _ => false,
    }
}

/// Les outils proposés à l'IA : seulement ceux autorisés dans les réglages.
pub fn enabled_definitions() -> Vec<(&'static str, &'static str, Value)> {
    definitions().into_iter().filter(|(n, _, _)| allowed(n)).collect()
}

/// Libellé lisible d'une action, pour l'historique de l'interface.
fn describe(name: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let n = |k: &str| args.get(k).map(|v| v.to_string()).unwrap_or_default();
    let short = |t: String| if t.chars().count() > 60 { format!("{}…", t.chars().take(60).collect::<String>()) } else { t };
    match name {
        "infos_systeme" => "Regarde les infos du PC".into(),
        "memoriser" => format!("Retient « {} »", short(s("fait"))),
        "rappel" => format!("Rappel : {} {}", s("action"), short(s("texte"))),
        "raccourci" => format!("Raccourci : {} « {} »", s("action"), s("nom")),
        "dictee" => "Lance la dictée".into(),
        "capture_ecran" => match s("zone").as_str() { "ecran" => "Capture de l'écran".into(), "tous" => "Capture de tous les écrans".into(), _ => "Capture de la fenêtre".into() },
        "regarder_ecran" => if s("zone") == "fenetre" { "Regarde la fenêtre active".into() } else { "Regarde l'écran".into() },
        "lire_terminal" => "Lit le terminal".into(),
        "konsole_onglets" => format!("Onglets Konsole : {}", s("action")),
        "oublier" => format!("Oublie « {} »", s("sujet")),
        "chercher_fichier" => {
            let what = [s("mots"), s("contenu"), s("extension").trim_start_matches('.').to_string()]
                .into_iter().find(|v| !v.is_empty()).unwrap_or_default();
            if s("dossier").is_empty() { format!("Cherche « {what} »") } else { format!("Cherche « {what} » dans {}", s("dossier")) }
        }
        "deezer_ouvrir" => if args.get("jouer").and_then(|v| v.as_bool()).unwrap_or(false) { "Lance la playlist Deezer".into() } else { "Ouvre Deezer".into() },
        "volume" => match s("action").as_str() {
            "regler" => format!("Volume à {} %", n("valeur")),
            "etat" => "Regarde le volume".into(),
            a => format!("Son : {a}"),
        },
        "media" => format!("Lecture : {}", s("action")),
        "trouver_dossier" => format!("Cherche le dossier « {} »", s("nom")),
        "lister_dossier" => format!("Regarde le contenu de {}", s("chemin")),
        "ouvrir_dossier" => format!("Ouvre le dossier {}", s("chemin")),
        "ouvrir_terminal" => format!("Ouvre un terminal dans {}", s("chemin")),
        "ouvrir_fichier" => format!("Ouvre le fichier {}", s("chemin")),
        "ouvrir_url" => format!("Ouvre {}", short(s("url"))),
        "lancer_app" => format!("Lance {}", s("nom")),
        "chercher_paquet" => format!("Cherche le logiciel « {} »", s("nom")),
        "installer_paquet" => format!("Prépare l'installation de {}", s("nom")),
        "recherche_web" => format!("Cherche sur le web : {}", short(s("question"))),
        "taper_texte" => format!("Tape « {} »", short(s("texte"))),
        "touches" => format!("Appuie sur {}", s("combinaison")),
        "clic_souris" => format!("Clic {}", s("bouton")),
        "defiler" => format!("Défile vers le {}", s("direction")),
        "attendre" => format!("Attend {} s", n("secondes")),
        "lister_fenetres" => "Regarde les fenêtres ouvertes".into(),
        "fenetre" => format!("Fenêtre {} : {}", s("nom"), s("action").replace('_', " ")),
        "page_lire" => "Lit la page web".into(),
        "page_cliquer" => format!("Clique sur l'élément {} de la page", n("numero")),
        "page_remplir" => format!("Remplit le champ {} : « {} »", n("numero"), short(s("texte"))),
        "page_aller" => format!("Va sur {}", short(s("url"))),
        "page_action" => format!("Page : {}", s("action")),
        "app_lire" => format!("Lit la fenêtre {}", s("application")),
        "app_cliquer" => format!("Active l'élément {}", n("numero")),
        "app_ecrire" => format!("Écrit « {} »", short(s("texte"))),
        other => other.to_string(),
    }
}

/// Exécute un outil et renvoie un résultat texte destiné à l'IA.
pub fn execute(name: &str, args: &Value) -> String {
    let out = if allowed(name) {
        execute_inner(name, args)
    } else {
        "ERREUR: cette action est désactivée dans les réglages de Synaptic (permissions).".to_string()
    };
    let ok = !out.starts_with("ERREUR");
    let mut label = describe(name, args);
    if !ok {
        label = format!("{label} — {}", out.trim_start_matches("ERREUR:").trim().chars().take(120).collect::<String>());
    }
    crate::status::push("action", &label, Some(name), ok);
    out
}

fn execute_inner(name: &str, args: &Value) -> String {
    let s = |k: &str| args.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let b = |k: &str| args.get(k).and_then(|v| v.as_bool()).unwrap_or(false);
    let result = match name {
        "infos_systeme" => Ok(crate::sysinfo::report()),
        "memoriser" => crate::memory::add(&s("fait")),
        "raccourci" => if s("action") == "supprimer" { crate::shortcuts::remove(&s("nom")) }
            else { crate::shortcuts::add(&s("nom"), &s("type"), &s("valeur")) },
        "rappel" => match s("action").as_str() {
            "lister" => Ok(crate::reminders::list()),
            "annuler" => crate::reminders::cancel(&s("quoi")),
            _ => {
                let secs = args.get("dans_minutes").and_then(|v| v.as_f64()).map(|m| (m * 60.0).round() as u64);
                let h = s("heure");
                let clock = h.replace(['h', 'H'], ":").split_once(':').and_then(|(a, b)| {
                    Some((a.trim().parse().ok()?, if b.trim().is_empty() { 0 } else { b.trim().parse().ok()? }))
                });
                crate::reminders::add(&s("texte"), secs, clock)
            }
        },
        "dictee" => { crate::audio::start_dictation(); Ok("dictée lancée : dis à l'utilisateur, très court, qu'il peut parler et dire « fin de dictée » pour arrêter".into()) }
        "capture_ecran" => crate::screen::snapshot(&s("zone")),
        "regarder_ecran" => crate::screen::look(&s("question"), &s("zone")),
        "lire_terminal" => crate::konsole::read(args.get("lignes").and_then(|v| v.as_u64()).unwrap_or(80) as usize, &s("onglet")),
        "konsole_onglets" => crate::konsole::tabs(&s("action"), &s("dossier"), &s("nom")),
        "oublier" => crate::memory::forget(&s("sujet")),
        "chercher_fichier" => crate::files::search(&s("mots"), &s("type"), &s("dossier"), &s("extension"), &s("contenu")),
        "volume" => crate::media::volume(&s("action"), args.get("valeur").and_then(|v| v.as_i64())),
        "media" => crate::media::media(&s("action")),
        "deezer_ouvrir" => crate::deezer::open(&s("lien"), b("jouer"), b("aleatoire")),
        "trouver_dossier" => trouver_dossier(&s("nom")),
        "lister_dossier" => lister_dossier(&s("chemin")),
        "ouvrir_dossier" => ouvrir_dossier(&s("chemin")),
        "ouvrir_terminal" => ouvrir_terminal(&s("chemin"), args.get("neovim").and_then(|v| v.as_bool()).unwrap_or(false), &s("fichier")),
        "ouvrir_url" => ouvrir_url(&s("url")),
        "lancer_app" => lancer_app(&s("nom")),
        "chercher_paquet" => chercher_paquet(&s("nom")),
        "recherche_web" => crate::llm::web_search(&s("question")),
        "page_lire" => crate::browser::read_page(),
        "page_cliquer" => crate::browser::click(args.get("numero").and_then(|v| v.as_u64()).unwrap_or(0)),
        "page_remplir" => crate::browser::fill(
            args.get("numero").and_then(|v| v.as_u64()).unwrap_or(0), &s("texte"), b("valider")),
        "page_aller" => crate::browser::navigate(&s("url")),
        "page_action" => crate::browser::page_action(&s("action")),
        "ouvrir_fichier" => crate::desktop::open_file(&s("chemin"), &s("application")),
        "app_lire" => crate::desktop::read(Some(&s("application"))),
        "app_cliquer" => crate::desktop::click(args.get("numero").and_then(|v| v.as_u64()).unwrap_or(0)),
        "app_ecrire" => crate::desktop::write(
            args.get("numero").and_then(|v| v.as_u64()).unwrap_or(0), &s("texte"), b("valider")),
        "lister_fenetres" => crate::windows::list(),
        "fenetre" => crate::windows::act(&s("action"), &s("nom")),
        "taper_texte" => crate::input::type_text(&s("texte"), b("terminal")),
        "touches" => crate::input::press_combo(&s("combinaison")),
        "clic_souris" => crate::input::click(&s("bouton"), b("double")),
        "defiler" => crate::input::scroll(&s("direction"), args.get("crans").and_then(|v| v.as_i64()).unwrap_or(5)),
        "attendre" => {
            let secs = args.get("secondes").and_then(|v| v.as_f64()).unwrap_or(1.0).clamp(0.2, 5.0);
            std::thread::sleep(std::time::Duration::from_secs_f64(secs));
            Ok(format!("attendu {secs} s"))
        }
        "installer_paquet" => installer_paquet(&s("source"), &s("nom")),
        other => Err(format!("outil inconnu: {other}")),
    };
    let out = match result {
        Ok(ok) => ok,
        Err(e) => format!("ERREUR: {e}"),
    };
    println!("[Outil] {name}({args}) -> {}", out.chars().take(200).collect::<String>());
    out
}

// ---------- utilitaires ----------

/// Minuscules, sans accents, sans espaces/tirets/ponctuation : "Nathan-OS" == "nathan os".
pub fn normalize(s: &str) -> String {
    s.replace(['œ', 'Œ'], "oe").replace(['æ', 'Æ'], "ae")
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c => c,
        })
        .filter(|c| c.is_alphanumeric())
        .collect()
}

pub(crate) fn resolve(chemin: &str) -> Result<PathBuf, String> {
    let chemin = chemin.trim();
    let p = if chemin.is_empty() || chemin == "~" {
        home()
    } else if let Some(rest) = chemin.strip_prefix("~/") {
        home().join(rest)
    } else if Path::new(chemin).is_absolute() {
        PathBuf::from(chemin)
    } else {
        current_dir().join(chemin)
    };
    // « Nathan-OS » tout court : le dossier du carnet de raccourcis.
    let p = if !p.exists() { crate::shortcuts::folder(chemin).unwrap_or(p) } else { p };
    let p = p.canonicalize().map_err(|_| format!("le dossier '{}' n'existe pas", p.display()))?;
    if !p.is_dir() {
        return Err(format!("'{}' n'est pas un dossier", p.display()));
    }
    Ok(p)
}

fn spawn_detached(cmd: &mut Command) -> Result<(), String> {
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

// ---------- outils ----------

pub(crate) fn trouver_dossier(nom: &str) -> Result<String, String> {
    let target = normalize(nom);
    if target.is_empty() {
        return Err("nom vide".into());
    }
    // Dossier du carnet de raccourcis : réponse immédiate.
    if let Some(p) = crate::shortcuts::folder(nom) {
        return Ok(p.display().to_string());
    }
    const SKIP: &[&str] = &["node_modules", "target", "venv", "__pycache__", "build", "dist"];

    // Parcours en largeur du dossier perso, profondeur max 4, dossiers cachés ignorés.
    let mut found: Vec<(u8, usize, PathBuf)> = Vec::new(); // (score, profondeur, chemin)
    let mut queue = vec![(home(), 0usize)];
    let mut visited = 0;
    while let Some((dir, depth)) = queue.pop() {
        visited += 1;
        if visited > 20_000 {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if !ft.is_dir() {
                continue;
            }
            let n = normalize(&name);
            let score = if n == target { 3 } else if n.starts_with(&target) { 2 } else if n.contains(&target) { 1 } else { 0 };
            if score > 0 {
                found.push((score, depth, e.path()));
            }
            if depth < 4 {
                queue.insert(0, (e.path(), depth + 1));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    if found.is_empty() {
        return Ok(format!("aucun dossier ressemblant à '{nom}' trouvé"));
    }
    Ok(found.iter().take(5).map(|f| f.2.display().to_string()).collect::<Vec<_>>().join("\n"))
}

fn lister_dossier(chemin: &str) -> Result<String, String> {
    let p = resolve(chemin)?;
    let mut items: Vec<String> = std::fs::read_dir(&p)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            if e.path().is_dir() { format!("{n}/") } else { n }
        })
        .collect();
    items.sort();
    let total = items.len();
    items.truncate(60);
    Ok(format!("{} ({} éléments):\n{}", p.display(), total, items.join("\n")))
}

fn ouvrir_dossier(chemin: &str) -> Result<String, String> {
    let p = resolve(chemin)?;
    if !(crate::visible::enabled() && crate::visible::ok("Dolphin", crate::visible::open_folder(&p))) {
        spawn_detached(Command::new("xdg-open").arg(&p))?;
    }
    set_current_dir(&p);
    Ok(format!("ouvert: {}", p.display()))
}

fn ouvrir_terminal(chemin: &str, neovim: bool, fichier: &str) -> Result<String, String> {
    // Un FICHIER donné (dans fichier, ou par erreur dans chemin) : neovim s'ouvre dessus, pas sur le dossier.
    let expand = |c: &str| -> PathBuf {
        let c = c.trim();
        if let Some(rest) = c.strip_prefix("~/") { home().join(rest) }
        else if Path::new(c).is_absolute() { PathBuf::from(c) }
        else { current_dir().join(c) }
    };
    let file = [fichier, chemin]
        .iter()
        .filter(|c| !c.trim().is_empty())
        .map(|c| expand(c))
        .find(|p| p.is_file());
    if let Some(file) = file {
        let dir = file.parent().map(Path::to_path_buf).unwrap_or_else(home);
        if crate::visible::enabled() && crate::visible::ok("Konsole + nvim", crate::visible::terminal(&dir, Some(&crate::visible::nvim_command(Some(&file))))) {
            set_current_dir(&dir);
            return Ok(format!("{} ouvert dans neovim (tapé dans une nouvelle Konsole)", file.display()));
        }
        spawn_detached(Command::new("konsole").arg("--workdir").arg(&dir).args(["-e", "nvim"]).arg(&file))?;
        set_current_dir(&dir);
        return Ok(format!("{} ouvert dans neovim (terminal)", file.display()));
    }
    let p = resolve(chemin)?;
    if crate::visible::enabled() {
        let then = neovim.then(|| crate::visible::nvim_command(None));
        if crate::visible::ok("Konsole", crate::visible::terminal(&p, then.as_deref())) {
            set_current_dir(&p);
            return Ok(format!("terminal ouvert dans {} (commandes tapées){}", p.display(), if neovim { " avec neovim" } else { "" }));
        }
    }
    let mut cmd = Command::new("konsole");
    cmd.arg("--workdir").arg(&p);
    if neovim {
        cmd.args(["-e", "nvim", "."]);
    }
    spawn_detached(&mut cmd)?;
    set_current_dir(&p);
    Ok(format!("terminal ouvert dans {}{}", p.display(), if neovim { " avec neovim (sur le dossier)" } else { "" }))
}

fn ouvrir_url(url: &str) -> Result<String, String> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("seules les adresses http(s) sont autorisées".into());
    }
    // Mode visible : nouvel onglet, adresse (ou simples mots de recherche) tapée dans la barre.
    let mut note = String::new();
    if crate::visible::enabled() {
        let text = crate::visible::search_words(url).unwrap_or_else(|| url.to_string());
        let r = crate::visible::open_in_firefox(&text);
        let err = r.as_ref().err().cloned();
        if crate::visible::ok("barre d'adresse Firefox", r) {
            return Ok(format!("tapé « {text} » dans la barre d'adresse de Firefox"));
        }
        note = format!(" (mode visible impossible : {})", err.unwrap_or_default());
    }
    // Firefox pilotable : nouvel onglet suivi par Synaptic (pour pouvoir lire/cliquer ensuite).
    if let Ok(msg) = crate::browser::open_in_new_tab(url) {
        let msg = msg + &note;
        return Ok(msg);
    }
    spawn_detached(Command::new("xdg-open").arg(url))?;
    Ok(format!("ouvert: {url}{note}"))
}

/// Cherche un fichier .desktop dont le nom ressemble à `nom` et le lance avec gtk-launch.
fn lancer_app(nom: &str) -> Result<String, String> {
    let target = normalize(nom);
    if target.is_empty() {
        return Err("nom vide".into());
    }
    // Un jeu Steam installé : lancé directement (Steam s'ouvre tout seul si besoin).
    if let Some(game) = crate::games::find(nom) {
        return crate::games::launch(&game);
    }
    let dirs = [
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/usr/local/share/applications"),
        home().join(".local/share/applications"),
        home().join(".local/share/flatpak/exports/share/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
    ];
    let mut best: Option<(u8, String, String)> = None; // (score, id, nom affiché)
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            let Some(id) = file.strip_suffix(".desktop") else { continue };
            let content = std::fs::read_to_string(e.path()).unwrap_or_default();
            if content.lines().any(|l| l.trim() == "NoDisplay=true") {
                continue;
            }
            let display = content
                .lines()
                .find_map(|l| l.strip_prefix("Name="))
                .unwrap_or(id)
                .to_string();
            let (n_name, n_id) = (normalize(&display), normalize(id));
            let score = if n_name == target { 4 }
                else if n_id.ends_with(&target) { 3 }
                else if n_name.starts_with(&target) { 2 }
                else if n_name.contains(&target) || n_id.contains(&target) { 1 }
                else { 0 };
            if score > 0 && best.as_ref().map_or(true, |b| score > b.0) {
                best = Some((score, id.to_string(), display));
            }
        }
    }
    let (_, id, display) = best.ok_or_else(|| format!("aucune application '{nom}' trouvée"))?;
    // Mode visible : lancée depuis KRunner, son nom tapé à l'écran.
    if !(crate::visible::enabled() && crate::visible::ok("KRunner", crate::visible::launch_app(&display))) {
        spawn_detached(Command::new("gtk-launch").arg(&id))?;
    }
    // On attend que la fenêtre apparaisse et on la met au premier plan, pour pouvoir taper dedans ensuite.
    let short_id = id.rsplit('.').next().unwrap_or(&id).to_string();
    match crate::windows::wait_and_activate(&[&display, &short_id, nom], 10) {
        Some(w) => Ok(format!("lancé et au premier plan: {w}")),
        None => Ok(format!("lancé: {display} (fenêtre pas encore visible, attends un peu avant de taper)")),
    }
}

// ---------- installation de logiciels ----------

/// Nom de paquet / identifiant Flathub sûr : lettres, chiffres, . _ + -  (jamais d'espace ni de caractère shell).
fn valid_package_name(nom: &str) -> bool {
    let mut chars = nom.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphanumeric())
        && nom.len() <= 100
        && chars.all(|c| c.is_ascii_alphanumeric() || "._+-".contains(c))
}

/// Lance une commande et renvoie sa sortie standard, en l'abandonnant après `secs` secondes.
fn run_with_timeout(cmd: &mut Command, secs: u64) -> Option<String> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = String::new();
        stdout.read_to_string(&mut out).ok();
        out
    });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => {
                child.kill().ok();
                child.wait().ok();
                return None;
            }
        }
    }
    reader.join().ok()
}

fn chercher_paquet(nom: &str) -> Result<String, String> {
    let nom = nom.trim().to_lowercase().replace(' ', "-");
    if !valid_package_name(&nom) {
        return Err(format!("nom de paquet invalide: '{nom}'"));
    }
    let mut report = String::new();

    // dnf : d'abord le paquet qui « fournit » ce nom (vim -> vim-enhanced), puis les noms proches.
    let provides = run_with_timeout(
        Command::new("dnf").args(["-q", "repoquery", "--available", "--latest-limit=1",
            "--qf", "%{name}|%{summary}\n", "--whatprovides", &nom]),
        30,
    );
    let similar = run_with_timeout(
        Command::new("dnf").args(["-q", "repoquery", "--available", "--latest-limit=1",
            "--qf", "%{name}|%{summary}\n", &nom, &format!("{nom}-*")]),
        30,
    );
    let mut dnf_lines: Vec<String> = Vec::new();
    for out in [&provides, &similar].into_iter().flatten() {
        for l in out.lines().filter(|l| l.contains('|')) {
            if !dnf_lines.iter().any(|x| x == l) {
                dnf_lines.push(l.to_string());
            }
        }
    }
    if provides.is_none() && similar.is_none() {
        report += "Dépôts dnf: recherche trop longue\n";
    } else if dnf_lines.is_empty() {
        report += "Dépôts dnf: rien trouvé\n";
    } else {
        dnf_lines.truncate(10);
        report += &format!("Dépôts dnf (nom|description, le plus pertinent en premier):\n{}\n", dnf_lines.join("\n"));
    }

    // Flathub.
    let flat = run_with_timeout(
        Command::new("flatpak").args(["search", "--columns=application,name", &nom]),
        30,
    );
    match flat {
        Some(out) if !out.trim().is_empty() && !out.contains("No matches") => {
            let lines: Vec<&str> = out.lines().filter(|l| !l.is_empty()).take(5).collect();
            report += &format!("Flathub (identifiant, nom):\n{}\n", lines.join("\n"));
        }
        Some(_) => report += "Flathub: rien trouvé\n",
        None => report += "Flathub: recherche trop longue\n",
    }

    // Déjà installé ?
    let installed_rpm = Command::new("rpm").args(["-qa", "--qf", "%{NAME}\n"]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines()
            .filter(|l| *l == nom || l.starts_with(&format!("{nom}-")))
            .map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    let installed_flat = Command::new("flatpak").args(["list", "--app", "--columns=application"]).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).lines()
            .filter(|l| l.to_lowercase().contains(&nom))
            .map(String::from).collect::<Vec<_>>())
        .unwrap_or_default();
    let installed: Vec<String> = installed_rpm.into_iter().chain(installed_flat).collect();
    report += &if installed.is_empty() {
        "Déjà installé: non".to_string()
    } else {
        format!("Déjà installé: {}", installed.join(", "))
    };
    Ok(report)
}

fn installer_paquet(source: &str, nom: &str) -> Result<String, String> {
    let nom = nom.trim();
    if !valid_package_name(nom) {
        return Err(format!("nom de paquet invalide: '{nom}'"));
    }
    // Pas de « -y » : l'utilisateur voit la commande, tape son mot de passe et confirme lui-même.
    let args: Vec<&str> = match source {
        "dnf" => vec!["sudo", "dnf", "install", nom],
        "flatpak" => vec!["flatpak", "install", "flathub", nom],
        other => return Err(format!("source inconnue: {other}")),
    };
    let mut cmd = Command::new("konsole");
    cmd.arg("--hold").arg("-e").args(&args);
    spawn_detached(&mut cmd)?;
    Ok(format!(
        "Konsole ouvert avec « {} ». L'utilisateur doit confirmer dans le terminal (mot de passe et/ou o/N).",
        args.join(" ")
    ))
}
