#!/usr/bin/env python3
"""설치 파일·서명·changelog 를 모아 업로드용 묶음(setup.exe·latest.json 등)을 만든다. 업로드는 사람이 한다."""
import argparse
import datetime
import glob
import json
import os
import pathlib
import shutil
import sys

BASE_URL = "https://kkaebigg.com/static/overlay"


def find_setup(bundle_dir: pathlib.Path, version: str) -> pathlib.Path:
    pats = [f"*_{version}_x64-setup.exe", "*_x64-setup.exe", "*-setup.exe"]
    for pat in pats:
        hits = sorted(bundle_dir.glob(pat))
        hits = [h for h in hits if not h.name.endswith(".sig")]
        if hits:
            return hits[0]
    raise SystemExit(f"설치 파일을 찾지 못함: {bundle_dir} ({pats})")


def main() -> int:
    repo = pathlib.Path(__file__).resolve().parents[1]
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--bundle-dir", default=None,
                    help="NSIS 번들 폴더(기본 CARGO_TARGET_DIR/release/bundle/nsis)")
    ap.add_argument("--out", required=True, help="산출물 폴더")
    ap.add_argument("--changelog", default=str(repo / "changelog.json"))
    ap.add_argument("--base-url", default=BASE_URL)
    args = ap.parse_args()

    if args.bundle_dir:
        bundle = pathlib.Path(args.bundle_dir)
    else:
        tgt = os.environ.get("CARGO_TARGET_DIR", str(repo / "src-tauri" / "target"))
        bundle = pathlib.Path(tgt) / "release" / "bundle" / "nsis"

    setup = find_setup(bundle, args.version)
    sig_path = setup.with_suffix(setup.suffix + ".sig")
    if not sig_path.exists():
        raise SystemExit(
            f"서명(.sig)이 없음: {sig_path}\n"
            "createUpdaterArtifacts 가 켜진 상태에서 TAURI_SIGNING_PRIVATE_KEY 로 빌드했는지 확인."
        )
    signature = sig_path.read_text(encoding="utf-8").strip()

    changelog = json.loads(pathlib.Path(args.changelog).read_text(encoding="utf-8"))
    entries = changelog.get("entries", [])
    notes = ""
    if entries:
        top = entries[0]
        items = top.get("items", [])
        notes = "\n".join(str(x) for x in items) if items else str(top.get("version", ""))

    out = pathlib.Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    ascii_name = f"kkaebigg-overlay-{args.version}-setup.exe"
    shutil.copy2(setup, out / ascii_name)
    shutil.copy2(sig_path, out / (ascii_name + ".sig"))
    shutil.copy2(args.changelog, out / "changelog.json")

    latest = {
        "version": args.version,
        "notes": notes,
        "pub_date": datetime.datetime.now(datetime.timezone.utc)
        .replace(microsecond=0)
        .isoformat()
        .replace("+00:00", "Z"),
        "platforms": {
            "windows-x86_64": {
                "url": f"{args.base_url}/{ascii_name}",
                "signature": signature,
            }
        },
    }
    (out / "latest.json").write_text(
        json.dumps(latest, ensure_ascii=False, indent=2), encoding="utf-8"
    )

    print("배포 묶음 생성 완료:", out)
    for f in ("latest.json", ascii_name, ascii_name + ".sig", "changelog.json"):
        p = out / f
        print(f"  - {f}  ({p.stat().st_size} bytes)")
    print("서버에 올릴 파일: latest.json, changelog.json, " + ascii_name)
    return 0


if __name__ == "__main__":
    sys.exit(main())
