#!/usr/bin/env python3
"""Compresses the files in an .rpm with the filter for programs, which rpmbuild does not know.

    pack-rpm-again.py FILE

The sums in the package have a fixed length, so they are renewed in their places. Check the result
with "rpm -K".
"""
import hashlib
import lzma
import struct
import sys

LEAD = 96
SHA1_OF_HEADER, SHA256_OF_HEADER, SIZE, MD5 = 269, 273, 1000, 1004
SHA256_OF_PAYLOAD = 5092


def read_fields(data, start):
    """Where the value of each tag is, and the end of this part."""
    if data[start:start + 4] != b"\x8e\xad\xe8\x01":
        raise ValueError("not a part of an .rpm")
    count, size = struct.unpack_from(">II", data, start + 8)
    values = start + 16 + 16 * count
    entries = (struct.unpack_from(">IIII", data, start + 16 + 16 * at) for at in range(count))
    return {tag: values + offset for tag, _, offset, _ in entries}, values + size


def pack_again(package):
    package = bytearray(package)
    signature, end = read_fields(package, LEAD)
    start = (end + 7) // 8 * 8
    fields, payload = read_fields(package, start)

    filters = [{"id": lzma.FILTER_X86},
               {"id": lzma.FILTER_LZMA2, "preset": 9 | lzma.PRESET_EXTREME}]
    packed = lzma.compress(lzma.decompress(package[payload:]), filters=filters)

    def put(place, old, new):
        # Another sum here would mean that this script does not know the format.
        if package[place:place + len(old)] != old:
            raise ValueError("a sum is not where it should be")
        package[place:place + len(new)] = new

    def sums(header, content):
        return {SHA1_OF_HEADER: hashlib.sha1(header).hexdigest().encode(),
                SHA256_OF_HEADER: hashlib.sha256(header).hexdigest().encode(),
                SIZE: struct.pack(">I", len(header) + len(content)),
                MD5: hashlib.md5(header + content).digest()}

    old_payload = bytes(package[payload:])
    before = sums(bytes(package[start:payload]), old_payload)
    put(fields[SHA256_OF_PAYLOAD], hashlib.sha256(old_payload).hexdigest().encode(),
        hashlib.sha256(packed).hexdigest().encode())
    after = sums(bytes(package[start:payload]), packed)
    for tag, old in before.items():
        # Newer versions of rpm leave out the old kinds of sums.
        if tag in signature:
            put(signature[tag], old, after[tag])
    return bytes(package[:payload]) + packed


if __name__ == "__main__":
    with open(sys.argv[1], "rb") as file:
        content = pack_again(file.read())
    with open(sys.argv[1], "wb") as file:
        file.write(content)
