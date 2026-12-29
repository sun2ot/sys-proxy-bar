"""Validate the privileged helper's path checks without invoking setcap."""
import runpy
import tempfile
import unittest
from pathlib import Path

HELPER = Path(__file__).resolve().parents[1] / "package" / "relay-helper"
TRUSTED_DIRECTORY = runpy.run_path(str(HELPER))["trusted_directory"]


class TrustedDirectoryTest(unittest.TestCase):
    @unittest.skipUnless(Path("/").stat().st_uid == 0 and Path("/usr").stat().st_uid == 0,
                         "sandbox remaps system directory ownership")
    def test_system_directory_is_accepted(self):
        TRUSTED_DIRECTORY(Path("/usr"))

    def test_writable_directory_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            directory = Path(root) / "replaceable"
            directory.mkdir(mode=0o777)
            directory.chmod(0o777)
            with self.assertRaisesRegex(ValueError, "root"):
                TRUSTED_DIRECTORY(directory)

    def test_symlink_directory_is_rejected(self):
        with tempfile.TemporaryDirectory() as root:
            link = Path(root) / "core-store"
            link.symlink_to("/usr", target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "root"):
                TRUSTED_DIRECTORY(link)


if __name__ == "__main__":
    unittest.main()
