"""The sites PPPSLLC SFX searches. Add a Site here to get a new button."""

from dataclasses import dataclass
from enum import Enum
from urllib.parse import quote


class Access(Enum):
    """Friction before you can grab a sound. Results are grouped easiest-first by this."""

    OPEN = "no login needed"
    FREE = "free account to download"
    PAID = "paid subscription"


@dataclass(frozen=True)
class Site:
    name: str
    # Search URL with a {q} placeholder for the url-encoded query.
    url_template: str
    access: Access

    def url(self, query: str) -> str:
        return self.url_template.format(q=quote(query, safe=""))


# Keep each site inside its Access group, easiest group first.
SITES = [
    Site("Pixabay", "https://pixabay.com/sound-effects/search/{q}/", Access.OPEN),
    Site("BBC Sound Effects", "https://sound-effects.bbcrewind.co.uk/search?q={q}", Access.OPEN),
    Site("MyInstants", "https://www.myinstants.com/search/?name={q}", Access.OPEN),
    Site("YouTube", "https://www.youtube.com/results?search_query={q}+sound+effect", Access.OPEN),
    Site("Freesound", "https://freesound.org/search/?q={q}", Access.FREE),
    Site("Zapsplat", "https://www.zapsplat.com/?s={q}", Access.FREE),
    Site("Soundsnap", "https://www.soundsnap.com/search/audio/{q}/score", Access.PAID),
    Site(
        "Epidemic Sound",
        "https://www.epidemicsound.com/sound-effects/search/?term={q}",
        Access.PAID,
    ),
    Site("Splice", "https://splice.com/sounds/search?q={q}", Access.PAID),
]
