#!/usr/bin/env python3
"""Unit tests for the QuotaBar static product landing page assembly and Pages integration."""

import importlib.util
import json
import pathlib
import re
import tempfile
import unittest
from html.parser import HTMLParser

REPO_ROOT = pathlib.Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    'build_pages_site',
    pathlib.Path(__file__).with_name('build-pages-site.py'),
)
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class I18nKeyCollector(HTMLParser):
    def __init__(self):
        super().__init__()
        self.keys = set()

    def handle_starttag(self, tag, attrs):
        for name, value in attrs:
            if name in ('data-i18n', 'data-i18n-aria', 'data-i18n-title', 'data-i18n-alt') and value:
                self.keys.add(value.strip())


def extract_locale_keys(js_source, locale_name):
    marker = f"'{locale_name}': {{" if '-' in locale_name else f'{locale_name}: {{'
    start = js_source.index(marker) + len(marker)
    depth = 1
    pos = start
    while pos < len(js_source) and depth > 0:
        ch = js_source[pos]
        if ch == '{':
            depth += 1
        elif ch == '}':
            depth -= 1
        pos += 1
    block = js_source[start:pos - 1]
    return set(re.findall(r'^\s+([a-zA-Z0-9_]+)\s*:', block, flags=re.MULTILINE))


class PagesSiteTests(unittest.TestCase):
    def test_build_preserves_existing_updates_json_bytes_verbatim(self):
        sample_feed = {
            'schemaVersion': 1,
            'stable': {
                'macos-arm64': {
                    'version': '1.7.0',
                    'minOS': '14.0',
                    'downloadURL': 'https://github.com/JaceHwang/QuotaBar/releases/download/v1.7.0/codex-quota-v1.7.0-macos-arm64.dmg',
                    'releaseNotesURL': 'https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0',
                    'publishedAt': '2026-11-16T13:27:25Z',
                },
                'windows-x64': {
                    'version': '1.7.0',
                    'minOS': '10.0.22000',
                    'downloadURL': 'https://github.com/JaceHwang/QuotaBar/releases/download/v1.7.0/QuotaBar-1.7.0-windows-x64.zip',
                    'releaseNotesURL': 'https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0',
                    'publishedAt': '2026-11-16T13:27:25Z',
                },
            },
            'beta': {},
        }
        expected_bytes = (json.dumps(sample_feed, indent=2) + '\n').encode('utf-8')
        with tempfile.TemporaryDirectory() as tmp:
            out = pathlib.Path(tmp) / 'update-site'
            out.mkdir(parents=True)
            feed_file = out / 'updates.json'
            feed_file.write_bytes(expected_bytes)
            stale_file = out / 'stale-old-page.html'
            stale_file.write_text('stale', encoding='utf-8')

            MODULE.build_site(out, require_feed=True)

            self.assertEqual(feed_file.read_bytes(), expected_bytes)
            self.assertFalse(stale_file.exists())
            self.assertTrue((out / 'index.html').is_file())
            self.assertTrue((out / '.nojekyll').is_file())
            self.assertTrue((out / 'assets' / 'css' / 'styles.css').is_file())
            self.assertTrue((out / 'assets' / 'js' / 'main.js').is_file())
            self.assertTrue((out / 'assets' / 'img' / 'icon-light.png').is_file())
            self.assertTrue((out / 'assets' / 'img' / 'icon-dark.png').is_file())
            for shot in MODULE.CURATED_SCREENSHOTS:
                self.assertTrue((out / 'assets' / 'img' / 'screenshots' / shot).is_file(), shot)

    def test_require_feed_fails_when_updates_json_is_missing_or_invalid(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = pathlib.Path(tmp) / 'site-no-feed'
            with self.assertRaises(FileNotFoundError):
                MODULE.build_site(out, require_feed=True)

            (out / 'updates.json').write_text('{"schemaVersion": 99}', encoding='utf-8')
            with self.assertRaises(ValueError):
                MODULE.validate_output(out, require_feed=True)

    def test_root_relative_url_in_html_is_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = pathlib.Path(tmp) / 'bad-site'
            out.mkdir()
            (out / '.nojekyll').write_text('', encoding='utf-8')
            (out / 'index.html').write_text(
                '<!doctype html><link rel="stylesheet" href="/assets/css/styles.css">',
                encoding='utf-8',
            )
            with self.assertRaises(ValueError):
                MODULE.validate_output(out, require_feed=False)

    def test_bilingual_i18n_keys_cover_all_html_bindings(self):
        html = (REPO_ROOT / 'site' / 'index.html').read_text(encoding='utf-8')
        js = (REPO_ROOT / 'site' / 'assets' / 'js' / 'main.js').read_text(encoding='utf-8')

        collector = I18nKeyCollector()
        collector.feed(html)
        zh_keys = extract_locale_keys(js, 'zh-CN')
        en_keys = extract_locale_keys(js, 'en')

        self.assertEqual(zh_keys, en_keys, 'zh-CN and en dictionaries must have identical key sets')
        missing_in_zh = collector.keys - zh_keys
        missing_in_en = collector.keys - en_keys
        self.assertEqual(missing_in_zh, set(), f'Missing zh-CN keys: {missing_in_zh}')
        self.assertEqual(missing_in_en, set(), f'Missing en keys: {missing_in_en}')

    def test_html_contains_relative_paths_and_static_fallback_release_links(self):
        html = (REPO_ROOT / 'site' / 'index.html').read_text(encoding='utf-8')
        self.assertIn('https://github.com/JaceHwang/QuotaBar/releases/latest', html)
        self.assertIn('codex-quota-v1.7.0-macos-arm64.dmg', html)
        self.assertIn('QuotaBar-1.7.0-windows-x64.zip', html)
        self.assertIn('href="./updates.json"', html)
        self.assertIn('href="./assets/css/styles.css"', html)
        self.assertIn('src="./assets/js/main.js"', html)

    def test_update_feed_workflow_preserves_feed_and_builds_landing_page(self):
        workflow = (REPO_ROOT / '.github' / 'workflows' / 'update-feed.yml').read_text(encoding='utf-8')
        self.assertIn('workflow_dispatch:', workflow)
        self.assertIn('workflows: [Publish release platform]', workflow)
        self.assertIn('site/**', workflow)
        self.assertIn("vars.QUOTABAR_UPDATE_FEED_ENABLED == 'true'", workflow)
        self.assertIn('ref: ${{ github.event.repository.default_branch }}', workflow)
        self.assertIn('python3 scripts/test-update-feed.py', workflow)
        self.assertIn('python3 scripts/test-pages-site.py', workflow)
        self.assertIn('python3 scripts/generate-update-feed.py --output .dist/update-site/updates.json', workflow)
        self.assertIn('python3 scripts/build-pages-site.py --output .dist/update-site --require-feed', workflow)
        self.assertIn('path: .dist/update-site', workflow)


if __name__ == '__main__':
    unittest.main()
