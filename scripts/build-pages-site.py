#!/usr/bin/env python3
"""Assemble the static QuotaBar product landing page into the GitHub Pages output directory.

Preserves an existing updates.json in the output directory so the landing page
and update feed publish cleanly together under https://jacehwang.github.io/QuotaBar/.
"""

import argparse
import json
import pathlib
import re
import shutil
import sys
from html.parser import HTMLParser

REPO_ROOT = pathlib.Path(__file__).resolve().parents[1]
SITE_SOURCE_DIR = REPO_ROOT / 'site'
DOCS_IMAGES_DIR = REPO_ROOT / 'docs' / 'images'

CURATED_SCREENSHOTS = (
    'macos-floating-zh.png',
    'macos-floating-en.png',
    'macos-menubar-zh.png',
    'macos-menubar-en.png',
    'macos-details-zh.png',
    'macos-details-en.png',
    'reminders-macos-zh.png',
    'reminders-macos-en.png',
    'messages-macos-unified-zh.png',
    'messages-macos-unified-en.png',
    'display-windows-zh.png',
    'display-windows-en.png',
    'updates-windows-zh.png',
    'updates-windows-en.png',
)

LOCAL_URL_ATTRS = frozenset({
    'href',
    'src',
    'data-src-zh',
    'data-src-en',
    'data-icon-light',
    'data-icon-dark',
})


class AssetLinkCollector(HTMLParser):
    def __init__(self):
        super().__init__()
        self.refs = []

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if name in LOCAL_URL_ATTRS and value is not None:
                self.refs.append((tag, name, value.strip()))


def is_external_or_fragment(url):
    return (
        not url
        or url.startswith('#')
        or url.startswith('https://')
        or url.startswith('http://')
        or url.startswith('mailto:')
        or url.startswith('data:')
    )


def build_site(output_dir, site_dir=SITE_SOURCE_DIR, images_dir=DOCS_IMAGES_DIR, require_feed=False):
    output_dir = pathlib.Path(output_dir).resolve()
    site_dir = pathlib.Path(site_dir).resolve()
    images_dir = pathlib.Path(images_dir).resolve()

    if not (site_dir / 'index.html').is_file():
        raise FileNotFoundError(f'Missing static site entrypoint: {site_dir / "index.html"}')

    output_dir.mkdir(parents=True, exist_ok=True)

    # Clean previous static output entries while strictly preserving updates.json.
    for entry in list(output_dir.iterdir()):
        if entry.name == 'updates.json':
            continue
        if entry.is_dir():
            shutil.rmtree(entry)
        else:
            entry.unlink()

    # Copy static site tree.
    for source in sorted(site_dir.rglob('*')):
        rel = source.relative_to(site_dir)
        if rel.name == '.DS_Store':
            continue
        dest = output_dir / rel
        if source.is_dir():
            dest.mkdir(parents=True, exist_ok=True)
        else:
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(source, dest)

    # Copy curated bilingual screenshots from docs/images as single source of truth.
    screenshots_dest = output_dir / 'assets' / 'img' / 'screenshots'
    screenshots_dest.mkdir(parents=True, exist_ok=True)
    for filename in CURATED_SCREENSHOTS:
        src = images_dir / filename
        if not src.is_file():
            raise FileNotFoundError(f'Missing curated screenshot asset: {src}')
        shutil.copy2(src, screenshots_dest / filename)

    # Disable Jekyll processing on GitHub Pages.
    (output_dir / '.nojekyll').write_text('', encoding='utf-8')

    validate_output(output_dir, require_feed=require_feed)
    return output_dir


def validate_output(output_dir, require_feed=False):
    output_dir = pathlib.Path(output_dir).resolve()
    index_path = output_dir / 'index.html'
    if not index_path.is_file():
        raise ValueError('Built site is missing index.html')
    if not (output_dir / '.nojekyll').is_file():
        raise ValueError('Built site is missing .nojekyll')

    html = index_path.read_text(encoding='utf-8')
    collector = AssetLinkCollector()
    collector.feed(html)

    for tag, attr, url in collector.refs:
        if is_external_or_fragment(url):
            continue
        if url.startswith('/'):
            raise ValueError(
                f'Root-relative URL "{url}" on <{tag} {attr}> breaks GitHub Pages /QuotaBar/ subpath hosting'
            )
        clean_path = url.split('#', 1)[0].split('?', 1)[0]
        if clean_path in ('updates.json', './updates.json') and not require_feed:
            continue
        target = (output_dir / clean_path).resolve()
        try:
            target.relative_to(output_dir)
        except ValueError as exc:
            raise ValueError(f'Asset path escapes output directory: {url}') from exc
        if not target.is_file():
            raise FileNotFoundError(f'Missing referenced local asset "{url}" ({target})')

    # Ensure CSS contains no root-relative url(/...) references.
    for css_path in output_dir.rglob('*.css'):
        css = css_path.read_text(encoding='utf-8')
        for match in re.finditer(r'url\(\s*["\']?([^"\')]+)["\']?\s*\)', css):
            raw_url = match.group(1).strip()
            if not is_external_or_fragment(raw_url) and raw_url.startswith('/'):
                raise ValueError(f'Root-relative CSS url("{raw_url}") in {css_path.name}')

    # Ensure JS fetches updates.json relatively and contains no root-relative /assets/ paths.
    for js_path in output_dir.rglob('*.js'):
        js = js_path.read_text(encoding='utf-8')
        if re.search(r'["\']/(?:assets|updates\.json|QuotaBar/)', js):
            raise ValueError(f'Root-relative asset or feed path found in {js_path.name}')

    if require_feed:
        feed_path = output_dir / 'updates.json'
        if not feed_path.is_file():
            raise FileNotFoundError('Required updates.json is missing from Pages output directory')
        feed = json.loads(feed_path.read_text(encoding='utf-8'))
        if feed.get('schemaVersion') != 1 or not isinstance(feed.get('stable'), dict):
            raise ValueError('updates.json does not match expected schemaVersion=1 structure')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        '--output',
        type=pathlib.Path,
        default=REPO_ROOT / '.dist' / 'update-site',
        help='Target Pages artifact directory (default: .dist/update-site)',
    )
    parser.add_argument(
        '--require-feed',
        action='store_true',
        help='Fail if updates.json is missing or invalid in the output directory',
    )
    args = parser.parse_args()
    out = build_site(args.output, require_feed=args.require_feed)
    print(f'Assembled QuotaBar Pages site in {out}')


if __name__ == '__main__':
    try:
        main()
    except Exception as error:
        print(f'build-pages-site error: {error}', file=sys.stderr)
        sys.exit(1)
