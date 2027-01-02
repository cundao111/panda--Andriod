"""Check the binary manifest of a locally built APK before release signing."""
import argparse
from struct import unpack_from
from zipfile import ZipFile


def string_pool(chunk, header):
    count, _, flags, offset = unpack_from("<IIII", chunk, 8)
    strings = []
    for i in range(count):
        pos = offset + unpack_from("<I", chunk, header + 4 * i)[0]
        if flags & 0x100:
            # UTF-8 strings have two prefixes, measured in UTF-16 units and bytes.
            pos += 2 if chunk[pos] & 0x80 else 1
            pos += 2 if chunk[pos] & 0x80 else 1
            value = chunk[pos:chunk.index(b"\0", pos)].decode("utf-8")
        else:
            length = unpack_from("<H", chunk, pos)[0]
            pos += 2
            if length & 0x8000:
                length = ((length & 0x7fff) << 16) | unpack_from("<H", chunk, pos)[0]
                pos += 2
            value = chunk[pos:pos + length * 2].decode("utf-16le")
        strings.append(value)
    return strings


def attributes(data):
    kind, pos, end = unpack_from("<HHI", data)
    if kind != 3 or end != len(data):
        raise ValueError("invalid binary manifest")
    strings = []
    result = {}
    while pos < end:
        kind, header, size = unpack_from("<HHI", data, pos)
        if not 8 <= header <= size <= end - pos:
            raise ValueError("invalid manifest chunk")
        chunk = data[pos:pos + size]
        pos += size
        if kind == 1:
            strings = string_pool(chunk, header)
        elif kind == 0x102:  # RES_XML_START_ELEMENT_TYPE
            name, start, step, count = unpack_from("<IHHH", chunk, header + 4)
            tag = strings[name]
            if tag not in ("manifest", "application", "uses-sdk"):
                continue
            for i in range(count):
                at = header + start + i * step
                key = strings[unpack_from("<I", chunk, at + 4)[0]]
                value_type, raw = unpack_from("<BI", chunk, at + 15)
                result[tag, key] = strings[raw] if value_type == 3 else raw
    return result


def verify(apk, code, version, release):
    with ZipFile(apk) as z:
        attrs = attributes(z.read("AndroidManifest.xml"))
    expected = {
        ("manifest", "package"): "io.flowmap.app",
        ("manifest", "versionCode"): code,
        ("manifest", "versionName"): version,
        ("uses-sdk", "minSdkVersion"): 24,
        ("uses-sdk", "targetSdkVersion"): 35,
    }
    for key, value in expected.items():
        if attrs.get(key) != value:
            raise ValueError(f"{key}: expected {value!r}, got {attrs.get(key)!r}")
    debug = bool(attrs.get(("application", "debuggable")))
    if debug == release or ("manifest", "sharedUserId") in attrs:
        raise ValueError("unexpected build type or shared UID")
    print(f"Verified manifest io.flowmap.app {version} code={code} min=24 target=35 debug={debug}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("apk")
    parser.add_argument("code", type=int)
    parser.add_argument("version")
    parser.add_argument("variant", choices=["debug", "release"])
    args = parser.parse_args()
    verify(args.apk, args.code, args.version, args.variant == "release")
