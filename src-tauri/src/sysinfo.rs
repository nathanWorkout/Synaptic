// Infos sur le PC (heure, batterie, mémoire, disque, réseau…), lues localement : rien n'est envoyé
// ailleurs que dans la réponse à l'IA, et c'est en lecture seule.
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd)
        .args(args)
        .env("LC_ALL", "fr_FR.UTF-8")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// « mardi 8 décembre 2026, 10:02 (fuseau CET) »
pub fn now() -> String {
    run("date", &["+%A %-d %B %Y, %H:%M (fuseau %Z)"])
}

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default().trim().to_string()
}

fn battery() -> Option<String> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
    for entry in dir.flatten() {
        let p = entry.path();
        if read(&format!("{}/type", p.display())) == "Battery" {
            let cap = read(&format!("{}/capacity", p.display()));
            let status = match read(&format!("{}/status", p.display())).as_str() {
                "Charging" => "en charge",
                "Discharging" => "sur batterie",
                "Full" => "pleine",
                "Not charging" => "branchée, ne charge pas",
                other => return Some(format!("{cap} % ({other})")),
            };
            return Some(format!("{cap} %, {status}"));
        }
    }
    None
}

fn memory() -> String {
    let info = read("/proc/meminfo");
    let get = |k: &str| -> f64 {
        info.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0) / 1_048_576.0
    };
    let (total, free) = (get("MemTotal:"), get("MemAvailable:"));
    format!("{:.1} Go utilisés sur {:.1} Go ({:.1} Go libres)", total - free, total, free)
}

fn uptime() -> String {
    let secs: f64 = read("/proc/uptime").split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    let (h, m) = ((secs / 3600.0) as u64, ((secs % 3600.0) / 60.0) as u64);
    if h >= 24 { format!("{} j {} h", h / 24, h % 24) } else { format!("{h} h {m} min") }
}

pub fn report() -> String {
    let os = read("/etc/os-release")
        .lines()
        .find_map(|l| l.strip_prefix("PRETTY_NAME=").map(|v| v.trim_matches('"').to_string()))
        .unwrap_or_default();
    let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let load = read("/proc/loadavg").split_whitespace().next().unwrap_or("?").to_string();
    let disk = run("df", &["-h", "--output=used,size,avail,pcent", &crate::tools::home().to_string_lossy()]);
    let disk = disk.lines().nth(1).map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        format!("{} utilisés sur {} ({} libres, {})", f[0], f[1], f[2], f[3])
    }).unwrap_or_default();
    let net = run("nmcli", &["-t", "-f", "NAME,TYPE", "connection", "show", "--active"])
        .lines()
        .filter(|l| !l.ends_with(":loopback") && !l.contains("bridge"))
        .map(|l| l.replace(":802-11-wireless", " (wifi)").replace(":802-3-ethernet", " (câble)"))
        .collect::<Vec<_>>()
        .join(", ");
    let volume = run("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]);
    let volume = volume
        .split_whitespace()
        .nth(1)
        .and_then(|v| v.parse::<f64>().ok())
        .map(|v| format!("{:.0} %{}", v * 100.0, if volume.contains("MUTED") { " (coupé)" } else { "" }))
        .unwrap_or_else(|| "?".into());

    let mut lines = vec![
        format!("Date et heure : {}", now()),
        format!("Système : {os}, noyau {}, ordinateur « {} »", run("uname", &["-r"]), read("/etc/hostname")),
        format!("Allumé depuis : {}", uptime()),
        format!("Processeur : {cores} cœurs, charge {load}"),
        format!("Mémoire : {}", memory()),
        format!("Disque (dossier perso) : {disk}"),
        format!("Réseau : {}", if net.is_empty() { "aucune connexion".into() } else { net }),
        format!("Volume du son : {volume}"),
    ];
    if let Some(b) = battery() {
        lines.insert(3, format!("Batterie : {b}"));
    }
    lines.join("\n")
}
