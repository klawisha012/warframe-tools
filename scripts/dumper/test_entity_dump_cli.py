import unittest
from unittest.mock import MagicMock, patch

import entity_dump


class ProcessDiscoveryTests(unittest.TestCase):
    def discover(self, processes):
        kernel = MagicMock()
        kernel.CreateToolhelp32Snapshot.return_value = 123
        entries = iter(processes)

        def next_entry(_snapshot, entry):
            try:
                pid, name = next(entries)
            except StopIteration:
                return False
            entry._obj.th32ProcessID = pid
            entry._obj.szExeFile = name
            return True

        kernel.Process32FirstW.side_effect = next_entry
        kernel.Process32NextW.side_effect = next_entry
        with patch.object(entity_dump.ctypes, "WinDLL", return_value=kernel), \
             patch.object(entity_dump.ctypes, "get_last_error", return_value=18):
            try:
                return entity_dump.find_warframe_pid()
            finally:
                kernel.CloseHandle.assert_called_once_with(123)

    def test_finds_exact_name_case_insensitively(self):
        self.assertEqual(self.discover([(10, "other.exe"), (42, "WARFRAME.X64.EXE")]), 42)

    def test_no_game(self):
        with self.assertRaisesRegex(entity_dump.ReadError, "not running"):
            self.discover([(10, "other.exe")])

    def test_multiple_games_require_explicit_pid(self):
        with self.assertRaisesRegex(entity_dump.ReadError, "specify PID explicitly"):
            self.discover([(42, "Warframe.x64.exe"), (43, "warframe.x64.exe")])


if __name__ == "__main__":
    unittest.main()
