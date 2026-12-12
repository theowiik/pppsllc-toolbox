from fastapi.testclient import TestClient

from pppsllc_sfx.app import app
from pppsllc_sfx.sites import SITES, Access, Site

client = TestClient(app)


def test_index():
    response = client.get("/")
    assert response.status_code == 200
    assert "PPPSLLC SFX" in response.text


def test_search_links_every_site():
    response = client.get("/", params={"q": "door slam"})
    assert response.status_code == 200
    for site in SITES:
        assert site.name in response.text
    assert "door%20slam" in response.text


def test_site_url_encodes_query():
    site = Site("x", "https://example.com/?q={q}", Access.OPEN)
    assert site.url("a b/c") == "https://example.com/?q=a%20b%2Fc"


def test_healthz():
    assert client.get("/healthz").json() == {"ok": True}
