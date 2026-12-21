import hashlib
import unittest
from unittest.mock import patch

from tools import unity_video as video


class VideoAdapterTest(unittest.TestCase):
    def test_one_match_and_known_result_required(self):
        player = b'unit' + video.CHECK
        result = b'unit' + video.BUFFER
        digest = lambda b: hashlib.sha256(b).hexdigest()
        with patch.dict(video.PLAYERS, {digest(player): digest(result)}):
            self.assertEqual(video.prepare(player), result)
            self.assertEqual(video.prepare(result), result)
            with self.assertRaises(ValueError):
                video.prepare(player + b'changed')
        for invalid in (player + video.CHECK, b'x' + player, b'', player):
            with patch.dict(video.PLAYERS, {digest(invalid): 'incorrect'}):
                with self.assertRaises(ValueError):
                    video.prepare(invalid)
