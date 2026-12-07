// Garde-fous appliqués par le CODE (pas seulement demandés à l'IA) :
// un clic sur « Envoyer », « Payer », « Supprimer »… est bloqué tant que l'utilisateur
// n'a pas répondu « oui » à voix haute (ou par écrit) à la question de confirmation.
use std::sync::Mutex;

/// Action en attente de confirmation (libellé de l'élément).
static PENDING: Mutex<Option<String>> = Mutex::new(None);
/// Action confirmée par l'utilisateur, utilisable une seule fois.
static CONFIRMED: Mutex<Option<String>> = Mutex::new(None);

const SENSITIVE: &[&str] = &[
    "envoyer", "envoi", "publier", "poster", "tweeter", "repondre a tous", "acheter", "achat", "payer", "paiement",
    "commander", "valider la commande", "passer la commande", "regler", "supprimer", "effacer", "vider la corbeille",
    "desinstaller", "s abonner", "sabonner", "abonnement", "se desabonner", "confirmer", "transferer", "virement",
    "ecraser", "remplacer", "formater", "signer", "accepter et payer",
    "send", "post", "publish", "buy", "purchase", "pay", "checkout", "place order", "order now", "delete", "remove",
    "subscribe", "unsubscribe", "confirm", "transfer", "submit", "overwrite",
];

/// Minuscules sans accents, ponctuation -> espaces (garde les frontières de mots).
fn simplify(s: &str) -> String {
    let n: String = s
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect();
    format!(" {} ", n.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn is_sensitive(label: &str) -> bool {
    let l = simplify(label);
    SENSITIVE.iter().any(|w| l.contains(&format!(" {w} ")))
}

/// À appeler avant une action. Ok si elle est sans risque ou déjà confirmée.
pub fn check(label: &str) -> Result<(), String> {
    if !is_sensitive(label) {
        return Ok(());
    }
    let mut confirmed = CONFIRMED.lock().unwrap();
    if confirmed.as_deref() == Some(label) {
        *confirmed = None; // une confirmation = une seule action
        return Ok(());
    }
    *PENDING.lock().unwrap() = Some(label.to_string());
    crate::status::push("info", &format!("Confirmation demandée : « {label} »"), None, true);
    Err(format!(
        "CONFIRMATION REQUISE : « {label} » est une action sensible. Demande à l'utilisateur, en une phrase, \
         s'il confirme. Si sa prochaine réponse est oui, refais exactement le même appel."
    ))
}

/// À appeler à chaque nouvelle phrase de l'utilisateur.
pub fn on_user_message(text: &str) {
    let Some(label) = PENDING.lock().unwrap().take() else { return };
    let t = simplify(text);
    let yes = [" oui ", " ouais ", " vas y ", " confirme ", " je confirme ", " ok ", " d accord ", " go ", " yes "]
        .iter()
        .any(|w| t.contains(w));
    let no = [" non ", " annule ", " stop ", " surtout pas "].iter().any(|w| t.contains(w));
    if yes && !no {
        *CONFIRMED.lock().unwrap() = Some(label);
    }
}
