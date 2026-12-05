import contextlib
import io
import os
import unittest
from unittest import mock

import update_espeak


def request_for(url: str):
    sent = []

    def fake_urlopen(request, timeout):
        sent.append(request)
        return contextlib.closing(io.BytesIO(b""))

    with mock.patch.dict(os.environ, {"GITHUB_TOKEN": "fake-token"}):
        with mock.patch.object(update_espeak.urllib.request, "urlopen", fake_urlopen):
            update_espeak.download(url)
    return sent[0]


def authorization_sent_to(url: str):
    return request_for(url).get_header("Authorization")


class DownloadAuthorization(unittest.TestCase):
    def test_redirected_request_carries_no_token(self):
        redirected = update_espeak.urllib.request.HTTPRedirectHandler().redirect_request(
            request_for("https://api.github.com/repos/a/b"),
            None,
            302,
            "Found",
            {},
            "https://example.test/",
        )
        self.assertIsNone(redirected.get_header("Authorization"))

    def test_github_api_receives_the_token(self):
        self.assertEqual(
            authorization_sent_to("https://api.github.com/repos/a/b/commits/c"),
            "Bearer fake-token",
        )

    def test_other_urls_receive_no_token(self):
        for url in (
            "https://github.com/espeak-ng/espeak-ng/archive/abc.tar.gz",
            "https://api.github.com.example.test/repos",
            "https://example.test/api.github.com",
            "http://api.github.com/repos",
        ):
            with self.subTest(url=url):
                self.assertIsNone(authorization_sent_to(url))


if __name__ == "__main__":
    unittest.main()
