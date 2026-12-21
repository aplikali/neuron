"""Compare outbound Tartarus control requests in two local USBPcap files.

No device access. Keep captures private. See docs/layers.md for the limits
of this comparison and how to select the same device in both files.
"""
import argparse
import operator
import struct
from collections import Counter
from functools import reduce
from pathlib import Path


def packets(stream):
    """Classic PCAP 2.4 with LINKTYPE_USBPCAP, little endian as written on Windows."""
    end = stream.seek(0, 2)
    stream.seek(0)
    header = stream.read(24)
    if len(header) != 24 or header[:4] not in (b"\xd4\xc3\xb2\xa1", b"\x4d\x3c\xb2\xa1"):
        raise ValueError("Save the trace as classic little-endian pcap, not pcapng.")
    major, minor, link = struct.unpack_from("<HH12xI", header, 4)
    if (major, minor, link) != (2, 4, 249):
        raise ValueError("Expected PCAP 2.4 with the USBPcap link type.")
    while stream.tell() < end:
        record = stream.read(16)
        if len(record) != 16:
            raise ValueError("Truncated packet header.")
        size, original = struct.unpack_from("<II", record, 8)
        if size != original or size > end - stream.tell():
            raise ValueError("Truncated packet. Use full packets.")
        # Skip unrelated data without allocating from an untrusted record length.
        if size not in (28 + 8 + 90, 28 + 8 + 91):
            stream.seek(size, 1)
            continue
        data = stream.read(size)
        if len(data) != size:
            raise ValueError("Truncated packet.")
        yield data


def request(packet, bus, device, *, offsets=False):
    # USBPcap 1.5+ puts the setup and the OUT data together.
    # https://desowin.org/usbpcap/captureformat.html
    header, info, hub, address, endpoint, transfer, size, stage = struct.unpack_from(
        "<H14xBHHBBIB", packet
    )
    if (hub, address) != (bus, device) or (info, endpoint, transfer, stage) != (0, 0, 2, 0):
        return None
    if header != 28 or size != len(packet) - header:
        return None
    # HID SET_REPORT, feature report 0. No interrupt transfers or device replies.
    kind, code, value, interface, length = struct.unpack_from("<BBHHH", packet, header)
    if (kind, code, value) != (0x21, 9, 0x0300) or interface > 255 or length != size - 8:
        return None
    report = packet[header + 8:]
    if length == 91 and report[0] == 0:
        report = report[1:]
    if len(report) != 90 or report[7] & 0x80 or (not offsets and report[6] != 2):
        return None
    # Mirror neuron-devices/src/razer/report.rs. Never print an arbitrary payload.
    if report[0] or any(report[2:5]) or report[89] or report[5] > 80:
        if offsets:
            raise ValueError("Unsupported or malformed control report. No offsets compared.")
        return None
    return interface, report


def summarize(stream, bus, device):
    pairs = Counter()
    hidden = 0
    invalid = 0
    for packet in packets(stream):
        result = request(packet, bus, device)
        if result is None:
            continue
        interface, report = result
        if reduce(operator.xor, report[2:88]) != report[88]:
            invalid += 1
            continue
        # Some class 02 commands declare the entire argument buffer (report.rs).
        # Bound both forms to the live/slot and keymap ranges without assuming meaning.
        if report[5] not in (2, 0x50) or report[8] > 4 or report[9] > 8 or any(report[10:88]):
            hidden += 1
            continue
        pairs[interface, report[7], report[5], report[8], report[9]] += 1
    return pairs, hidden, invalid


def compare(change, undo):
    left, hidden_left, invalid_left = change
    right, hidden_right, invalid_right = undo
    print("Other class 02 requests withheld (change / undo):", hidden_left, "/", hidden_right)
    print("Invalid checksums skipped (change / undo):", invalid_left, "/", invalid_right)
    if not left or not right:
        raise ValueError("No comparable requests in one or both files. Check the target and format.")
    print("interface  command  size  byte0  byte1  change  undo")
    for key in sorted(left.keys() | right.keys()):
        interface, command, size, first, second = key
        print(f"{interface:9d}    02/{command:02X}    {size:02X}     {first:02X}     {second:02X}"
              f"  {left[key]:6d}  {right[key]:4d}")


def shapes(stream, bus, device):
    """Keep only one argument vector per shape, and discard it on ambiguity."""
    if stream.seek(0, 2) > 32 * 1024 * 1024:
        raise ValueError("Use captures of at most 32 MiB for offset comparison.")
    counts = Counter()
    samples = {}
    total = 0
    for packet in packets(stream):
        result = request(packet, bus, device, offsets=True)
        if result is None:
            continue
        total += 1
        if total > 256:
            raise ValueError("Too many control reports. Isolate one change per capture (256 reports maximum).")
        interface, report = result
        size, group, command = report[5:8]
        if reduce(operator.xor, report[2:88]) != report[88] or any(report[8 + size:88]):
            raise ValueError("Invalid checksum or nonzero padding. No offsets compared.")
        key = interface, group, command, size
        counts[key] += 1
        args = report[8:8 + size]
        if samples.setdefault(key, args) != args:
            samples[key] = None
    if not counts:
        raise ValueError("No matching outbound requests. Check the target and format.")
    return counts, samples


def compare_offsets(change, undo):
    left, first = change
    right, second = undo
    print("interface  command  size  change  undo  changed argument offsets (decimal, from 0)")
    for key in sorted(left.keys() | right.keys()):
        interface, group, command, size = key
        a, b = first.get(key), second.get(key)
        if key not in left or key not in right:
            result = "one capture only"
        elif a is None or b is None:
            result = "multiple payloads"
        else:
            result = ", ".join(str(i) for i in range(size) if a[i] != b[i]) or "unchanged"
        print(f"{interface:9d}    {group:02X}/{command:02X}    {size:02X}  {left[key]:6d}  {right[key]:4d}  {result}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--bus", required=True, type=int, help="USBPcap bus number (decimal)")
    parser.add_argument("--device", required=True, type=int, help="Tartarus USB address (decimal)")
    parser.add_argument("--offsets", action="store_true",
                        help="compare all outbound command classes by shape, withholding every argument value")
    parser.add_argument("change", type=Path)
    parser.add_argument("undo", type=Path)
    args = parser.parse_args()
    if not (1 <= args.bus <= 65535 and 1 <= args.device <= 65535):
        parser.error("Expected USBPcap bus and device numbers from 1 to 65535.")
    try:
        if not args.change.is_file() or not args.undo.is_file():
            parser.error("Both inputs must be existing regular files.")
        if args.change.samefile(args.undo):
            parser.error("Use separate captures for the change and its reversal.")
        read, display = (shapes, compare_offsets) if args.offsets else (summarize, compare)
        results = []
        for path in (args.change, args.undo):
            with path.open("rb") as stream:
                results.append(read(stream, args.bus, args.device))
        display(*results)
    except ValueError as error:
        parser.error(str(error))
    except OSError:
        parser.error("Cannot read the input files.")


if __name__ == "__main__":
    main()
