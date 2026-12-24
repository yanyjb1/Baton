# Language-neutral event constructors. They only shape the envelope; label/text come from the caller.


def ev_phase(label: str, text: str) -> dict:
    return {"kind": "phase", "label": label, "text": text, "visible_to": ["all"]}


def ev_public(sender: str, text: str) -> dict:
    return {"kind": "public", "from": sender, "text": text, "visible_to": ["all"]}


def ev_whisper(sender: str, to: str, text: str, visible_to=None) -> dict:
    vis = visible_to if visible_to is not None else [sender, to]
    return {
        "kind": "whisper",
        "from": sender,
        "to": to,
        "text": text,
        "visible_to": vis,
    }


def ev_broadcast(label: str, text: str) -> dict:
    return {"kind": "broadcast", "label": label, "text": text, "visible_to": ["all"]}


def ev_settlement(label: str, text: str, deaths=None) -> dict:
    return {
        "kind": "settlement",
        "label": label,
        "text": text,
        "deaths": deaths or [],
        "visible_to": ["all"],
    }


def ev_ending(label: str, text: str) -> dict:
    return {"kind": "ending", "label": label, "text": text, "visible_to": ["all"]}
