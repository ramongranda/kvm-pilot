import unittest
from unittest.mock import patch
from pilot import best, probe, ensure_service


class PilotTests(unittest.TestCase):
    def test_prefers_reliability(self):
        self.assertEqual(best({"a": (2, 1), "b": (3, 5)}), "b")

    def test_latency_breaks_tie(self):
        self.assertEqual(best({"a": (3, 6), "b": (3, 5)}), "b")

    def test_offline(self):
        self.assertIsNone(best({"a": (0, None)}))

    @patch("pilot.http.client.HTTPSConnection")
    def test_login_page(self, connection):
        response = connection.return_value.getresponse.return_value
        response.status = 200
        response.read.return_value = b"unrelated"
        self.assertEqual(probe("192.0.2.1"), (0, None))
        response.read.return_value = b"<title>GLKVM</title>"
        self.assertEqual(probe("192.0.2.1")[0], 3)

    @patch("pilot.subprocess.run")
    def test_service(self, run):
        run.return_value.returncode = 3
        ensure_service("NetBird")
        self.assertEqual(run.call_args.args[0], ["systemctl", "start", "netbird"])

    def test_remember_change_forget(self):
        import tempfile
        from pathlib import Path
        from pilot import remember, recall
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "choice"
            self.assertIsNone(recall(path, ["NetBird"]))
            remember(path, "NetBird")
            self.assertEqual(recall(path, ["NetBird"]), "NetBird")
            self.assertIsNone(recall(path, ["ZeroTier"]))
            remember(path, True)
            self.assertIs(recall(path, []), True)
            remember(path, None)
            self.assertFalse(path.exists())
