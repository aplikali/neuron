"""Synthetic USBPcap fixtures only. The command numbers here are arbitrary."""
import contextlib
import io
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from tartarus_reports import compare, compare_offsets, shapes, summarize


def capture(*packets, link=249):
    data = struct.pack("<IHHIIII", 0xA1B2C3D4, 2, 4, 0, 0, 65535, link)
    for packet in packets:
        data += struct.pack("<IIII", 0, 0, len(packet), len(packet)) + packet
    return io.BytesIO(data)


def setup(args=b"\x04\x01", command=0x70, group=2, prefix=False, size=None):
    report = bytearray(90)
    report[1] = 0x1F
    report[5:8] = bytes([len(args) if size is None else size, group, command])
    report[8:8 + len(args)] = args
    for value in report[2:88]:
        report[88] ^= value
    if prefix:
        report = b"\x00" + report
    packet = bytearray(28)
    packet[0] = 28
    packet[17] = 3
    packet[19] = 9
    packet[22] = 2
    packet[23] = 8 + len(report)
    return packet + bytes([0x21, 9, 0, 3, 4, 0, len(report), 0]) + report


class Reports(unittest.TestCase):
    def test_browser_threshold_comparison(self):
        # Exercise the actual embedded parser and form in the offline probe suite.
        probe = Path(__file__).with_name("test_tartarus_points.mjs")
        subprocess.run(["node", "--test", str(probe)], check=True)

    def test_cli_requires_two_files_and_keeps_paths_and_unrelated_data_private(self):
        tool = Path(__file__).with_name("tartarus_reports.py")
        command = [sys.executable, "-I", "-B", str(tool), "--bus", "3", "--device", "9"]
        with tempfile.TemporaryDirectory() as folder:
            change = Path(folder) / "private-change.pcap"
            undo = Path(folder) / "private-undo.pcap"
            change.write_bytes(capture(setup(b"private"), setup()).getvalue())
            undo.write_bytes(capture(setup(b"\x04\x00")).getvalue())
            for path, code in [(undo, 0), (change, 2)]:
                run = subprocess.run(command + [str(change), str(path)], capture_output=True)
                self.assertEqual(run.returncode, code)
                self.assertNotIn(b"private", run.stdout + run.stderr)
                if code == 0:
                    self.assertIn(b"1 / 0", run.stdout)
                else:
                    self.assertIn(b"separate captures", run.stderr)

    def test_cli_rejects_out_of_range_usbpcap_numbers(self):
        tool = Path(__file__).with_name("tartarus_reports.py")
        for bus, address in [("0", "9"), ("3", "65536")]:
            run = subprocess.run(
                [sys.executable, "-I", "-B", str(tool), "--bus", bus, "--device", address,
                 "change.pcap", "undo.pcap"], capture_output=True
            )
            self.assertEqual(run.returncode, 2)
            self.assertIn(b"1 to 65535", run.stderr)

    def test_compare_keeps_direction_size_and_repeated_requests(self):
        forward = summarize(capture(setup(), setup(prefix=True), setup(size=0x50)), 3, 9)
        reverse = summarize(capture(setup(b"\x04\x00", size=0x50, prefix=True)), 3, 9)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            compare(forward, reverse)
        rows = [line.split() for line in output.getvalue().splitlines()[3:]]
        self.assertEqual(rows, [
            ["4", "02/70", "02", "04", "01", "2", "0"],
            ["4", "02/70", "50", "04", "00", "0", "1"],
            ["4", "02/70", "50", "04", "01", "1", "0"],
        ])

    def test_excludes_other_targets_transfers_queries_and_replies(self):
        packets = [b"keyboard", setup(command=0xB9), setup(group=0), setup(group=5)]
        for offset in (0, 16, 17, 19, 21, 22, 23, 27, 28, 29, 30, 31, 33, 34, 36, 125):
            packet = setup()
            packet[offset] ^= 1
            packets.append(packet)
        self.assertEqual(summarize(capture(*packets), 3, 9), ({}, 0, 0))

    def test_withholds_other_payloads_and_padding(self):
        other = [setup(b"private"), setup(size=3)]
        for size in (2, 0x50):
            other.extend([setup(args, size=size) for args in
                          (b"\x05\x01", b"\x01\x09", b"\x01\x02private", b"\x00" * 79 + b"x")])
        self.assertEqual(summarize(capture(*other), 3, 9), ({}, len(other), 0))
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(ValueError):
            compare(summarize(capture(setup()), 3, 9), summarize(capture(*other), 3, 9))

    def test_skips_bad_checksum_without_losing_valid_requests(self):
        invalid = setup(b"\x01\x08", size=0x50)
        invalid[-2] ^= 1
        mixed = summarize(capture(setup(), invalid, setup()), 3, 9)
        self.assertEqual(mixed, ({(4, 0x70, 2, 4, 1): 2}, 0, 1))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            compare(mixed, summarize(capture(setup()), 3, 9))
        self.assertIn("Invalid checksums skipped (change / undo): 1 / 0", output.getvalue())

    def test_offsets_cli_never_prints_payloads_or_paths(self):
        tool = Path(__file__).with_name("tartarus_reports.py")
        command = [sys.executable, "-I", "-B", str(tool), "--offsets", "--bus", "3", "--device", "9"]
        with tempfile.TemporaryDirectory() as folder:
            change = Path(folder) / "private-change.pcap"
            undo = Path(folder) / "private-undo.pcap"
            change.write_bytes(capture(setup(b"SECRET", group=15), setup(b"SECRET", group=15, prefix=True)).getvalue())
            undo.write_bytes(capture(setup(b"SECRXX", group=15)).getvalue())
            run = subprocess.run(command + [str(change), str(undo)], capture_output=True, check=True)
            self.assertEqual(run.stdout.splitlines()[1].split(), b"4 0F/70 06 2 1 4, 5".split())
            self.assertEqual(len(run.stdout.splitlines()), 2)
            for private in (b"private", b"SECR", b"53 45", b"83 69"):
                self.assertNotIn(private, run.stdout + run.stderr)
            invalid = setup(b"SECRET", group=15)
            invalid[-2] ^= 1
            undo.write_bytes(capture(setup(), invalid).getvalue())
            run = subprocess.run(command + [str(change), str(undo)], capture_output=True)
            self.assertEqual((run.returncode, run.stdout), (2, b""))
            self.assertNotIn(b"private", run.stderr)

    def test_offsets_do_not_pair_ambiguous_or_unrelated_reports(self):
        other = setup(group=15)
        other[32] = 3
        left = shapes(capture(setup(), setup(b"xy"), setup(group=15), other, setup(group=15, size=80)), 3, 9)
        right = shapes(capture(setup(), setup(group=15), setup(b"abc", group=15)), 3, 9)
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            compare_offsets(left, right)
        self.assertEqual([line.split() for line in output.getvalue().splitlines()[1:]], [
            "3 0F/70 02 1 0 one capture only".split(),
            "4 02/70 02 2 1 multiple payloads".split(),
            "4 0F/70 02 1 1 unchanged".split(),
            "4 0F/70 03 0 1 one capture only".split(),
            "4 0F/70 50 1 0 one capture only".split(),
        ])
        with self.assertRaisesRegex(ValueError, "No matching"):
            shapes(capture(setup(command=0x94), b"private"), 3, 9)
        with self.assertRaisesRegex(ValueError, "No matching"):
            shapes(capture(setup(group=15)), 3, 10)

    def test_offsets_bound_inputs_and_fail_closed_on_malformed_reports(self):
        for offset in (0, 2, 3, 4, 89):
            bad = setup(group=15)
            bad[36 + offset] ^= 1
            if 2 <= offset < 88:
                bad[-2] ^= 1
            with self.assertRaisesRegex(ValueError, "malformed"):
                shapes(capture(setup(), bad), 3, 9)
        for bad in [setup(b"private", size=2), setup(size=81)]:
            with self.assertRaises(ValueError):
                shapes(capture(setup(), bad), 3, 9)
        self.assertEqual(sum(shapes(capture(*[setup()] * 256), 3, 9)[0].values()), 256)
        with self.assertRaisesRegex(ValueError, "Too many"):
            shapes(capture(*[setup()] * 257), 3, 9)
        with tempfile.TemporaryFile() as stream:
            stream.truncate(32 * 1024 * 1024 + 1)
            with self.assertRaisesRegex(ValueError, "32 MiB"):
                shapes(stream, 3, 9)

    def test_accepts_nanosecond_timestamps(self):
        data = capture(setup()).getvalue()
        nano = io.BytesIO(b"\x4d\x3c\xb2\xa1" + data[4:])
        self.assertEqual(summarize(nano, 3, 9), ({(4, 0x70, 2, 4, 1): 1}, 0, 0))

    def test_rejects_bad_format_and_truncation(self):
        data = capture(setup()).getvalue()
        clipped = data[:32] + struct.pack("<II", 125, 126) + data[40:-1]
        huge = data[:24] + struct.pack("<IIII", 0, 0, 0xFFFFFFFF, 0xFFFFFFFF)
        for stream in (capture(link=1), io.BytesIO(b"\x0a\x0d\x0d\x0a" + data),
                       io.BytesIO(b"\xa1\xb2\xc3\xd4" + data[4:]), io.BytesIO(clipped),
                       io.BytesIO(data[:-1]), io.BytesIO(data[:30]), io.BytesIO(huge)):
            with self.assertRaises(ValueError):
                summarize(stream, 3, 9)


if __name__ == "__main__":
    unittest.main()
