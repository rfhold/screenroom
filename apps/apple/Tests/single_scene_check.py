"""Check scene ownership in source and optionally in a built iOS app."""

from pathlib import Path
import plistlib
import sys

apple = Path(__file__).resolve().parents[1]
scene = (apple / "Sources/ScreenroomApp.swift").read_text().split("var body: some Scene {", 1)[1]
mac = scene.split("#if os(macOS)", 1)[1].split("#else", 1)[0]
assert mac.count("Window(") == 1 and "WindowGroup" not in mac
ios = (apple / "project.yml").read_text().split("  Screenroom-iOS:", 1)[1].split("  Screenroom-macOS:", 1)[0]
assert "INFOPLIST_KEY_UIApplicationSceneManifest_Generation: NO" in ios
assert "INFOPLIST_FILE: Resources/iOS/Info.plist" in ios
for path in [apple / "Resources/iOS/Info.plist", *map(Path, sys.argv[1:])]:
    manifest = plistlib.loads(path.read_bytes())["UIApplicationSceneManifest"]
    assert manifest["UIApplicationSupportsMultipleScenes"] is False, path
print("PASS single macOS window and iOS scene policy")
