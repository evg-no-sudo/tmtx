import io
import runpy
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

mod = runpy.run_path(str(Path(__file__).parent / 'arch/releases'))
latest, download, filename = (mod[k] for k in ('latest', 'download', 'filename'))


def release(version, beta=False):
    return dict(tag_name='v'+version, draft=False, prerelease=beta,
                assets=[dict(name=filename(version)+suffix, size=128, state='uploaded')
                        for suffix in ('', '.sig')])


class TestReleases(unittest.TestCase):
    def test_numeric(self):
        items = [release('1.0.0-10'), release('1.0.0-9'), release('2.0.0-1', True)]
        self.assertEqual(latest(items, '1.0.0-8', False), '1.0.0-10 128')
        self.assertEqual(latest(items, '1.0.0-8', True), '2.0.0-1 128')
        self.assertEqual(latest(items, '2.0.0-1', True), 'current')

    def test_invalid(self):
        v = '1.0.0-9'
        for change in (dict(draft=True), dict(assets=[]), dict(assets=release(v)['assets'][:1]),
                       dict(tag_name='v1.0.0-9/other'), dict(tag_name='v1.0.0-09')):
            self.assertEqual(latest([release(v) | change], '1.0.0-5', True), 'current')
        item = release(v)
        item['assets'][0]['size'] = 300 * 1024 * 1024
        self.assertEqual(latest([item], '1.0.0-5', True), 'current')

    def test_redirect(self):
        for url in ('http://github.com/x', 'https://github.com.invalid/x', 'https://a@github.com/x'):
            with self.assertRaises(ValueError):
                mod['Redirects']().redirect_request(None, None, 302, '', {}, url)


if __name__ == '__main__' and len(sys.argv) == 1:
    unittest.main()
elif __name__ == '__main__':
    # Real asset bytes, only HTTPS is substituted.
    asset = Path(sys.argv[1])
    version = asset.name[5:-len('-x86_64.pkg.tar.zst')]
    prefix = f'https://github.com/evg-no-sudo/tmtx/releases/download/v{version}/{asset.name}'
    def fetch(url):
        assert url in (prefix, prefix + '.sig')
        return open(str(asset) + url[len(prefix):], 'rb')
    with patch.dict(download.__globals__, fetch=fetch):
        download(version, asset.stat().st_size)
