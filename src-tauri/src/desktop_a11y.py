# Lecture / action sur les applications du bureau via l'accessibilité (AT-SPI).
# Appelé par desktop.rs :  python3 -I -c <ce script> <commande> [arguments...]
#
#   read  <pid>              -> liste numérotée des éléments de la fenêtre de ce processus
#   click <n>                -> active l'élément n (bouton, menu, case…)
#   focus <n>                -> place le curseur clavier dans l'élément n (champ de texte)
#
# Les éléments numérotés sont mémorisés (chemin dans l'arbre) dans un fichier cache,
# comme window.__synaptic pour les pages web.
import json
import os
import sys

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi  # noqa: E402

CACHE = os.path.join(os.environ.get("XDG_RUNTIME_DIR", "/tmp"), "synaptic-a11y.json")

INTERACTIVE = {
    "push button", "button", "toggle button", "check box", "radio button", "menu item",
    "check menu item", "radio menu item", "menu", "combo box", "text", "entry", "password text",
    "link", "page tab", "list item", "tree item", "table cell", "spin button", "slider",
    "push button menu", "terminal", "document text", "editbar",
}
EDITABLE = {"text", "entry", "password text", "document text", "terminal", "spin button", "combo box"}
LABELS = {"label", "static", "heading", "paragraph", "status bar"}
MAX_ITEMS = 120


def S(obj, state):
    try:
        return obj.get_state_set().contains(state)
    except Exception:
        return False


def find_app(pid):
    desktop = Atspi.get_desktop(0)
    for i in range(desktop.get_child_count()):
        app = desktop.get_child_at_index(i)
        try:
            if app is not None and app.get_process_id() == pid:
                return app
        except Exception:
            pass
    return None


def text_of(obj, limit=300):
    try:
        t = obj.get_text_iface()
        if t is None:
            return ""
        n = t.get_character_count()
        return t.get_text(0, min(n, limit)).replace("\n", " ⏎ ").strip()
    except Exception:
        return ""


def walk(obj, path, out, labels, depth=0):
    if len(out) >= MAX_ITEMS or depth > 40:
        return
    try:
        role = obj.get_role_name()
        name = (obj.get_name() or "").strip()
    except Exception:
        return
    if depth > 0 and not S(obj, Atspi.StateType.SHOWING):
        return
    if role in INTERACTIVE and S(obj, Atspi.StateType.ENABLED) is not False:
        label = name or (obj.get_description() or "").strip()
        extra = ""
        if role in EDITABLE:
            content = text_of(obj)
            extra = f" contenu=« {content[:200]} »" if content else " (vide)"
        if label or role in EDITABLE:
            out.append((path, f"{role}: {label[:80]}{extra}"))
    elif role in LABELS and name and len(labels) < 40:
        labels.append(name[:120])
    try:
        count = obj.get_child_count()
    except Exception:
        return
    # Les menus fermés ont des centaines d'entrées invisibles : on ne descend que si c'est affiché.
    for i in range(min(count, 400)):
        child = obj.get_child_at_index(i)
        if child is not None:
            walk(child, path + [i], out, labels, depth + 1)


def resolve(n):
    with open(CACHE) as f:
        cache = json.load(f)
    items = cache["items"]
    if not 1 <= n <= len(items):
        raise SystemExit(f"ERREUR: élément {n} inconnu, relis la fenêtre avec app_lire")
    app = find_app(cache["pid"])
    if app is None:
        raise SystemExit("ERREUR: l'application n'est plus ouverte")
    obj = app
    for i in items[n - 1]["path"]:
        obj = obj.get_child_at_index(i)
        if obj is None:
            raise SystemExit("ERREUR: la fenêtre a changé, relis-la avec app_lire")
    return obj, items[n - 1]["label"]


def cmd_read(pid):
    app = find_app(pid)
    if app is None:
        print("ERREUR: cette application n'expose pas son interface (accessibilité). "
              "Elle a peut-être été ouverte avant Synaptic : ferme-la et rouvre-la.")
        return
    # Seulement la fenêtre active de l'application (sinon toutes ses fenêtres).
    frames = [app.get_child_at_index(i) for i in range(app.get_child_count())]
    frames = [f for f in frames if f is not None]
    active = [i for i, f in enumerate(frames) if S(f, Atspi.StateType.ACTIVE)] or list(range(len(frames)))
    out, labels = [], []
    title = ""
    for i in active:
        title = title or (frames[i].get_name() or "")
        walk(frames[i], [i], out, labels, depth=1)
    with open(CACHE, "w") as f:
        json.dump({"pid": pid, "items": [{"path": p, "label": l} for p, l in out]}, f)
    lines = [f"[{k + 1}] {label}" for k, (_, label) in enumerate(out)]
    print(f"Fenêtre: {title}\nÉléments (numéro, type, nom):\n" + "\n".join(lines))
    if labels:
        print("\nTextes affichés:\n" + "\n".join(labels))


def cmd_click(n):
    obj, label = resolve(n)
    action = obj.get_action_iface()
    if action is not None and action.get_n_actions() > 0:
        names = [action.get_action_name(i).lower() for i in range(action.get_n_actions())]
        idx = next((i for i, a in enumerate(names) if a in ("press", "click", "activate", "toggle", "jump")), 0)
        action.do_action(idx)
        print(f"activé: {label}")
        return
    comp = obj.get_component_iface()
    if comp is not None and comp.grab_focus():
        print(f"sélectionné: {label}")
        return
    print(f"ERREUR: impossible d'activer « {label} »")


def cmd_focus(n):
    obj, label = resolve(n)
    # 1. Action Qt « SetFocus » (les éditeurs KDE refusent souvent grab_focus).
    action = obj.get_action_iface()
    if action is not None:
        for i in range(action.get_n_actions()):
            if action.get_action_name(i).lower().replace(" ", "") in ("setfocus", "focus"):
                if action.do_action(i):
                    print(f"curseur dans: {label}")
                    return
    # 2. Méthode générique.
    comp = obj.get_component_iface()
    try:
        if comp is not None and comp.grab_focus():
            print(f"curseur dans: {label}")
            return
    except Exception:
        pass
    # 3. Le curseur y est peut-être déjà (ex: éditeur qui vient de s'ouvrir).
    if S(obj, Atspi.StateType.FOCUSED):
        print(f"curseur déjà dans: {label}")
        return
    print(f"ERREUR: impossible de placer le curseur dans « {label} »")


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    try:
        if cmd == "read":
            cmd_read(int(sys.argv[2]))
        elif cmd == "click":
            cmd_click(int(sys.argv[2]))
        elif cmd == "focus":
            cmd_focus(int(sys.argv[2]))
        else:
            print("ERREUR: commande inconnue")
    except SystemExit as e:
        print(e)
    except Exception as e:  # noqa: BLE001
        print(f"ERREUR: {e}")


main()
