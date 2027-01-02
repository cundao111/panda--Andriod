#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_HOME:?Set ANDROID_HOME to your Android SDK}"
export ANDROID_NDK_HOME="${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}"
case "$(uname -s)" in
  Linux) host=linux-x86_64 ;;
  Darwin) host=darwin-x86_64 ;;
  *) echo 'Use Linux, macOS or GitHub Actions.' >&2; exit 2 ;;
esac
bin="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/$host/bin"
test -x "$bin/clang" || { echo "NDK not found in $bin"; exit 1; }
export CARGO_TARGET_DIR="$PWD/target"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$bin/aarch64-linux-android24-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$bin/armv7a-linux-androideabi24-clang"
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
mkdir -p dist
build_arch() {
  local target="$1" abi="$2" dest="android/app/src/main/jniLibs/$2"
  cargo build --locked --release --target "$target" -p mappingd --lib --bin mappingd
  mkdir -p "$dest"
  cp "target/$target/release/libmappingd.so" "$dest/libmappingd.so"
  cp "target/$target/release/mappingd" "$dest/libflowdaemon.so"
  "$bin/llvm-readelf" -Ws "$dest/libmappingd.so" > "target/$target/exports.txt"
  grep -q Java_io_flowmap_app_Bridge_serve "target/$target/exports.txt"
  grep -q Java_io_flowmap_app_Bridge_validate "target/$target/exports.txt"
  grep -q Java_io_flowmap_app_Bridge_validateWeapons "target/$target/exports.txt"
  for method in prepareHud readHud probeHud clearHud; do grep -q "Java_io_flowmap_app_Bridge_$method" "target/$target/exports.txt"; done
  grep -q Java_io_flowmap_app_Bridge_convertLegacy "target/$target/exports.txt"
  echo "Native objects ready for $abi"
}
build_arch aarch64-linux-android arm64-v8a
build_arch armv7-linux-androideabi armeabi-v7a
if [[ "${FLOWMAP_RELEASE:-0}" == 1 ]]; then
  variant=release
  task=assembleRelease
else
  variant=debug
  task=assembleDebug
fi
gradle --no-daemon -p android :app:testReleaseUnitTest ":app:$task" --stacktrace
python3 - <<'TESTS'
from xml.etree import ElementTree
from pathlib import Path
reports = Path('android/app/build/test-results/testReleaseUnitTest').glob('TEST-*.xml')
suites = [ElementTree.parse(p).getroot() for p in reports]
count = sum(int(s.get('tests'))-int(s.get('skipped')) for s in suites)
assert count >= 19
print('Android JVM tests passed:', count)
TESTS
apk="dist/FlowMap-$variant.apk"
if [[ "$variant" == release ]]; then
  apk=dist/FlowMap-unsigned.apk
  cp android/app/build/outputs/apk/release/app-release-unsigned.apk "$apk"
else
  cp android/app/build/outputs/apk/debug/app-debug.apk "$apk"
  "$ANDROID_HOME/build-tools/35.0.0/apksigner" verify --verbose "$apk"
fi
# Check the built manifest before the unsigned artifact can reach the signing job.
"$ANDROID_HOME/build-tools/35.0.0/aapt2" dump badging "$apk" > target/badging.txt
grep -F "package: name='io.flowmap.app' versionCode='${FLOWMAP_VERSION_CODE:-3}' versionName='0.4.0'" target/badging.txt
grep -Fx "sdkVersion:'24'" target/badging.txt
if [[ "$variant" == release ]] && grep -q '^application-debuggable' target/badging.txt; then
  echo 'Refusing a debuggable release' >&2
  exit 1
fi
python3 - "$apk" <<'PY'
import sys,zipfile
with zipfile.ZipFile(sys.argv[1]) as z:
    assert z.testzip() is None
    for arch in ['arm64-v8a','armeabi-v7a']:
        for lib in ['libmappingd.so','libflowdaemon.so']:
            assert z.read(f'lib/{arch}/{lib}').startswith(b'\x7fELF')
    assert not any('panda' in n.lower() for n in z.namelist())
PY
cp scripts/activate.{py,cmd,command} dist/
(cd dist && shasum -a 256 "${apk##*/}" > SHA256SUMS)
