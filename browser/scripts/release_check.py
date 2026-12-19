#!/usr/bin/env python3
"""release_check.py: the Info.plist, entitlements and signature checks of release.sh's package
stage (phase 3c design, "묶기", "서명"). Standard library only; run with python3 -I.

    plist-write   <Info.plist> <bundle-version> <display> <feed-url> <public-key>
    plist-check   <Info.plist> <bundle-version> <display> <feed-url> <public-key> <chromium>
                  (also: PegboardUpdateStatus is there and is a status in its canonical form)
    plist-status-write <Info.plist> <status>   PegboardUpdateStatus: the upstream status when the
                  app was packaged (upstream.py status), the outdated notice's baseline
    entitlements  <tree-plist> <out-plist>     prints the dropped keys, one per line
    machos        <app>                        prints every Mach-O file, relative, one per line
    signatures    <app> <team-file>            checks every Mach-O's signature (below)
    bundle-layout <app>                        nothing from a vendor's bin/ and no XPCServices

The team is read from a file (never from the command line or printed): the caller writes the
identity's team ID there in a private temporary directory.
"""

import importlib.util
import os
import plistlib
import re
import subprocess
import sys

sys.dont_write_bytecode = True
_spec = importlib.util.spec_from_file_location(
    "appcast", os.path.join(os.path.dirname(os.path.abspath(__file__)), "appcast.py"))
appcast = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(appcast)

# phase 3c design, "묶기": exactly these Sparkle keys, with these values (feed and key filled in).
SPARKLE_KEYS = {
    "SUFeedURL": None,
    "SUPublicEDKey": None,
    "SUEnableAutomaticChecks": True,
    "SUAutomaticallyUpdate": True,
    "SUScheduledCheckInterval": 86400,
    "SUVerifyUpdateBeforeExtraction": True,
    "SURequireSignedFeed": True,
}
# Never in the app: each weakens what an update must prove, or lets a page reach the updater.
FORBIDDEN_KEYS = ("SUAllowsDowngrades", "SUEnableJavaScript", "SUAllowedURLSchemes")
FEED_RE = re.compile(r"https://[a-z0-9-]+\.github\.io/[A-Za-z0-9._-]+/(rehearsal/)?appcast\.xml")
KEY_RE = re.compile(r"[A-Za-z0-9+/]{43}=")
BUNDLE_VERSION_RE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.[1-9][0-9]*")

# Entitlements a Developer ID app may carry without a provisioning profile, and that Chromium's
# own entitlement files (chrome/app/*-entitlements.plist) ask for, per file: the outer app gets
# the device and personal-information keys, the renderer and GPU helpers only allow-jit. A key
# outside a file's list stops the release for a person to look at: it may need a profile (the
# app would not launch) or widen what the app may do.
APP_ENTITLEMENTS = {
    "com.apple.security.device.audio-input",
    "com.apple.security.device.bluetooth",
    "com.apple.security.device.camera",
    "com.apple.security.device.print",
    "com.apple.security.device.usb",
    "com.apple.security.personal-information.location",
    "com.apple.security.personal-information.photos-library",
}
JIT_ENTITLEMENTS = {"com.apple.security.cs.allow-jit"}
ALLOWED_ENTITLEMENTS = {
    "app-entitlements.plist": APP_ENTITLEMENTS,
    "helper-renderer-entitlements.plist": JIT_ENTITLEMENTS,
    "helper-gpu-entitlements.plist": JIT_ENTITLEMENTS,
}
# Never on any signed file of the release: each lets other code into a process or a debugger
# onto it.
FORBIDDEN_ENTITLEMENTS = {
    "com.apple.security.get-task-allow",
    "com.apple.security.cs.disable-library-validation",
    "com.apple.security.cs.allow-unsigned-executable-memory",
    "com.apple.security.cs.allow-dyld-environment-variables",
    "com.apple.security.cs.disable-executable-page-protection",
    "com.apple.security.cs.debugger",
}
# The signed helpers that get allow-jit (and so no library validation): Chromium's renderer and
# GPU helpers, and their Aperitif twins.
JIT_HELPER_RE = re.compile(r"Helper \((Aperitif )?(Renderer|GPU)\)\.app/Contents/MacOS/[^/]+")
# Chromium's options for its executables (parts.py): kill, library, restrict, runtime (codesign
# -d shows library as library-validation).
CHROMIUM_FLAGS = {"kill", "library-validation", "restrict", "runtime"}
JIT_FLAGS = {"kill", "restrict", "runtime"}


def restricted(key):
    """Keys that need a provisioning profile, which a Developer ID app without one cannot use
    (the app would be killed at launch): dropped from the tree's files."""
    return (key in ("com.apple.application-identifier", "keychain-access-groups")
            or key.startswith("com.apple.developer."))


def fail(msg):
    print(f"error: {msg}", file=sys.stderr)
    sys.exit(1)


def check_values(bundle_version, display, feed, key):
    if not BUNDLE_VERSION_RE.fullmatch(bundle_version):
        fail(f"CFBundleVersion is not <BUILD>.<PATCH>.<N>: {bundle_version!r}")
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+-pb\.[1-9][0-9]*", display):
        fail(f"the display version is not <Chromium>-pb.<N>: {display!r}")
    if not FEED_RE.fullmatch(feed):
        fail(f"the feed URL is not https://<owner>.github.io/<repo>/appcast.xml: {feed!r}")
    if not KEY_RE.fullmatch(key):
        fail("the public key is not one EdDSA public key (base64, 44 characters)")


def plist_write(path, bundle_version, display, feed, key):
    check_values(bundle_version, display, feed, key)
    with open(path, "rb") as f:
        plist = plistlib.load(f)
    for k in list(plist):
        if k.startswith("SU") or k in FORBIDDEN_KEYS:
            del plist[k]
    plist["CFBundleVersion"] = bundle_version
    plist["PegboardVersion"] = display
    for k, v in SPARKLE_KEYS.items():
        plist[k] = v
    plist["SUFeedURL"] = feed
    plist["SUPublicEDKey"] = key
    tmp = path + ".new"
    with open(tmp, "wb") as f:
        plistlib.dump(plist, f, fmt=plistlib.FMT_XML)
    os.replace(tmp, path)


def plist_status_write(path, status):
    try:
        appcast.check_status(status, "the status")
    except appcast.AppcastError as e:
        fail(str(e))
    with open(path, "rb") as f:
        plist = plistlib.load(f)
    plist["PegboardUpdateStatus"] = status
    tmp = path + ".new"
    with open(tmp, "wb") as f:
        plistlib.dump(plist, f, fmt=plistlib.FMT_XML)
    os.replace(tmp, path)


def plist_check(path, bundle_version, display, feed, key, chromium):
    check_values(bundle_version, display, feed, key)
    with open(path, "rb") as f:
        plist = plistlib.load(f)
    problems = []
    want = dict(SPARKLE_KEYS, SUFeedURL=feed, SUPublicEDKey=key)
    have = {k: v for k, v in plist.items() if k.startswith("SU")}
    if set(have) != set(want):
        problems.append(f"Sparkle keys {sorted(have)} are not exactly {sorted(want)}")
    for k, v in want.items():
        # bool is an int in Python: compare types too.
        if k in have and (have[k] != v or type(have[k]) is not type(v)):
            problems.append(f"{k} is {have[k]!r}, not {v!r}")
    for k in FORBIDDEN_KEYS:
        if k in plist:
            problems.append(f"{k} must not be in Info.plist")
    if not str(plist.get("SUFeedURL", "")).startswith("https://"):
        problems.append("SUFeedURL is not https://")
    if plist.get("CFBundleVersion") != bundle_version:
        problems.append(f"CFBundleVersion is {plist.get('CFBundleVersion')!r}, not {bundle_version!r}")
    if plist.get("PegboardVersion") != display:
        problems.append(f"PegboardVersion is {plist.get('PegboardVersion')!r}, not {display!r}")
    status = plist.get("PegboardUpdateStatus")
    if not isinstance(status, str):
        problems.append("PegboardUpdateStatus is missing")
    else:
        try:
            appcast.check_status(status, "PegboardUpdateStatus")
        except appcast.AppcastError as e:
            problems.append(str(e))
    if plist.get("CFBundleShortVersionString") != chromium:
        problems.append(f"CFBundleShortVersionString is {plist.get('CFBundleShortVersionString')!r}, "
                        f"not the Chromium version {chromium!r}")
    if problems:
        fail("Info.plist: " + "; ".join(problems))


def entitlements(src, out):
    with open(src, "rb") as f:
        ent = plistlib.load(f)
    dropped = sorted(k for k in ent if restricted(k))
    kept = {k: v for k, v in ent.items() if not restricted(k)}
    allowed = ALLOWED_ENTITLEMENTS.get(os.path.basename(src), set())
    unknown = sorted(set(kept) - allowed)
    if unknown:
        fail(f"{src}: entitlements outside the reviewed list of {os.path.basename(src)} (look at "
             f"them, then extend ALLOWED_ENTITLEMENTS or drop them): {', '.join(unknown)}")
    not_true = sorted(k for k, v in kept.items() if v is not True)
    if not_true:
        fail(f"{src}: entitlements that are not plain true: {', '.join(not_true)}")
    with open(out, "wb") as f:
        plistlib.dump(kept, f, fmt=plistlib.FMT_XML)
    for k in dropped:
        print(k)


MH_MAGICS = {b"\xfe\xed\xfa\xce", b"\xce\xfa\xed\xfe", b"\xfe\xed\xfa\xcf", b"\xcf\xfa\xed\xfe"}
FAT_MAGICS = {b"\xca\xfe\xba\xbe", b"\xca\xfe\xba\xbf"}
MH_EXECUTE = 2


def macho_filetype(path):
    """The Mach-O file type (of the first slice of a universal file), None if not Mach-O."""
    with open(path, "rb") as f:
        head = f.read(4096)
    magic = head[:4]
    if magic in MH_MAGICS:
        order = "big" if magic in (b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf") else "little"
        return int.from_bytes(head[12:16], order)
    if magic in FAT_MAGICS:
        nfat = int.from_bytes(head[4:8], "big")
        # Java class files share 0xcafebabe; their next field is a version, far above 30.
        if not 0 < nfat < 30:
            return None
        wide = magic == b"\xca\xfe\xba\xbf"
        offset = int.from_bytes(head[16:24] if wide else head[16:20], "big")
        with open(path, "rb") as f:
            f.seek(offset)
            sub = f.read(16)
        if sub[:4] in MH_MAGICS:
            order = "big" if sub[:4] in (b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf") else "little"
            return int.from_bytes(sub[12:16], order)
    return None


def machos(app):
    """Every Mach-O regular file in the bundle (symbolic links are not followed or counted)."""
    found = []
    for dirpath, dirnames, filenames in os.walk(app):
        dirnames.sort()
        for name in sorted(filenames):
            path = os.path.join(dirpath, name)
            if os.path.islink(path) or not os.path.isfile(path):
                continue
            kind = macho_filetype(path)
            if kind is not None:
                found.append((os.path.relpath(path, app), kind))
    return found


def expected_signing(app, rel):
    """(entitlements, required flags, flags it must not have) of one Mach-O of the release app:
    the outer app's executable has the app's keys and Chromium's options; the renderer and GPU
    helpers allow-jit and Chromium's options without library validation; the other executables
    in the browser framework's Helpers Chromium's options; everything else no entitlements."""
    with open(os.path.join(app, "Contents", "Info.plist"), "rb") as f:
        outer = plistlib.load(f).get("CFBundleExecutable")
    if outer and rel == f"Contents/MacOS/{outer}":
        return APP_ENTITLEMENTS, CHROMIUM_FLAGS, set()
    parts = rel.split("/")
    in_browser_helpers = (len(parts) > 5 and parts[:2] == ["Contents", "Frameworks"]
                          and parts[2].endswith(" Framework.framework") and parts[3] == "Versions"
                          and parts[5] == "Helpers")
    if in_browser_helpers and JIT_HELPER_RE.search(rel):
        return JIT_ENTITLEMENTS, JIT_FLAGS, {"library-validation"}
    if in_browser_helpers:
        return set(), CHROMIUM_FLAGS, set()
    return set(), set(), set()


def signed_entitlements(path):
    """The entitlements a signed file carries (codesign -d --entitlements), as a dict."""
    r = subprocess.run(["codesign", "-d", "--entitlements", "-", "--xml", path],
                       capture_output=True)
    if r.returncode != 0:
        return None
    data = r.stdout.strip()
    if not data:
        return {}
    try:
        return plistlib.loads(data)
    except Exception:
        return None


def entitlement_problems(app, rel, kind, flags):
    """What is wrong with the entitlements and options one Mach-O was signed with."""
    want, need_flags, no_flags = expected_signing(app, rel)
    have = signed_entitlements(os.path.join(app, rel))
    if have is None:
        return ["entitlements unreadable"]
    problems = []
    forbidden = sorted(set(have) & FORBIDDEN_ENTITLEMENTS)
    if forbidden:
        problems.append(f"forbidden entitlements {', '.join(forbidden)}")
    if set(have) != want:
        problems.append(f"entitlements {sorted(have)}, not {sorted(want)}")
    elif any(v is not True for v in have.values()):
        problems.append("entitlements that are not plain true")
    if kind == MH_EXECUTE:
        missing = sorted(need_flags - set(flags))
        if missing:
            problems.append(f"signed without the options {','.join(missing)}")
        extra = sorted(no_flags & set(flags))
        if extra:
            problems.append(f"signed with the options {','.join(extra)} (allow-jit needs them off)")
    return problems


def signature_problems(path, kind, team, app=None, rel=None):
    """What is wrong with one Mach-O's signature: [] when it is signed with the team's
    Developer ID, with a secure timestamp, (executables) the hardened runtime, and (given the
    app) exactly the entitlements and options its place in the app calls for."""
    r = subprocess.run(["codesign", "-d", "--verbose=4", path], capture_output=True, text=True)
    info = r.stderr + r.stdout
    if r.returncode != 0 or "code object is not signed" in info:
        return ["not signed"]
    problems = []
    flags = re.search(r"flags=0x[0-9a-f]+\(([^)]*)\)", info)
    flags = flags.group(1).split(",") if flags else []
    if "adhoc" in flags or "Signature=adhoc" in info:
        problems.append("ad hoc signature")
    if "linker-signed" in flags:
        problems.append("linker signature")
    have_team = re.search(r"^TeamIdentifier=(.*)$", info, re.M)
    if not have_team or have_team.group(1).strip() != team:
        problems.append("not signed by the release team")
    authority = re.search(r"^Authority=(.*)$", info, re.M)
    if not authority or not authority.group(1).startswith("Developer ID Application:"):
        problems.append("not a Developer ID Application signature")
    if not re.search(r"^Timestamp=", info, re.M):
        problems.append("no secure timestamp")
    if kind == MH_EXECUTE and "runtime" not in flags:
        problems.append("no hardened runtime")
    if app is not None:
        problems += entitlement_problems(app, rel, kind, flags)
    return problems


def signatures(app, team_file):
    with open(team_file) as f:
        team = f.read().strip()
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        fail("the team file does not hold a team ID")
    found = machos(app)
    if not found:
        fail(f"no Mach-O file in {app}")
    bad = 0
    for rel, kind in found:
        problems = signature_problems(os.path.join(app, rel), kind, team, app, rel)
        label = "executable" if kind == MH_EXECUTE else f"type {kind}"
        if problems:
            bad += 1
            print(f"BAD  {rel} ({label}): {', '.join(problems)}")
        else:
            print(f"ok   {rel} ({label})")
    print(f"{len(found)} Mach-O files, {bad} bad")
    if bad:
        sys.exit(1)


# Names that must never be in the app: Sparkle's and other vendors' build-machine tools, the
# Sparkle XPC services (the app is not sandboxed: Sparkle's docs allow removing them).
FORBIDDEN_NAMES = {"bin", "XPCServices", "sign_update", "generate_keys", "generate_appcast",
                   "BinaryDelta", "old_dsa_scripts"}


def bundle_layout(app):
    bad = []
    for dirpath, dirnames, filenames in os.walk(app):
        for name in dirnames + filenames:
            if name in FORBIDDEN_NAMES or name.endswith(".dSYM"):
                bad.append(os.path.relpath(os.path.join(dirpath, name), app))
    if bad:
        fail("the app has what it must not carry: " + ", ".join(sorted(bad)))


def main(argv):
    if not argv:
        fail(__doc__)
    cmd, args = argv[0], argv[1:]
    table = {
        "plist-write": (plist_write, 5),
        "plist-check": (plist_check, 6),
        "plist-status-write": (plist_status_write, 2),
        "entitlements": (entitlements, 2),
        "signatures": (signatures, 2),
        "bundle-layout": (bundle_layout, 1),
    }
    if cmd == "machos" and len(args) == 1:
        for rel, kind in machos(args[0]):
            print(f"{rel}\t{'executable' if kind == MH_EXECUTE else kind}")
        return
    if cmd not in table or len(args) != table[cmd][1]:
        fail(__doc__)
    table[cmd][0](*args)


if __name__ == "__main__":
    main(sys.argv[1:])
