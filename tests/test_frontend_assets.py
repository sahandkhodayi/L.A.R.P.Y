"""Static and syntax checks for the desktop and web frontends."""

from __future__ import annotations

import re
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
DESKTOP_ASSETS = ROOT / "src" / "larpy" / "ui" / "desktop" / "assets"
WEB_INDEX = ROOT / "index.html"


def _extract_module_script(html: str) -> str:
    scripts = re.findall(r'<script type="module">(.*?)</script>', html, re.S)
    assert len(scripts) == 1
    return scripts[0]


def test_desktop_assets_have_no_remote_urls_and_icons_module_exists() -> None:
    for name in (
        "index.html",
        "styles.css",
        "app.js",
        "markdown.js",
        "icons.js",
    ):
        path = DESKTOP_ASSETS / name
        assert path.is_file(), name
        text = path.read_text(encoding="utf-8")
        assert "http://" not in text
        assert "https://" not in text


def test_desktop_app_js_ids_and_icons_resolve_in_html() -> None:
    html = (DESKTOP_ASSETS / "index.html").read_text(encoding="utf-8")
    app_js = (DESKTOP_ASSETS / "app.js").read_text(encoding="utf-8")
    icons_js = (DESKTOP_ASSETS / "icons.js").read_text(encoding="utf-8")
    html_ids = set(re.findall(r'id="([^"]+)"', html))
    # btn-reader is the legacy sidebar entry point; the workspace uses data-nav="reader".
    required_ids = set(re.findall(r'\$\("([^"]+)"\)', app_js)) - {"btn-reader"}
    missing = sorted(required_ids - html_ids)
    assert not missing, f"app.js references missing desktop element ids: {missing}"
    icon_names = set(re.findall(r"^\s{2}([A-Za-z0-9_]+):\s*[\"']<", icons_js, re.M))
    used_icons = set(re.findall(r'data-icon="([^"]+)"', html))
    unknown_icons = sorted(used_icons - icon_names)
    assert not unknown_icons, f"index.html uses unknown icons: {unknown_icons}"
    assert len(re.findall(r'id="([^"]+)"', html)) == len(html_ids), "index.html has duplicate ids"


def test_web_index_references_existing_local_assets_and_mobile_primitives() -> None:
    html = WEB_INDEX.read_text(encoding="utf-8")
    assert 'name="viewport"' in html
    assert "viewport-fit=cover" in html
    assert "env(safe-area-inset-bottom)" in html
    assert "env(safe-area-inset-top)" in html
    assert "Content-Security-Policy" in html
    assert "sessionStorage" in html
    assert "X-API-Key" in html
    assert "Test connection" in html
    assert "Render cold start" in html
    assert "Reader runs locally" in html
    assert "tokenrouter.io" not in html

    for attribute, value in re.findall(r'(src|href)="([^"]+)"', html):
        if value.startswith(("data:", "#")):
            continue
        assert not value.startswith(("http://", "https://", "//")), value
        assert (ROOT / value).is_file(), f"missing web asset referenced by {attribute}: {value}"


def test_frontend_javascript_syntax(tmp_path: Path) -> None:
    node = shutil.which("node")
    if node is None:
        pytest.skip("node is not installed")
    for src in sorted(DESKTOP_ASSETS.glob("*.js")):
        target = tmp_path / f"{src.name}.mjs"
        target.write_text(src.read_text(encoding="utf-8"), encoding="utf-8")
        result = subprocess.run([node, "--check", str(target)], capture_output=True, text=True)
        assert result.returncode == 0, f"{src.name}: {result.stderr}"
    web_script = tmp_path / "web-index.mjs"
    web_script.write_text(
        _extract_module_script(WEB_INDEX.read_text(encoding="utf-8")), encoding="utf-8"
    )
    result = subprocess.run([node, "--check", str(web_script)], capture_output=True, text=True)
    assert result.returncode == 0, result.stderr


def test_web_sse_parser_handles_crlf_multiline_and_done() -> None:
    html = WEB_INDEX.read_text(encoding="utf-8")
    assert "parseSSEBlock" in html
    assert "\\r?\\n\\r?\\n" in html
    assert 'data === "[DONE]"' in html
    assert "j.error" not in html or "payload.error" in html
    assert "streamedAnswer" not in html
    assert "controller.abort" in html
    assert "clearTimeout(ui.coldTimer)" in html
