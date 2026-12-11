"""Build the signed ZIP and Homebrew cask. Publishing is a separate step."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
from string import Template
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
BUNDLE = "dev.isnom.malaak"
MACOS = {15: "sequoia", 26: "tahoe", 27: "golden_gate"}
DEVELOPER_ID = "anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def run(*args):
    subprocess.run(args, check=True)


def deployment_target(prefix):
    minimum = 0
    for binary in [prefix / "bin/malaak", *(prefix / "lib/malaak").glob("*.dylib")]:
        run("lipo", binary, "-verify_arch", "arm64")
        for dep in output("otool", "-L", binary).splitlines()[1:]:
            if not dep.strip().startswith(("@loader_path/", "@rpath/", "/usr/lib/", "/System/")):
                sys.exit(f"Dependencia no reubicable en {binary.name}: {dep}")
        build = output("xcrun", "vtool", "-arch", "arm64", "-show-build", binary)
        minimum = max(minimum, int(re.search(r"\bminos\s+(\d+)", build)[1]))
    if minimum not in MACOS:
        sys.exit(f"Falta el nombre de macOS {minimum} para el cask.")
    return minimum


def signing_info(binary):
    return subprocess.check_output(
        ["codesign", "-dv", "--verbose=4", binary], stderr=subprocess.STDOUT, text=True
    )


def make_bundle(prefix, version, minimum, test):
    """Keep the CLI and its libraries in one signed, stapleable macOS bundle."""
    stage = prefix.parent
    archive = stage / "Malaak.xcarchive"
    app = archive / "Products/Applications/Malaak.app"
    contents = app / "Contents"
    contents.mkdir(parents=True)
    (prefix / "bin").rename(contents / "MacOS")
    (prefix / "lib/malaak").rename(contents / "Frameworks")
    (contents / "Resources").mkdir()
    (prefix / "licenses").rename(contents / "Resources/licenses")
    exe = contents / "MacOS/malaak"
    signing = signing_info(exe)
    team = re.search(r"TeamIdentifier=([A-Z0-9]{10})", signing)[1]
    identity = re.search(r"Authority=([^\n]+)", signing)[1]
    local_id = identity.startswith("Developer ID Application:")
    run("install_name_tool", "-rpath", "@executable_path/../lib/malaak",
        "@executable_path/../Frameworks", exe)
    sdk = output("xcrun", "--sdk", "macosx", "--show-sdk-version")
    identifiers = dict(CFBundleIdentifier=BUNDLE, CFBundleShortVersionString=version,
                       CFBundleVersion="1")
    info = dict(
        **identifiers, CFBundleName="Malaak", CFBundleDisplayName="Malaak",
        CFBundleExecutable="malaak", CFBundlePackageType="APPL", CFBundleInfoDictionaryVersion="6.0",
        CFBundleDevelopmentRegion="es", CFBundleSupportedPlatforms=["MacOSX"],
        DTPlatformName="macosx", DTSDKName=f"macosx{sdk}", DTPlatformVersion=sdk,
        DTXcodeBuild=output("xcodebuild", "-version").split()[-1],
        LSMinimumSystemVersion=f"{minimum}.0", LSBackgroundOnly=True,
    )
    (contents / "Info.plist").write_bytes(plistlib.dumps(info))
    run("codesign", "--force", "--options", "runtime",
        "--timestamp" if local_id else "--timestamp=none", "--sign", identity, app)
    run("codesign", "--verify", "--strict", "--deep", app)
    if test or local_id:
        return app, team

    # Xcode can sign with a managed Developer ID without exporting a private key.
    properties = dict(**identifiers, ApplicationPath="Applications/Malaak.app",
                      Architectures=["arm64"], SigningIdentity=identity, Team=team)
    metadata = dict(ApplicationProperties=properties, ArchiveVersion=2, Name="Malaak",
                    SchemeName="Malaak", CreationDate=datetime.now(timezone.utc).replace(tzinfo=None))
    (archive / "Info.plist").write_bytes(plistlib.dumps(metadata))
    options = stage / "ExportOptions.plist"
    options.write_bytes(plistlib.dumps(dict(method="developer-id", teamID=team,
                                         signingStyle="automatic", destination="export",
                                         manageAppVersionAndBuildNumber=False)))
    run("xcodebuild", "-exportArchive", "-archivePath", archive, "-exportPath", stage / "export",
        "-exportOptionsPlist", options, "-allowProvisioningUpdates")
    return stage / "export/Malaak.app", team


def verify_bundle(app, team, version, test):
    run("codesign", "--verify", "--strict", "--deep", app)
    exe = app / "Contents/MacOS/malaak"
    if not test:
        # The '=' tells codesign to use an inline requirement, not a filename.
        requirement = f'-R={DEVELOPER_ID} and certificate leaf[subject.OU] = "{team}"'
        for item in [app, *(app / "Contents/Frameworks").glob("*.dylib")]:
            run("codesign", "--verify", "--strict", requirement, item)
            info = signing_info(item)
            if "Timestamp=" not in info or "(runtime)" not in info:
                sys.exit(f"Firma de distribución incompleta: {item.name}.")
    if output(exe, "--version") != f"Malaak {version}":
        sys.exit("El ejecutable del paquete no corresponde a la versión solicitada.")


def compress(app, dest):
    run("ditto", "-c", "-k", "--norsrc", "--noextattr", "--keepParent", app, dest)


def notarize(app, archive):
    profile = os.getenv("MALAAK_NOTARY_PROFILE")
    if profile:
        auth = ["--keychain-profile", profile]
    else:
        key_id = os.getenv("ASC_KEY_ID")
        issuer = os.getenv("ASC_ISSUER_ID")
        key = Path.home() / f".appstoreconnect/private_keys/AuthKey_{key_id}.p8"
        if not (key_id and issuer and key.is_file()):
            sys.exit("Configura App Store Connect o define MALAAK_NOTARY_PROFILE para notarytool.")
        auth = ["--key", key, "--key-id", key_id, "--issuer", issuer]
    compress(app, archive)
    response = output("xcrun", "notarytool", "submit", archive, *auth,
                      "--output-format", "json")
    submission = json.loads(response)["id"]
    print(f"Solicitud de notarización: {submission}", flush=True)
    response = output("xcrun", "notarytool", "wait", submission, *auth, "--output-format", "json")
    result = json.loads(response)
    if result["status"] != "Accepted":
        sys.exit(f"Apple: {result['status']}. Consulta notarytool log para {result['id']}.")
    print(f"Notarización aceptada: {result['id']}")
    run("xcrun", "stapler", "staple", app)
    run("xcrun", "stapler", "validate", app)
    run("spctl", "--assess", "--type", "execute", app)


def package(test):
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        sys.exit("Este cask requiere compilar en un Mac con Apple Silicon.")
    repo = os.getenv("MALAAK_RELEASE_REPO", "jeftezmont/homebrew-tap")
    if not re.fullmatch(r"[\w.-]+/[\w.-]+", repo):
        sys.exit("MALAAK_RELEASE_REPO debe ser propietario/repositorio.")
    config = Path(os.getenv("MALAAK_APP_FILE", Path.home() / ".config/malaak/telegram-app"))
    if not config.is_file():
        sys.exit("Primero configura la aplicación con python3 scripts/configure-telegram.py.")

    identity = "Apple Development"
    if not test:
        identities = output("security", "find-identity", "-v", "-p", "codesigning")
        if '"Developer ID Application:' in identities:
            identity = "Developer ID Application"
        identity = os.getenv("MALAAK_SIGN_IDENTITY") or identity
    out = ROOT / "target" / ("homebrew-test" if test else "homebrew")
    out.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=out) as stage:
        # Build into a clean prefix so neither a session nor build inputs enter the ZIP.
        prefix = Path(stage) / "package"
        env = dict(os.environ, PREFIX=str(prefix), MALAAK_APP_FILE=str(config.resolve()),
                   MALAAK_SIGN_IDENTITY=identity)
        subprocess.run(["sh", "scripts/install.sh"], cwd=ROOT, env=env, check=True)
        minimum = deployment_target(prefix)
        version = output(prefix / "bin/malaak", "--version").split()[1]
        licenses = prefix / "licenses"
        licenses.mkdir()
        opentui = ROOT / "vendor/opentui-0.9.17"
        for pattern in ("LICENSE*", "AUTHORS*", "PATENTS*", "FFMPEG-SOURCE.md"):
            for notice in opentui.glob(pattern):
                shutil.copyfile(notice, licenses / f"opentui-{notice.name}")
        openssl = os.getenv("OPENSSL_DIR") or output("brew", "--prefix", "openssl@3")
        shutil.copyfile(Path(openssl) / "LICENSE.txt", licenses / "openssl-LICENSE.txt")

        app, team = make_bundle(prefix, version, minimum, test)
        verify_bundle(app, team, version, test)
        filename = "malaak-#{version}-macos-arm64" + ("-test.zip" if test else ".zip")
        archive = Path(stage) / filename.replace("#{version}", version)
        dest = out / archive.name
        if test:
            url = f"{out.as_uri()}/{filename}"
        else:
            notarize(app, Path(stage) / "Malaak.zip")
            url = f"https://github.com/{repo}/releases/download/" + "malaak-v#{version}/" + filename
        # The final ZIP must contain the ticket and use the hash of the stapled bundle.
        compress(app, archive)
        template = Template((ROOT / "packaging/homebrew/malaak.rb.in").read_text())
        cask = out / "Casks/malaak.rb"
        cask.parent.mkdir(exist_ok=True)
        rendered = template.substitute(
            version=version, sha256=sha256(archive.read_bytes()).hexdigest(),
            url=url, repo=repo, macos=MACOS[minimum],
        )
        archive.replace(dest)
        cask.write_text(rendered)
        print(f"{dest}\n{cask}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--test", action="store_true",
                        help="Firma de desarrollo y URL local, sin enviar nada a Apple.")
    package(parser.parse_args().test)
